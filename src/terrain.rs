//! Real-world terrain baked by `tools/bake`: a heightfield rendered flat-shaded and queried
//! analytically (the physics sees exactly the triangles that are drawn, but right beside
//! the roads, where the ground is cut to meet their edges: `cut`), and roads with their
//! own heights on it (`Terrain::ground`), drawn as ribbons on that same surface. Meshes
//! are built per chunk, on demand (see `scenery`).

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::buildings::{BuildingKind, RoofShape};
use crate::fences::{Fence, FenceKind};
use crate::physics::collision::Obstacles;
use crate::physics::surface::Surface;
use crate::relief::{Feature, Waves};

mod cut;
pub mod edge;
pub mod grid;
#[cfg(test)]
mod mask_tests;
pub mod water;

pub use water::{Water, WaterMesh};

/// Gerach (96161, Bavaria) and the country round it: the chunks of `map/gerach.chunks`,
/// about 114 km². Not in the web build: it gets the server's map (see `net::map_file`).
#[cfg(any(test, not(target_arch = "wasm32")))]
const BAKED: &[u8] = include_bytes!("../assets/gerach.terrain");
/// The same, as a path from the repo's root (the native apps read it at startup).
pub const TERRAIN_FILE: &str = "assets/gerach.terrain";
/// Where the built-in map is and where its data comes from (the central menu says it).
pub const ABOUT_GERACH: &str = "Map: Gerach to Rattelsdorf and Baunach, Bavaria. Map data © \
     OpenStreetMap contributors (ODbL). Elevation: DGM1 © Bayerische Vermessungsverwaltung \
     (CC BY 4.0).";
/// The same for a map baked in Saxony (the bake takes GeoSN's lidar there): GeoSN's licence
/// asks to say the heights were changed.
pub const ABOUT_SAXONY: &str = "Map: Saxony. Map data © OpenStreetMap contributors \
     (ODbL). Elevation: DGM1, Quelle: GeoSN, dl-de/by-2-0 (heights changed).";
/// The built-in map's centre (latitude, longitude), as it was baked.
pub const GERACH_CENTER: (f64, f64) = (50.0118569, 10.8455963);
/// The map's edge (see "The map's edge" in `src/editor/CLAUDE.md`): barricades close
/// every road for cars where it crosses the line this far in from the edge (m;
/// `Terrain::edge_barricades`), and a car whose middle is past the line this far in is
/// rescued (`Terrain::inside`).
pub const EDGE_BARRICADES: f32 = 100.0;
pub const EDGE_RESCUE: f32 = 20.0;
/// A car is set down on the road (R, the rescue past the edge, spawns, shops' kerb spots)
/// at least this far inside the barricades (m), never on the stub beyond them.
pub const SET_DOWN_IN: f32 = 10.0;
/// Maximum spacing of road ribbon vertices, along and across the road.
const DRAPE_STEP: f32 = 1.0;
/// Cell size of the grid of road segments, for looking up the surface (m).
const ROAD_CELL: f32 = 4.0;
/// What a baked file may hold, so a damaged one (a server's map may be anything) can't
/// ask for more memory than a map takes: the most it inflates to (bytes; Gerach 94 MB),
/// cells in its chunks (Gerach 28 M; its rectangle up to four times that), cells across a
/// chunk (48), the area of its chunks (m²; Gerach 1.14 × 10⁸),
/// a road's width or taper (m), how far off the map anything lies (m).
const MOST_INFLATED: usize = 1 << 30;
const MOST_CELLS: usize = 1 << 26;
const MOST_CHUNK: usize = 256;
const MOST_AREA: f32 = 4e8;
const MOST_WIDTH: f32 = 1000.0;
const OFF_MAP: f32 = 1000.0;
/// A corner's spokes are divided about this finely (m), its surface following the roads'
/// where it meets them (see `Terrain::settle_corners`).
const CORNER_LATTICE: f32 = 1.5;
/// Where roads overlap (junctions), the surface blends them, each by how far inside its
/// edge the point is, fading out over this distance towards the road's ends (m), so the
/// surface stays continuous where a side road's crown meets a main road's camber.
const ROAD_FADE: f32 = 3.0;
/// Roads meeting at a junction also blend into each other out to this far beyond their
/// edges (m): where two roads leaving a junction at different grades part, their edges
/// meet at one height instead of a step, and the surface warps between them over this.
const JOIN_REACH: f32 = 2.0;
/// How far `Terrain::road_edge` looks (m): the road grid's cell and `JOIN_REACH`.
const EDGE_REACH: f32 = ROAD_CELL + JOIN_REACH;
/// A surface carries something at most this far below it (m): a car on a bridge is on the
/// deck, one under it on the road below.
const LEVEL_REACH: f32 = 1.0;
/// Where a better road covers a lesser one, the lesser one's ribbon is drawn only up to
/// this far under the better one's edge (m), so no slit opens between them.
const SEAM_OVERLAP: f32 = 0.03;
/// A kerb's top edge is bevelled this far across and down (m): the bake raises sidewalks
/// 10 cm over the road's edge.
const KERB_BEVEL: f32 = 0.03;
/// How far a kerb's face reaches down below the sidewalk (m), under the road's edge.
const KERB_FACE: f32 = 0.2;
const KERB_COLOR: [f32; 4] = [0.58, 0.57, 0.55, 1.0];

/// Where the cars start: they're placed on the nearest paved road, facing along it in the
/// direction closest to the heading. Not part of the map: the server says where (alone,
/// it's the default, in Gerach).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Spawn {
    /// Map point (x east, z south, m).
    pub at: Vec2,
    /// Compass degrees (0 north, 90 east); none faces the way with more road behind.
    pub heading: Option<f32>,
}

impl Spawn {
    /// In Gerach, facing south.
    pub const DEFAULT: Spawn = Spawn {
        at: Vec2::new(-2984.5, -2007.2),
        heading: Some(180.0),
    };

    /// Where to start on a map when nobody says: on the built-in map (Gerach), `DEFAULT`;
    /// on any other, the paved road nearest its centre.
    pub fn for_map(terrain: &Terrain) -> Spawn {
        match terrain.frame {
            Some(frame) if frame.center != GERACH_CENTER => Spawn {
                at: Vec2::ZERO,
                heading: None,
            },
            _ => Self::DEFAULT,
        }
    }

    /// The heading as a direction in the map frame (x east, z south).
    fn direction(&self) -> Option<Vec2> {
        let h = self.heading?.to_radians();
        Some(Vec2::new(h.sin(), -h.cos()))
    }
}

impl Spawn {
    /// Reads "x z [heading]" (map metres, compass degrees; spaces or commas between).
    pub fn parse(text: &str) -> Result<Self, String> {
        let numbers: Vec<f32> = text
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().map_err(|_| format!("not a number: {s}")))
            .collect::<Result<_, _>>()?;
        if numbers.iter().any(|n| !n.is_finite()) {
            return Err(format!("not a point: {text}"));
        }
        match numbers[..] {
            [x, z] => Ok(Spawn {
                at: Vec2::new(x, z),
                heading: None,
            }),
            [x, z, heading] => Ok(Spawn {
                at: Vec2::new(x, z),
                heading: Some(heading),
            }),
            _ => Err(format!("x z [heading], not {text}")),
        }
    }
}

impl Default for Spawn {
    fn default() -> Self {
        Self::DEFAULT
    }
}

pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        // An app on another map (the server's `--map`, the editors') puts it in first.
        if !app.world().contains_resource::<Terrain>() {
            app.insert_resource(Terrain::load());
        }
        app.init_resource::<Spawn>();
    }
}

/// A road's surface, or a waterway (numbered as in the baked file).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoadKind {
    Asphalt,
    Gravel,
    Water,
    Cobbles,
    Dirt,
    /// A sidewalk's concrete slabs.
    Slabs,
    /// A cycle track's red asphalt.
    Track,
}

impl RoadKind {
    /// Bottom to top, as the map draws them.
    pub const ALL: [RoadKind; 7] = [
        RoadKind::Water,
        RoadKind::Dirt,
        RoadKind::Gravel,
        RoadKind::Slabs,
        RoadKind::Track,
        RoadKind::Cobbles,
        RoadKind::Asphalt,
    ];

    /// The kind a baked file's byte stands for, if any.
    fn from_byte(byte: u8) -> Option<Self> {
        [
            RoadKind::Asphalt,
            RoadKind::Gravel,
            RoadKind::Water,
            RoadKind::Cobbles,
            RoadKind::Dirt,
            RoadKind::Slabs,
            RoadKind::Track,
        ]
        .get(usize::from(byte))
        .copied()
    }

    /// Its place in `ALL`: where roads overlap, the higher one is drawn (see `outranks`).
    fn rank(self) -> usize {
        RoadKind::ALL.iter().position(|&k| k == self).unwrap()
    }

    /// Asphalt or stones.
    pub fn paved(self) -> bool {
        matches!(
            self,
            RoadKind::Asphalt | RoadKind::Cobbles | RoadKind::Slabs | RoadKind::Track
        )
    }

    pub fn surface(self) -> Surface {
        match self {
            RoadKind::Asphalt | RoadKind::Track => Surface::Asphalt,
            // Slabs grip as stones do.
            RoadKind::Cobbles | RoadKind::Slabs => Surface::Cobbles,
            RoadKind::Gravel => Surface::Gravel,
            RoadKind::Dirt => Surface::Dirt,
            RoadKind::Water => Surface::Water,
        }
    }

    /// How far the ribbon is drawn above the road's surface, so where roads overlap the
    /// better one shows (m).
    pub(crate) fn lift(self) -> f32 {
        match self {
            RoadKind::Asphalt => 0.012,
            RoadKind::Cobbles => 0.009,
            RoadKind::Slabs | RoadKind::Track => 0.008,
            RoadKind::Gravel => 0.006,
            RoadKind::Dirt => 0.003,
            // (Never drawn as a ribbon: see `water_mesh`.)
            RoadKind::Water => 0.0,
        }
    }

    /// Vertex colour of the ribbon (linear).
    pub fn color(self) -> [f32; 4] {
        match self {
            RoadKind::Asphalt => [0.24, 0.24, 0.26, 1.0],
            RoadKind::Cobbles => [0.36, 0.34, 0.33, 1.0],
            RoadKind::Gravel => [0.56, 0.49, 0.38, 1.0],
            RoadKind::Dirt => [0.42, 0.33, 0.24, 1.0],
            RoadKind::Water => [0.22, 0.42, 0.58, 1.0],
            RoadKind::Slabs => [0.50, 0.49, 0.47, 1.0],
            RoadKind::Track => [0.42, 0.16, 0.13, 1.0],
        }
    }
}

/// A road's class, from OSM's `highway` (links are their road's class): what its
/// markings follow (`markings.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RoadClass {
    Motorway,
    Trunk,
    Primary,
    Secondary,
    Tertiary,
    Unclassified,
    Residential,
    LivingStreet,
    Service,
    Track,
    /// Paths, sidewalks, waterways and anything else.
    Other,
}

impl RoadClass {
    /// The class a baked file's byte stands for, if any.
    fn from_byte(byte: u8) -> Option<Self> {
        use RoadClass::*;
        [
            Motorway,
            Trunk,
            Primary,
            Secondary,
            Tertiary,
            Unclassified,
            Residential,
            LivingStreet,
            Service,
            Track,
            Other,
        ]
        .get(usize::from(byte))
        .copied()
    }
}

/// The most lanes one way a road has (more are left out by the bake).
pub const MOST_LANES: usize = 8;

/// A road's lanes one way, from OSM's `lanes:forward`/`lanes:backward` (or a one-way
/// road's `lanes`), `turn:lanes*` and `change:lanes*`: how many (0: untagged, then today's
/// rules from `Road::lanes` apply) and per lane, from left to right as seen driving that
/// way, its turns and whether its lines may be crossed.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Lanes {
    pub count: u8,
    lanes: [Lane; MOST_LANES],
}

impl Lanes {
    /// The lanes from left to right as seen driving that way.
    pub fn lanes(&self) -> &[Lane] {
        &self.lanes[..usize::from(self.count)]
    }
}

/// One lane of a road (see `Lanes`).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Lane {
    /// Where it goes: `turn` bits (0: untagged).
    pub turns: u8,
    pub change: LaneChange,
}

/// A lane's turns as bits (`turn:lanes`; slight and sharp turns count as left and right).
/// `NONE`: tagged without a turn (no arrow).
pub mod turn {
    pub const LEFT: u8 = 1;
    pub const THROUGH: u8 = 2;
    pub const RIGHT: u8 = 4;
    pub const REVERSE: u8 = 8;
    pub const MERGE_TO_LEFT: u8 = 16;
    pub const MERGE_TO_RIGHT: u8 = 32;
    pub const NONE: u8 = 64;
    pub const ALL: u8 = 127;
}

/// A cycle lane along one side of a road (`cycleway*=lane`), painted only: traffic keeps
/// to its lanes.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum CycleLane {
    #[default]
    None,
    /// A "Schutzstreifen": cars may use it when they must (a narrow dashed line).
    Advisory,
    /// A "Radfahrstreifen" (`:lane=exclusive`): a broad solid line.
    Exclusive,
}

impl CycleLane {
    fn from_bits(bits: u8) -> Option<Self> {
        [Self::None, Self::Advisory, Self::Exclusive]
            .get(usize::from(bits))
            .copied()
    }
}

/// Whether one may cross a lane's lines (`change:lanes`).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum LaneChange {
    #[default]
    Untagged,
    Yes,
    /// Not over its left line.
    NotLeft,
    /// Not over its right line.
    NotRight,
    No,
}

impl LaneChange {
    fn from_byte(byte: u8) -> Option<Self> {
        use LaneChange::*;
        [Untagged, Yes, NotLeft, NotRight, No]
            .get(usize::from(byte))
            .copied()
    }
}

/// Traffic signals on a road (from a node of its way tagged `highway=traffic_signals` or
/// `crossing=traffic_signals`; the traffic's lights, `traffic::lights`).
#[derive(Clone, Debug)]
pub struct Signals {
    pub road: usize,
    /// How far along the road (m).
    pub along: f32,
}

/// A stop or give-way line across a road (from a node of its way tagged so).
#[derive(Clone, Debug)]
pub struct JunctionLine {
    pub road: usize,
    /// How far along the road (m).
    pub along: f32,
    pub stop: bool,
}

/// A zebra crossing on a road (from a node of its way tagged so).
#[derive(Clone, Debug)]
pub struct Zebra {
    pub road: usize,
    /// How far along the road (m).
    pub along: f32,
}

#[derive(Clone)]
pub struct Road {
    pub kind: RoadKind,
    pub class: RoadClass,
    /// OSM's `lanes` (0: untagged).
    pub lanes: u8,
    /// One way: 0 no, 1 along its points, −1 against them.
    pub oneway: i8,
    /// The width but at tapered ends (see `ends`, `width_at`).
    pub width: f32,
    pub bridge: bool,
    /// A path (footway, cycleway, forest path, pedestrian street): a surface like any
    /// road's, but not a road for cars (traffic, R, AI drivers and shops keep off it, see
    /// `for_cars`).
    pub path: bool,
    /// A sidewalk or cycle track (a path): raised by a kerb beside its road, its ground
    /// is its own wherever it covers a point (see `ground_and_roads`); it always runs
    /// with its road on its left.
    pub raised: bool,
    /// Its left edge is a kerb: bevelled (`KERB_BEVEL`), drawn with a kerb face.
    pub kerbed: bool,
    /// A carriageway of the motorway: a hard shoulder on its right as driven, part of its
    /// width (see `lanes.rs`)...
    pub shoulder: bool,
    /// ...but its rightmost lane is a merge or exit lane in the shoulder's place.
    pub in_shoulder: bool,
    /// A roundabout's ring (`junction=roundabout` or `circular`; one way unless tagged
    /// otherwise, in the bake).
    pub roundabout: bool,
    /// Its cycle lanes, left and right as seen along its points.
    pub cycle: [CycleLane; 2],
    /// Per end (first point, last point): the width there and the length it tapers to
    /// `width` over (0: no taper), where the road runs on into a wider one.
    pub ends: [(f32, f32); 2],
    /// The lanes going along its points and against them (see `Lanes`).
    pub forward: Lanes,
    pub backward: Lanes,
    /// Per end (first point, last point): the road and which of its ends (0 first, 1 last)
    /// it runs on into, where those two are the only roads there (on the ground or not,
    /// both paths or neither). Every tapered end has one: the wider road.
    pub runs_into: [Option<(usize, usize)>; 2],
    /// Per end: the direction (first point to last) its ribbon ends square to, where it
    /// meets another road's end at an angle (halfway between the two), so no wedge opens
    /// between them on the outside of the bend.
    joins: [Option<Vec2>; 2],
    /// The other roads on the ground it shares a point with (sorted): they blend into each
    /// other near where they meet (`JOIN_REACH`).
    pub(crate) meets: Vec<u32>,
    /// The surface falls this much per metre from the middle to the edges.
    pub crown: f32,
    /// Centreline in the xz plane (x east, z south), about a metre apart.
    pub points: Vec<Vec2>,
    /// The centreline's height at each point (waterways: their water's surface).
    pub heights: Vec<f32>,
    /// Distance along the road to each point.
    pub(crate) along: Vec<f32>,
    /// How uneven its surface is (ISO 8608's displacement spectrum at 0.1 cycles per
    /// metre, in 10⁻⁶ m³: class A is 16), and that unevenness.
    pub roughness: f32,
    waves: Waves,
    /// Speed bumps and potholes, by how far along the road they are.
    pub features: Vec<Feature>,
}

impl Road {
    /// The width `along` metres from the first point: `width`, widened towards each
    /// tapered end's width with a smoothstep (as the bake's `Road::width_at`).
    pub fn width_at(&self, along: f32) -> f32 {
        let total = self.along[self.along.len() - 1];
        let mut width = self.width;
        for (&(end, length), from_end) in self.ends.iter().zip([along, total - along]) {
            if length > 0.0 {
                let t = (1.0 - from_end / length).clamp(0.0, 1.0);
                width += (end - self.width) * t * t * (3.0 - 2.0 * t);
            }
        }
        width
    }

    /// A road for cars: not a waterway or a path. Only these carry traffic, AI drivers'
    /// lines, a car put back on the road (R) and the shops' markers.
    pub fn for_cars(&self) -> bool {
        self.kind != RoadKind::Water && !self.path
    }

    /// The widest the road gets.
    pub fn widest(&self) -> f32 {
        self.ends.iter().fold(self.width, |w, e| w.max(e.0))
    }

    /// The unevenness and the features at `along` metres along and `right` of the
    /// centreline, `margin` inside the edge: height, and slope along and rightward.
    fn relief(&self, along: f32, right: f32, margin: f32) -> (f32, Vec2) {
        let (mut height, mut slope) = self.waves.at(along, right, margin);
        for feature in &self.features {
            let (h, s) = feature.at(along, right);
            height += h;
            slope += s;
        }
        (height, slope)
    }

    /// Whether a feature reaches within `distance` of `along`.
    fn feature_near(&self, along: f32, distance: f32) -> bool {
        self.features
            .iter()
            .any(|f| (f.along - along).abs() < f.reach() + distance)
    }
}

/// Whether road `a` is drawn over road `b` where they overlap (and its surface is the one
/// under the wheels): the better kind, else the wider one, else the later one.
fn outranks(roads: &[Road], a: usize, b: usize) -> bool {
    let key = |r: usize| (!roads[r].path, roads[r].kind.rank(), roads[r].width, r);
    key(a) > key(b)
}

/// The ground somewhere: its height, upward normal, and what it is.
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    pub height: f32,
    pub normal: Vec3,
    pub surface: Surface,
}

#[derive(Resource, Clone)]
pub struct Terrain {
    /// Grid cells of the rectangle round the map's chunks along x and z; each cell is two
    /// triangles.
    cells_x: usize,
    cells_z: usize,
    cell: f32,
    /// Chunk side in cells.
    chunk_cells: usize,
    /// The rectangle round the map's chunks, which of them are on the map (see `has`) and
    /// how far each is from the edge.
    layout: Layout,
    /// The rectangle's first chunk on the map's chunk grid (see `grid_origin`).
    first: IVec2,
    /// The chunks on the map (row-major in z over the rectangle), each with its heights;
    /// `Layout::table` finds a chunk's.
    chunks: Vec<Chunk>,
    /// Height above sea level of the map's y = 0 (its lowest point).
    pub base: f32,
    /// Where the map is on Earth: its centre and the UTM zone its x and z are aligned
    /// with (`None` for the test grounds).
    pub frame: Option<crate::osm::Frame>,
    pub roads: Vec<Road>,
    /// The insides of turns between roads leaving a junction, curbed.
    pub corners: Vec<Corner>,
    /// The bushes and small trees of the front gardens.
    pub plants: Vec<Plant>,
    /// Stop and give-way lines across the roads.
    pub junction_lines: Vec<JunctionLine>,
    /// Traffic signals on the roads.
    pub signals: Vec<Signals>,
    /// The zebra crossings (painted only: traffic doesn't stop for them).
    pub zebras: Vec<Zebra>,
    /// Per chunk, its lake's levels if a lake reaches into it (see `water`).
    lakes: Vec<Option<Box<water::LakeChunk>>>,
    /// The road segments and corners near each cell, for `surface`.
    /// Shared by clones (it never changes once built; a map made anew builds its own).
    road_grid: std::sync::Arc<RoadGrid>,
    pub buildings: Vec<Building>,
    /// Fences, walls, hedges and guard rails.
    pub fences: Vec<Fence>,
    /// Houses and tree trunks as boxes, for collisions (filled in at startup, see
    /// `obstacles.rs`; empty in tests unless built).
    pub obstacles: Obstacles,
    /// A hash of the baked file it was read from (0 for the test grounds): players on a
    /// server must all drive the same map.
    pub fingerprint: u64,
}

#[derive(Clone)]
struct Chunk {
    /// Its index in the rectangle (row-major in z).
    index: usize,
    /// Resolution as a step in grid cells (1 is full detail).
    step: usize,
    /// Land use class per cell at that resolution, row-major in z (classes as in `tools/bake`).
    classes: Vec<u8>,
    /// Heights at its full-detail grid vertices, `(chunk cells + 1)²`, row-major in z (a
    /// coarse chunk's on its coarse triangles, `on_coarse_grid`). A vertex on the side
    /// two chunks share has the same height in both (`Terrain::share_edges`).
    heights: Vec<f32>,
    /// Per full-detail cell (row-major in z), one bit: split along its b–c diagonal rather
    /// than a–d (`split_bc`; empty for coarse chunks: always a–d). Every user of the
    /// grid's triangles asks `splits_bc`, so the physics drives on what is drawn.
    splits: Vec<u64>,
}

impl Chunk {
    /// Whether its cell (`lx`, `lz`) (in full-detail cells from its corner) is split b–c.
    fn splits_bc(&self, lx: usize, lz: usize, n: usize) -> bool {
        let k = lz * n + lx;
        self.splits
            .get(k / 64)
            .is_some_and(|w| w >> (k % 64) & 1 != 0)
    }
}

/// A chunk in `Layout::edge`: off the map.
const OUT: u8 = 0;
/// On the map, with a chunk that's out within `grid::LOOK` chunks.
const NEAR_EDGE: u8 = 1;
/// On the map, farther in.
const DEEP: u8 = 2;

/// Where the map's chunks are: the rectangle round them (cells, chunks), which are on the
/// map, and for each how near the edge it is.
#[derive(Clone)]
struct Layout {
    /// The rectangle's lower corner (m from the frame's centre).
    lo: Vec2,
    /// A chunk's side (m).
    side: f32,
    chunks_x: usize,
    chunks_z: usize,
    /// Per chunk of the rectangle (row-major in z): `OUT`, `NEAR_EDGE` or `DEEP`.
    edge: Vec<u8>,
    /// Per chunk of the rectangle: its place in `Terrain::chunks`; for a chunk that's out,
    /// the nearest chunk on the map's (what's past the edge is drawn from).
    table: Vec<u32>,
}

impl Layout {
    fn new(
        lo: Vec2,
        cell: f32,
        chunk_cells: usize,
        chunks_x: usize,
        chunks_z: usize,
        inside: &[bool],
    ) -> Self {
        let count = chunks_x * chunks_z;
        let mut layout = Self {
            lo,
            side: chunk_cells as f32 * cell,
            chunks_x,
            chunks_z,
            edge: inside.iter().map(|&i| if i { DEEP } else { OUT }).collect(),
            table: vec![u32::MAX; count],
        };
        // Places of the chunks on the map, then for the others the nearest's (a search
        // out from all of them at once).
        let mut queue = std::collections::VecDeque::new();
        let mut slot = 0;
        for (i, &inside) in inside.iter().enumerate() {
            if inside {
                layout.table[i] = slot;
                slot += 1;
                queue.push_back(i);
            }
        }
        let at = |i: usize| IVec2::new((i % chunks_x) as i32, (i / chunks_x) as i32);
        while let Some(i) = queue.pop_front() {
            for d in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                if let Some(j) = layout.index(at(i) + d)
                    && layout.table[j] == u32::MAX
                {
                    layout.table[j] = layout.table[i];
                    queue.push_back(j);
                }
            }
        }
        let look = grid::LOOK;
        for i in 0..count {
            let near = inside[i]
                && (-look..=look)
                    .any(|dz| (-look..=look).any(|dx| !layout.has(at(i) + IVec2::new(dx, dz))));
            if near {
                layout.edge[i] = NEAR_EDGE;
            }
        }
        layout
    }

    /// The index of chunk `c` (chunks from the rectangle's corner), if in the rectangle.
    fn index(&self, c: IVec2) -> Option<usize> {
        let inside =
            c.x >= 0 && c.y >= 0 && c.x < self.chunks_x as i32 && c.y < self.chunks_z as i32;
        inside.then(|| c.y as usize * self.chunks_x + c.x as usize)
    }

    /// Whether chunk `c` (chunks from the rectangle's corner) is on the map.
    fn has(&self, c: IVec2) -> bool {
        self.index(c).is_some_and(|i| self.edge[i] != OUT)
    }

    fn has_index(&self, i: usize) -> bool {
        self.edge.get(i).is_some_and(|&e| e != OUT)
    }

    /// The rectangle's upper corner.
    fn hi(&self) -> Vec2 {
        self.lo + Vec2::new(self.chunks_x as f32, self.chunks_z as f32) * self.side
    }

    /// The chunk (from the rectangle's corner) `p` is in, whether in the rectangle or not.
    fn chunk_of(&self, p: Vec2) -> IVec2 {
        ((p - self.lo) / self.side).floor().as_ivec2()
    }

    /// How far `p` is from the nearest chunk that's out (`grid::distance_out`).
    fn distance_out(&self, p: Vec2) -> f32 {
        match self.index(self.chunk_of(p)).map(|i| self.edge[i]) {
            None | Some(OUT) => 0.0,
            Some(DEEP) => grid::LOOK as f32 * self.side,
            Some(_) => grid::distance_out(self.lo, self.side, |c| self.has(c), p),
        }
    }
}

/// The inside of a turn between two roads leaving a junction, filled out to an arc: a fan
/// of triangles around its first point (x, height, z). Its surface is divided along the
/// fan's spokes (from the first point to each of the arc's), and its heights there follow
/// the roads' surface where they meet them (`Terrain::settle_corners`).
#[derive(Clone)]
pub struct Corner {
    pub kind: RoadKind,
    pub points: Vec<Vec3>,
    /// How many pieces each spoke is divided into, and per spoke the heights at its
    /// division points, from the first point out (empty: the fan's flat triangles).
    divisions: usize,
    spokes: Vec<Vec<f32>>,
}

impl Corner {
    fn new(kind: RoadKind, points: Vec<Vec3>) -> Self {
        Self {
            kind,
            points,
            divisions: 1,
            spokes: Vec::new(),
        }
    }

    /// Division point `k` of spoke `s` (to arc point `s`), at its height.
    fn spoke_point(&self, s: usize, k: usize) -> Vec3 {
        let (e, b) = (self.points[0], self.points[s + 1]);
        let p = e + (b - e) * (k as f32 / self.divisions as f32);
        match self.spokes.get(s) {
            Some(heights) => p.with_y(heights[k]),
            None => p,
        }
    }

    /// Its fan's triangles in the xz plane (heights as the fan's).
    fn fan(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        let e = self.points[0];
        self.points[1..].windows(2).map(move |w| [e, w[0], w[1]])
    }

    /// Its outline at the height it's drawn at (the ground's, `cut`, follows it): from the
    /// first point out along the first spoke, round the arc, and back along the last.
    fn outline(&self) -> Vec<Vec3> {
        let (n, last) = (self.divisions, self.points.len() - 2);
        let lift = Vec3::Y * self.kind.lift();
        let mut out: Vec<Vec3> = (0..=n).map(|k| self.spoke_point(0, k)).collect();
        out.extend((1..=last).map(|s| self.spoke_point(s, n)));
        out.extend((0..n).rev().map(|k| self.spoke_point(last, k)));
        out.iter().map(|p| *p + lift).collect()
    }

    /// Height and upward normal of its surface at `p`, if it's inside.
    fn at(&self, p: Vec2) -> Option<(f32, Vec3)> {
        let e = self.points[0];
        for (t, w) in self.points[1..].windows(2).enumerate() {
            let (b, c) = (w[0], w[1]);
            let (eb, ec) = (b.xz() - e.xz(), c.xz() - e.xz());
            let det = eb.perp_dot(ec);
            if det.abs() < 1e-9 {
                continue;
            }
            let ep = p - e.xz();
            let (u, v) = (ep.perp_dot(ec) / det, eb.perp_dot(ep) / det);
            if u >= -1e-4 && v >= -1e-4 && u + v <= 1.0 + 1e-4 {
                // Between the spokes `t` and `t + 1`, in the strip from division `k` out:
                // the quad's triangle the point is in.
                let n = self.divisions;
                let k = (((u + v) * n as f32).max(0.0) as usize).min(n - 1);
                let q = |s, k| self.spoke_point(s, k);
                let (a, b, c, d) = (q(t, k), q(t + 1, k), q(t + 1, k + 1), q(t, k + 1));
                // Split along a–c; the innermost strip is one triangle (a and b are the
                // first point).
                let side = (c.xz() - a.xz()).perp_dot(p - a.xz());
                let turn = (c.xz() - a.xz()).perp_dot(b.xz() - a.xz());
                let tri = if k > 0 && side * turn >= 0.0 {
                    [a, b, c]
                } else {
                    [a, c, d]
                };
                let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
                if normal.y.abs() < 1e-6 {
                    continue;
                }
                let normal = if normal.y < 0.0 { -normal } else { normal };
                let h = tri[0].y
                    - (normal.x * (p.x - tri[0].x) + normal.z * (p.y - tri[0].z)) / normal.y;
                return Some((h, normal));
            }
        }
        None
    }
}

#[derive(Clone)]
pub struct Building {
    /// Storeys tagged in OSM, or 0 if unknown.
    pub levels: f32,
    /// Footprint outline in the xz plane.
    pub outline: Vec<Vec2>,
    /// A flat roof: a piece of a building the bake split into rectangles.
    pub flat: bool,
    /// Its OSM id (a way's, or a relation's with bit 62 set): its looks are hashed from it.
    pub id: u64,
    pub kind: BuildingKind,
    /// `roof:shape`, if tagged.
    pub roof: Option<RoofShape>,
    /// `roof:colour` and `building:colour`, if tagged (linear).
    pub roof_colour: Option<[f32; 4]>,
    pub wall_colour: Option<[f32; 4]>,
    /// The way to the nearest road for cars from its middle (unit), if one is near: its
    /// door and front garden face it.
    pub front: Option<Vec2>,
    /// In a village's old core (near its church): some there are half-timbered.
    pub core: bool,
}

/// A bush or tree the bake placed: in a front garden (`gardens.rs`) or in the open
/// country (`country.rs`), drawn with the forest's (`trees.rs`); a tree's trunk is an
/// obstacle.
#[derive(Clone)]
pub struct Plant {
    pub at: Vec2,
    pub kind: PlantKind,
    /// Its height (m).
    pub size: f32,
}

/// What a plant is (its byte in the map file).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlantKind {
    Bush = 0,
    /// A small tree in a front garden.
    GardenTree = 1,
    /// A broadleaf in the open country (avenues, field edges, alone in a field).
    Broadleaf = 2,
    /// A fruit tree (orchards, the farm tracks' avenues).
    Fruit = 3,
    /// A slim tree on a stream's bank (alder, willow).
    Bank = 4,
}

impl PlantKind {
    pub fn from_byte(byte: u8) -> Option<Self> {
        [
            Self::Bush,
            Self::GardenTree,
            Self::Broadleaf,
            Self::Fruit,
            Self::Bank,
        ]
        .get(usize::from(byte))
        .copied()
    }
}

impl Terrain {
    /// The map the apps start with: on native, the baked file in `assets/` as it is on disk
    /// (so a fresh bake shows up without recompiling), else the copy built into the game.
    /// The web build has none: it starts on `empty` until the server's map is loaded.
    pub fn load() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = Self::file() {
            match std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| Self::parse(&b))
            {
                Ok(terrain) => {
                    info!("Map loaded from {}", path.display());
                    return terrain;
                }
                Err(e) => warn!(
                    "Couldn't load {}: {e}; using the built-in map",
                    path.display()
                ),
            }
        }
        Self::fallback()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn fallback() -> Self {
        Self::baked()
    }

    #[cfg(target_arch = "wasm32")]
    fn fallback() -> Self {
        Self::empty()
    }

    /// The baked file `load` reads (none on the web): what a server on the built-in map
    /// sends, and what a game told of that map by a server loads without a download.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn built_in() -> Vec<u8> {
        Self::file()
            .and_then(|path| std::fs::read(path).ok())
            .unwrap_or_else(|| BAKED.to_vec())
    }

    /// Reads a baked map file.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read(path: &std::path::Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Where the baked map file is on disk: `assets/gerach.terrain` from the working
    /// directory, or in the source tree the game was built from.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn file() -> Option<std::path::PathBuf> {
        [
            std::path::PathBuf::from(TERRAIN_FILE),
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(TERRAIN_FILE),
        ]
        .into_iter()
        .find(|path| path.is_file())
    }

    /// The map built into the game.
    #[cfg(all(not(test), not(target_arch = "wasm32")))]
    pub fn baked() -> Self {
        Self::parse(BAKED).expect("the built-in map is broken")
    }

    /// In the tests, read once and copied: most tests need the map, and reading it takes
    /// over a second.
    #[cfg(test)]
    pub fn baked() -> Self {
        static BAKED_MAP: std::sync::LazyLock<Terrain> =
            std::sync::LazyLock::new(|| Terrain::parse(BAKED).expect("the built-in map is broken"));
        BAKED_MAP.clone()
    }

    /// Parses a baked map (format described in `tools/bake`). Chunks are stored at
    /// different resolutions; the full-detail height grid is rebuilt from them, with the
    /// vertices of coarse chunks lying on their coarse triangles, so physics queries match
    /// the rendered surface exactly.
    pub fn parse(file: &[u8]) -> Result<Self, String> {
        let inflated = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(file, MOST_INFLATED)
            .map_err(|_| "the file is corrupt".to_string())?;
        if inflated.len() < 8 || &inflated[..4] != b"CSTR" {
            return Err("not a baked terrain file".into());
        }
        let mut r = Bytes(&inflated);
        r.take(4)?;
        let version = r.u32()?;
        if version != 32 {
            return Err(format!("unsupported terrain version {version}"));
        }
        let cell = r.f32()?;
        let chunk_cells = r.u32()? as usize;
        let base = r.f32()?;
        let (lat, lon, zone) = (r.f64()?, r.f64()?, r.u8()?);
        if !(lat.abs() <= 90.0 && lon.abs() <= 180.0 && (1..=60).contains(&zone)) {
            return Err(format!("{lat}, {lon} (zone {zone}) isn't on Earth"));
        }
        // The chunk grid's origin (cells from the centre), the rectangle's first chunk on
        // it and its size in chunks.
        let origin = [r.u32()? as i32, r.u32()? as i32].map(i64::from);
        let first = [r.u32()? as i32, r.u32()? as i32].map(i64::from);
        let (chunks_x, chunks_z) = (r.u32()? as usize, r.u32()? as usize);
        let (cells_x, cells_z) = (
            chunks_x.saturating_mul(chunk_cells),
            chunks_z.saturating_mul(chunk_cells),
        );
        // The rectangle may be mostly out (memory follows the chunks on it, below), but
        // within the reach's square.
        let shape = (1..=MOST_CHUNK).contains(&chunk_cells)
            && chunks_x > 0
            && chunks_z > 0
            && cells_x.saturating_mul(cells_z) <= 4 * MOST_CELLS;
        if !shape {
            return Err(format!(
                "{chunks_x} × {chunks_z} chunks of {chunk_cells} cells isn't a map"
            ));
        }
        if cell.is_nan() || cell <= 0.0 {
            return Err(format!("cells of {cell} m"));
        }
        // The rectangle's lower corner (cells from the centre), within reach.
        let corner = [0, 1].map(|k| origin[k] + first[k] * chunk_cells as i64);
        let reach = |c: i64, cells: usize| {
            let (lo, hi) = (
                c as f64 * f64::from(cell),
                (c + cells as i64) as f64 * f64::from(cell),
            );
            lo >= -2.0 * f64::from(grid::MOST_REACH) && hi <= 2.0 * f64::from(grid::MOST_REACH)
        };
        if !(reach(corner[0], cells_x) && reach(corner[1], cells_z)) {
            return Err(format!("a map at {corner:?} cells from its centre"));
        }
        let lo = Vec2::new(corner[0] as f32, corner[1] as f32) * cell;
        let frame = Some(crate::osm::Frame::in_zone(lat, lon, zone));
        let count = chunks_x * chunks_z;
        let mask = r.take(count.div_ceil(8))?;
        let inside: Vec<bool> = (0..count)
            .map(|k| mask[k / 8] >> (k % 8) & 1 != 0)
            .collect();
        let kept = inside.iter().filter(|&&i| i).count();
        if kept == 0 {
            return Err("no chunk is on the map".into());
        }
        let kept_cells = kept.saturating_mul(chunk_cells * chunk_cells);
        let area = kept_cells as f32 * cell * cell;
        if kept_cells > MOST_CELLS || area > MOST_AREA {
            return Err(format!("a map of {kept} chunks, {area} m², is too big"));
        }
        // The least a chunk takes: its step, 2 × 2 heights of 2 bytes, a class.
        if kept.saturating_mul(10) > r.0.len() {
            return Err(CUT_SHORT.into());
        }
        let n = chunk_cells;
        let mut chunks = Vec::with_capacity(kept);
        for (index, _) in inside.iter().enumerate().filter(|(_, i)| **i) {
            let step = r.u8()? as usize;
            if step == 0 || !chunk_cells.is_multiple_of(step) {
                return Err(format!("a chunk in steps of {step} cells"));
            }
            let m = chunk_cells / step;
            let coarse = predicted_heights(&mut r, m + 1)?;
            let mut heights = Vec::with_capacity((n + 1) * (n + 1));
            for lz in 0..=n {
                for lx in 0..=n {
                    heights.push(on_coarse_grid(&coarse, m, step, lx, lz));
                }
            }
            let classes = r.take(m * m)?.to_vec();
            chunks.push(Chunk {
                index,
                step,
                classes,
                heights,
                splits: Vec::new(),
            });
        }
        let layout = Layout::new(lo, cell, chunk_cells, chunks_x, chunks_z, &inside);
        let first = IVec2::new(first[0] as i32, first[1] as i32);
        // A width (m) or a taper's length, within reason.
        let width = |r: &mut Bytes| -> Result<f32, String> {
            let width = r.f32()?;
            if (0.0..=MOST_WIDTH).contains(&width) {
                Ok(width)
            } else {
                Err(format!("a road {width} m wide"))
            }
        };
        let kind = |byte: u8, kind: Option<RoadKind>| {
            kind.ok_or_else(|| format!("no road is of kind {byte}"))
        };
        // A road: kind, flags (a bridge, a path), class, lanes, oneway, cycle lanes,
        // width, crown, roughness, its ends, lanes each way, the roads its ends run on into, then its
        // points (at least two; each step 6 bytes).
        let count = r.count(6 + 3 * 4 + 4 * 4 + 2 + 2 * 5 + 4 + 3 * 4 + 6)?;
        let mut roads: Vec<Road> = Vec::with_capacity(count);
        for _ in 0..count {
            let byte = r.u8()?;
            let (kind, flags) = (kind(byte, RoadKind::from_byte(byte))?, r.u8()?);
            let (bridge, path) = (flags & 1 != 0, flags & 2 != 0);
            let (raised, kerbed) = (flags & 4 != 0, flags & 8 != 0);
            let (shoulder, in_shoulder) = (flags & 16 != 0, flags & 32 != 0);
            let roundabout = flags & 64 != 0;
            let byte = r.u8()?;
            let class =
                RoadClass::from_byte(byte).ok_or_else(|| format!("no road is of class {byte}"))?;
            let lanes = r.u8()?;
            let oneway = match r.u8()? {
                0 => 0,
                1 => 1,
                2 => -1,
                byte => return Err(format!("a road one way by {byte}")),
            };
            let byte = r.u8()?;
            let cycle = [byte & 3, byte >> 2 & 3].map(CycleLane::from_bits);
            let [Some(left), Some(right)] = cycle else {
                return Err(format!("cycle lanes {byte}"));
            };
            let cycle = [left, right];
            let (width_here, crown, roughness) = (width(&mut r)?, r.f32()?, r.f32()?);
            let ends = [
                (width(&mut r)?, width(&mut r)?),
                (width(&mut r)?, width(&mut r)?),
            ];
            // Per lane: turns, change.
            let mut ways = [Lanes::default(); 2];
            for way in &mut ways {
                way.count = r.u8()?;
                if usize::from(way.count) > MOST_LANES {
                    return Err(format!("a road of {} lanes one way", way.count));
                }
                for lane in &mut way.lanes[..usize::from(way.count)] {
                    let (turns, byte) = (r.u8()?, r.u8()?);
                    let change = LaneChange::from_byte(byte)
                        .ok_or_else(|| format!("no lane change is {byte}"))?;
                    lane.turns = turns & turn::ALL;
                    lane.change = change;
                }
            }
            let [forward, backward] = ways;
            let mut runs_into = [None; 2];
            for into in &mut runs_into {
                let (road, end) = (r.u32()?, r.u8()?);
                if road != u32::MAX {
                    if road as usize >= count || end > 1 {
                        return Err(format!("a road running into road {road}'s end {end}"));
                    }
                    *into = Some((road as usize, usize::from(end)));
                }
            }
            // Centimetres along, millimetres up: the first point, then steps.
            let count = r.u32()? as usize;
            if count < 2 {
                return Err(format!("a road of {count} points"));
            }
            let mut at = [r.u32()? as i32, r.u32()? as i32, r.u32()? as i32];
            let (mut points, mut heights) = (Vec::new(), Vec::new());
            if (count - 1).saturating_mul(6) > r.0.len() {
                return Err(CUT_SHORT.into());
            }
            for i in 0..count {
                if i > 0 {
                    for v in &mut at {
                        *v = v.wrapping_add(i32::from(r.u16()? as i16));
                    }
                }
                points.push(on_map(
                    Vec2::new(at[0] as f32, at[1] as f32) / 100.0,
                    &layout,
                )?);
                heights.push(at[2] as f32 / 1000.0);
            }
            let mut along = vec![0.0];
            for pair in points.windows(2) {
                along.push(along[along.len() - 1] + pair[0].distance(pair[1]));
            }
            // The same bumps whatever else changes in the map.
            let start = (points[0] * 100.0).as_ivec2();
            let seed = (start.x as u32).wrapping_mul(73_856_093)
                ^ (start.y as u32).wrapping_mul(19_349_663);
            roads.push(Road {
                kind,
                class,
                lanes,
                oneway,
                width: width_here,
                bridge,
                path,
                raised,
                kerbed,
                shoulder,
                in_shoulder,
                roundabout,
                cycle,
                ends,
                forward,
                backward,
                runs_into,
                joins: [None; 2],
                meets: Vec::new(),
                crown,
                points,
                heights,
                along,
                roughness,
                waves: Waves::new(roughness, seed),
                features: Vec::new(),
            });
        }
        join_ends(&mut roads);
        find_meetings(&mut roads);
        for _ in 0..r.count(4 + 1 + 4 * 4)? {
            let road = r.u32()? as usize;
            let byte = r.u8()?;
            let kind = Feature::kind_from_byte(byte)
                .ok_or_else(|| format!("no road feature is of kind {byte}"))?;
            let (along, right, size, height) = (r.f32()?, r.f32()?, r.f32()?, r.f32()?);
            let road = (roads.get_mut(road)).ok_or_else(|| format!("no road {road}"))?;
            road.features.push(Feature {
                kind,
                along,
                right,
                size,
                height,
            });
        }
        // A stop or give-way line or traffic signals: road, kind, along.
        let count = r.count(4 + 1 + 4)?;
        let (mut junction_lines, mut signals) = (Vec::with_capacity(count), Vec::new());
        for _ in 0..count {
            let road = r.u32()? as usize;
            let kind = r.u8()?;
            let along = r.f32()?;
            let length = (roads.get(road)).ok_or_else(|| format!("no road {road}"))?;
            if !(0.0..=length.along[length.along.len() - 1] + 1.0).contains(&along) {
                return Err(format!("a junction line {along} m along road {road}"));
            }
            match kind {
                0 | 1 => junction_lines.push(JunctionLine {
                    road,
                    along,
                    stop: kind == 1,
                }),
                2 => signals.push(Signals { road, along }),
                _ => return Err(format!("a junction line of kind {kind}")),
            }
        }
        // A zebra crossing: road, along.
        let count = r.count(4 + 4)?;
        let mut zebras = Vec::with_capacity(count);
        for _ in 0..count {
            let road = r.u32()? as usize;
            let along = r.f32()?;
            let length = (roads.get(road)).ok_or_else(|| format!("no road {road}"))?;
            if !(0.0..=length.along[length.along.len() - 1] + 1.0).contains(&along) {
                return Err(format!("a zebra {along} m along road {road}"));
            }
            zebras.push(Zebra { road, along });
        }
        // A building: levels, its outline (at least three points), flat, id, kind, roof,
        // two colours, front, core.
        let count = r.count(4 + 4 + 3 * 8 + 1 + 8 + 1 + 1 + 2 * 4 + 2 * 4 + 1)?;
        let mut buildings = Vec::with_capacity(count);
        for _ in 0..buildings.capacity() {
            let levels = r.f32()?;
            let points = r.count(8)?;
            if points < 3 {
                return Err(format!("a building of {points} points"));
            }
            let outline = (0..points)
                .map(|_| r.point(&layout))
                .collect::<Result<_, _>>()?;
            let flat = r.u8()? == 1;
            let id = u64::from_le_bytes(r.array()?);
            let byte = r.u8()?;
            let kind = BuildingKind::from_byte(byte)
                .ok_or_else(|| format!("no building is of kind {byte}"))?;
            let byte = r.u8()?;
            let roof =
                RoofShape::from_byte(byte).ok_or_else(|| format!("no roof is of shape {byte}"))?;
            // A colour: whether tagged, then sRGB.
            let mut colour = || -> Result<Option<[f32; 4]>, String> {
                let [tagged, red, green, blue] = r.array()?;
                let linear = |c: u8| (f32::from(c) / 255.0).powf(2.2);
                Ok((tagged == 1).then(|| [linear(red), linear(green), linear(blue), 1.0]))
            };
            let (roof_colour, wall_colour) = (colour()?, colour()?);
            let front = Vec2::new(r.f32()?, r.f32()?);
            let front = (front.length_squared() > 0.5).then(|| front.normalize());
            let core = r.u8()? == 1;
            buildings.push(Building {
                levels,
                outline,
                flat,
                id,
                kind,
                roof,
                roof_colour,
                wall_colour,
                front,
                core,
            });
        }
        let count = r.count(1 + 4 + 4)?;
        let mut fences = Vec::with_capacity(count);
        for _ in 0..fences.capacity() {
            let byte = r.u8()?;
            let kind =
                FenceKind::from_byte(byte).ok_or_else(|| format!("no fence is of kind {byte}"))?;
            let height = r.f32()?;
            let points = (0..r.count(8)?)
                .map(|_| r.point(&layout))
                .collect::<Result<_, _>>()?;
            fences.push(Fence {
                kind,
                height,
                points,
            });
        }
        // A corner: its kind, then its points (the first where its roads meet, at least
        // one on its arc).
        let count = r.count(1 + 4 + 2 * 12)?;
        let mut corners: Vec<Corner> = Vec::with_capacity(count);
        for _ in 0..corners.capacity() {
            let byte = r.u8()?;
            let kind = kind(byte, RoadKind::from_byte(byte))?;
            let count = r.count(12)?;
            if count < 2 {
                return Err(format!("a corner of {count} points"));
            }
            let points = (0..count)
                .map(|_| {
                    let p = r.point(&layout)?;
                    Ok(Vec3::new(p.x, r.f32()?, p.y))
                })
                .collect::<Result<_, String>>()?;
            corners.push(Corner::new(kind, points));
        }
        // A plant: kind, x, z, height.
        let count = r.count(1 + 3 * 4)?;
        let mut plants = Vec::with_capacity(count);
        for _ in 0..plants.capacity() {
            let byte = r.u8()?;
            let kind =
                PlantKind::from_byte(byte).ok_or_else(|| format!("no plant is of kind {byte}"))?;
            let at = r.point(&layout)?;
            let size = r.f32()?;
            if !(0.0..=30.0).contains(&size) {
                return Err(format!("a plant {size} m tall"));
            }
            plants.push(Plant { at, kind, size });
        }
        // A lake chunk (always at full detail): its index, its vertices' levels (cm above
        // the base; all low bytes, then all high bytes; `u16::MAX`: none), their distances
        // from the shore (half metres).
        let side = (chunk_cells + 1) * (chunk_cells + 1);
        let mut lakes: Vec<Option<Box<water::LakeChunk>>> = vec![None; chunks_x * chunks_z];
        for _ in 0..r.count(4 + 3 * side)? {
            let c = r.u32()? as usize;
            let full = (layout.has_index(c)).then(|| &chunks[layout.table[c] as usize]);
            if full.is_none_or(|chunk| chunk.step != 1) {
                return Err(format!("a lake in chunk {c}"));
            }
            let (low, high) = (r.take(side)?, r.take(side)?);
            let levels = (low.iter().zip(high))
                .map(|(&l, &h)| match u16::from_le_bytes([l, h]) {
                    u16::MAX => f32::NAN,
                    cm => f32::from(cm) / 100.0,
                })
                .collect();
            let shore = r.take(side)?.iter().map(|&s| f32::from(s) / 2.0).collect();
            lakes[c] = Some(Box::new(water::LakeChunk { levels, shore }));
        }
        let mut terrain = Self {
            cells_x,
            cells_z,
            cell,
            chunk_cells,
            road_grid: std::sync::Arc::new(RoadGrid::new(&roads, &corners, &layout)),
            layout,
            first,
            chunks,
            base,
            frame,
            roads,
            corners,
            plants,
            junction_lines,
            signals,
            zebras,
            lakes,
            buildings,
            fences,
            obstacles: Obstacles::default(),
            fingerprint: fingerprint(file),
        };
        terrain.share_edges();
        terrain.find_splits();
        terrain.settle_corners();
        Ok(terrain)
    }

    /// A flat, empty square 1 km across at height 0, paved all over, for driving tests.
    pub fn flat() -> Self {
        let (cells, chunk_cells) = (256, 32);
        let per_side = cells / chunk_cells;
        let count = per_side * per_side;
        let lo = Vec2::splat(cells as f32 * -2.0);
        let layout = Layout::new(lo, 4.0, chunk_cells, per_side, per_side, &vec![true; count]);
        Self {
            cells_x: cells,
            cells_z: cells,
            cell: 4.0,
            chunk_cells,
            road_grid: std::sync::Arc::new(RoadGrid::new(&[], &[], &layout)),
            layout,
            first: IVec2::ZERO,
            chunks: (0..count)
                .map(|index| Chunk {
                    index,
                    step: chunk_cells,
                    classes: vec![PAVED],
                    heights: vec![0.0; (chunk_cells + 1) * (chunk_cells + 1)],
                    splits: Vec::new(),
                })
                .collect(),
            base: 0.0,
            frame: None,
            roads: Vec::new(),
            corners: Vec::new(),
            plants: Vec::new(),
            junction_lines: Vec::new(),
            signals: Vec::new(),
            zebras: Vec::new(),
            lakes: vec![None; count],
            buildings: Vec::new(),
            fences: Vec::new(),
            obstacles: Obstacles::default(),
            fingerprint: 0,
        }
    }

    /// This map with only the chunks `keep` says are on it (by chunk of the rectangle,
    /// (0, 0) at its lower corner): for tests of maps of any shape. Everything else
    /// (roads, houses, plants) stays as it is, as if the bake had left it in.
    #[cfg(test)]
    pub fn masked(&self, keep: impl Fn(IVec2) -> bool) -> Self {
        let (w, h) = (self.layout.chunks_x, self.layout.chunks_z);
        let inside: Vec<bool> = (0..w * h)
            .map(|i| {
                let c = IVec2::new((i % w) as i32, (i / w) as i32);
                self.layout.has_index(i) && keep(c)
            })
            .collect();
        let layout = Layout::new(self.layout.lo, self.cell, self.chunk_cells, w, h, &inside);
        let mut terrain = self.clone();
        terrain.chunks.retain(|c| inside[c.index]);
        for (i, lake) in terrain.lakes.iter_mut().enumerate() {
            if !inside[i] {
                *lake = None;
            }
        }
        terrain.road_grid =
            std::sync::Arc::new(RoadGrid::new(&terrain.roads, &terrain.corners, &layout));
        terrain.layout = layout;
        terrain
    }

    /// A baked file of a tiny map (for tests of sending maps): 256 m square, flat at height 0
    /// and paved, with a straight asphalt road 6 m wide along z through the middle;
    /// `variant` changes its height (and so its fingerprint).
    #[cfg(test)]
    pub fn tiny_file(variant: u8) -> Vec<u8> {
        let mut out = Vec::new();
        let (cells, chunk_cells) = (64u32, 32u32);
        out.extend_from_slice(b"CSTR");
        out.extend_from_slice(&32u32.to_le_bytes());
        out.extend_from_slice(&4f32.to_le_bytes());
        out.extend_from_slice(&chunk_cells.to_le_bytes());
        out.extend_from_slice(&f32::from(variant).to_le_bytes());
        out.extend_from_slice(&50.0f64.to_le_bytes());
        out.extend_from_slice(&10.8f64.to_le_bytes());
        out.push(32);
        // The grid's origin a half map from the centre, the rectangle its first two by
        // two chunks, all on the map.
        let half = -(cells as i32) / 2;
        for v in [half, half, 0, 0] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for n in [cells / chunk_cells; 2] {
            out.extend_from_slice(&n.to_le_bytes());
        }
        out.push(0b1111);
        for _ in 0..(cells / chunk_cells).pow(2) {
            // One step across the chunk: 2 × 2 heights (low bytes, high bytes), one class.
            out.push(chunk_cells as u8);
            out.extend_from_slice(&[0; 8]);
            out.push(PAVED);
        }
        out.extend_from_slice(&1u32.to_le_bytes());
        // Asphalt, no flags, a primary road both ways, lanes untagged, no cycle lanes.
        out.extend_from_slice(&[0, 0, 2, 0, 0, 0]);
        for f in [6.0f32, 0.025, 0.0, 6.0, 0.0, 6.0, 0.0] {
            out.extend_from_slice(&f.to_le_bytes());
        }
        // No lanes tagged either way, neither end runs into a road.
        out.extend_from_slice(&[0, 0]);
        for _ in 0..2 {
            out.extend_from_slice(&u32::MAX.to_le_bytes());
            out.push(0);
        }
        out.extend_from_slice(&3u32.to_le_bytes());
        for v in [0i32, 10_000, 100] {
            out.extend_from_slice(&(v as u32).to_le_bytes());
        }
        for _ in 0..2 {
            for v in [0i16, -10_000, 0] {
                out.extend_from_slice(&(v as u16).to_le_bytes());
            }
        }
        // No features, junction lines, zebras, buildings, fences, corners, plants or lakes.
        out.extend_from_slice(&[0; 32]);
        miniz_oxide::deflate::compress_to_vec_zlib(&out, 6)
    }

    /// What the web build shows until the server's map is loaded: `flat` under grass, no
    /// roads, no fingerprint (a server's is never 0, so it always sends its map).
    pub fn empty() -> Self {
        let mut terrain = Self::flat();
        for chunk in &mut terrain.chunks {
            chunk.classes = vec![MEADOW];
        }
        terrain
    }

    /// `flat`, with a straight asphalt road 6 m wide along z through the middle, as uneven
    /// as `roughness` says (see `Road::roughness`).
    #[cfg(test)]
    pub fn flat_road(roughness: f32) -> Self {
        let mut terrain = Self::flat();
        let points: Vec<Vec2> = (0..=900)
            .map(|i| Vec2::new(0.0, 450.0 - i as f32))
            .collect();
        let along = (0..=900).map(|i| i as f32).collect();
        terrain.roads.push(Road {
            kind: RoadKind::Asphalt,
            class: RoadClass::Secondary,
            lanes: 0,
            oneway: 0,
            width: 6.0,
            bridge: false,
            path: false,
            raised: false,
            kerbed: false,
            shoulder: false,
            in_shoulder: false,
            roundabout: false,
            cycle: Default::default(),
            ends: [(6.0, 0.0); 2],
            forward: Lanes::default(),
            backward: Lanes::default(),
            runs_into: [None; 2],
            joins: [None; 2],
            meets: Vec::new(),
            crown: 0.025,
            heights: vec![0.1; points.len()],
            points,
            along,
            roughness,
            waves: Waves::new(roughness, 1),
            features: Vec::new(),
        });
        terrain.road_grid =
            std::sync::Arc::new(RoadGrid::new(&terrain.roads, &[], &terrain.layout));
        terrain
    }

    /// With one more road on the ground through `points` (asphalt, 10 cm high, crowned,
    /// smooth), of `class`, `lanes` and `oneway`: for tests of what follows a road's class.
    #[cfg(test)]
    pub fn with_road(
        mut self,
        points: Vec<Vec2>,
        width: f32,
        class: RoadClass,
        (lanes, oneway): (u8, i8),
    ) -> Self {
        let mut along = vec![0.0];
        for pair in points.windows(2) {
            along.push(along[along.len() - 1] + pair[0].distance(pair[1]));
        }
        self.roads.push(Road {
            kind: RoadKind::Asphalt,
            class,
            lanes,
            oneway,
            width,
            bridge: false,
            path: false,
            raised: false,
            kerbed: false,
            shoulder: false,
            in_shoulder: false,
            roundabout: false,
            cycle: Default::default(),
            ends: [(width, 0.0); 2],
            forward: Lanes::default(),
            backward: Lanes::default(),
            runs_into: [None; 2],
            joins: [None; 2],
            meets: Vec::new(),
            crown: 0.025,
            heights: vec![0.1; points.len()],
            points,
            along,
            roughness: 0.0,
            waves: Waves::new(0.0, 1),
            features: Vec::new(),
        });
        join_ends(&mut self.roads);
        find_meetings(&mut self.roads);
        self.road_grid = std::sync::Arc::new(RoadGrid::new(&self.roads, &[], &self.layout));
        self
    }

    /// `flat_road` (smooth) with a sidewalk 3 m wide along its right edge (x 3 to 6),
    /// 10 cm over the road's edge, its kerb bevelled as baked ones are: `roads[1]`.
    #[cfg(test)]
    pub fn flat_road_with_sidewalk() -> Self {
        let mut terrain = Self::flat_road(0.0);
        let road = terrain.roads[0].clone();
        let edge = road.heights[0] - road.crown * road.width / 2.0;
        terrain.roads.push(Road {
            kind: RoadKind::Slabs,
            class: RoadClass::Other,
            width: 3.0,
            path: true,
            raised: true,
            kerbed: true,
            shoulder: false,
            in_shoulder: false,
            roundabout: false,
            cycle: Default::default(),
            ends: [(3.0, 0.0); 2],
            forward: Lanes::default(),
            backward: Lanes::default(),
            runs_into: [None; 2],
            crown: 0.0,
            heights: vec![edge + 0.1; road.points.len()],
            points: road.points.iter().map(|p| *p + Vec2::X * 4.5).collect(),
            roughness: 0.0,
            waves: Waves::new(0.0, 2),
            ..road
        });
        terrain.road_grid =
            std::sync::Arc::new(RoadGrid::new(&terrain.roads, &[], &terrain.layout));
        terrain
    }

    /// `flat` covered in meadow (grass grips under half as well as asphalt), with a road 6
    /// m wide along z through the middle level with it: a car straddling an edge has split
    /// grip.
    #[cfg(test)]
    pub fn flat_meadow() -> Self {
        let mut terrain = Self::flat_road(0.0);
        for chunk in &mut terrain.chunks {
            chunk.classes = vec![MEADOW];
        }
        for road in &mut terrain.roads {
            road.heights.fill(0.0);
            road.crown = 0.0;
        }
        terrain
    }

    /// `flat`, tilted: rising by `rise` (m per m) along +x, paved.
    #[cfg(test)]
    pub fn tilted(rise: f32) -> Self {
        let mut terrain = Self::flat();
        terrain.set_heights(|x, _| rise * x);
        terrain
    }

    /// Every vertex's height set to `height(x, z)`, the cells' splits found anew.
    #[cfg(test)]
    pub(crate) fn set_heights(&mut self, height: impl Fn(f32, f32) -> f32) {
        let (n, lo, cell) = (self.chunk_cells, self.layout.lo, self.cell);
        let corners: Vec<(usize, usize)> =
            self.chunks.iter().map(|c| self.chunk_corner(c)).collect();
        for (chunk, (x0, z0)) in self.chunks.iter_mut().zip(corners) {
            for (v, h) in chunk.heights.iter_mut().enumerate() {
                let (ix, iz) = ((x0 + v % (n + 1)) as f32, (z0 + v / (n + 1)) as f32);
                *h = height(ix * cell + lo.x, iz * cell + lo.y);
            }
        }
        self.find_splits();
    }

    /// `flat` under grass, with a waterway `width` wide along x at z = −50 whose surface is
    /// `depth` over the ground across its whole bed (no banks), for wading.
    #[cfg(test)]
    pub fn flat_stream(width: f32, depth: f32) -> Self {
        let mut terrain = Self::empty();
        let points: Vec<Vec2> = (0..=400)
            .map(|i| Vec2::new(i as f32 - 200.0, -50.0))
            .collect();
        terrain.roads.push(Road {
            kind: RoadKind::Water,
            class: RoadClass::Other,
            lanes: 0,
            oneway: 0,
            width,
            bridge: false,
            path: false,
            raised: false,
            kerbed: false,
            shoulder: false,
            in_shoulder: false,
            roundabout: false,
            cycle: Default::default(),
            ends: [(width, 0.0); 2],
            forward: Lanes::default(),
            backward: Lanes::default(),
            runs_into: [None; 2],
            joins: [None; 2],
            meets: Vec::new(),
            crown: 0.0,
            heights: vec![depth; points.len()],
            points,
            along: (0..=400).map(|i| i as f32).collect(),
            roughness: 0.0,
            waves: Waves::new(0.0, 1),
            features: Vec::new(),
        });
        terrain.road_grid =
            std::sync::Arc::new(RoadGrid::new(&terrain.roads, &[], &terrain.layout));
        terrain
    }

    /// The size in metres as the bake takes it ("9600x8448"): with the frame's centre, what
    /// it was baked with.
    pub fn bake_size(&self) -> String {
        let size = |cells: usize| (cells as f32 * self.cell).round() as u32;
        format!("{}x{}", size(self.cells_x), size(self.cells_z))
    }

    /// Where the map is and where its data comes from, by the region its frame is in: the
    /// bake takes Saxony's lidar (UTM zone 33) or Bavaria's (zone 32).
    pub fn about(&self) -> &'static str {
        match self.frame {
            Some(frame) if frame.zone == 33 => ABOUT_SAXONY,
            _ => ABOUT_GERACH,
        }
    }

    /// The rectangle round the map's chunks: its lower and upper corners (m from the
    /// frame's centre). Not all of it need be on the map (`has`).
    pub fn bounds(&self) -> (Vec2, Vec2) {
        (self.layout.lo, self.layout.hi())
    }

    /// Whether (x, z) is on the map: in one of its chunks.
    pub fn has(&self, x: f32, z: f32) -> bool {
        self.layout.has(self.layout.chunk_of(Vec2::new(x, z)))
    }

    /// Whether chunk `index` (of the rectangle, `chunk_count`) is on the map. Chunks that
    /// aren't have no ground, meshes or trees.
    pub fn has_chunk(&self, index: usize) -> bool {
        self.layout.has_index(index)
    }

    /// The corner of chunk (0, 0) of the map's chunk grid (m from the frame's centre):
    /// fixed by the centre, whichever chunks are on the map (Gerach: (−4800, −4224)).
    pub fn grid_origin(&self) -> Vec2 {
        self.layout.lo - self.first.as_vec2() * self.layout.side
    }

    /// The rectangle's first chunk on the chunk grid (see `grid_origin`), and its last.
    pub fn grid_chunks(&self) -> (IVec2, IVec2) {
        let size = IVec2::new(self.layout.chunks_x as i32, self.layout.chunks_z as i32);
        (self.first, self.first + size - IVec2::ONE)
    }

    /// How far `p` is from the map's edge: from the nearest chunk that's out (m; 0 off the
    /// map), exactly (holes too), up to `grid::LOOK` chunks (farther is that).
    pub fn edge_distance(&self, p: Vec2) -> f32 {
        self.layout.distance_out(p)
    }

    /// A chunk's side (m).
    pub fn chunk_side(&self) -> f32 {
        self.chunk_cells as f32 * self.cell
    }

    /// Chunks of the rectangle along x (`chunk_count` is this times those along z).
    pub(crate) fn chunks_x(&self) -> usize {
        self.layout.chunks_x
    }

    fn chunks_z(&self) -> usize {
        self.layout.chunks_z
    }

    /// Chunk `index`'s, or for a chunk that's out the nearest one's on the map.
    fn chunk(&self, index: usize) -> &Chunk {
        &self.chunks[self.layout.table[index] as usize]
    }

    /// A chunk's corner in full-detail cells of the rectangle.
    fn chunk_corner(&self, chunk: &Chunk) -> (usize, usize) {
        let w = self.chunks_x();
        (
            chunk.index % w * self.chunk_cells,
            chunk.index / w * self.chunk_cells,
        )
    }

    /// The height of the rectangle's full-detail vertex (`ix`, `iz`) if a chunk on the map
    /// has it.
    fn covered(&self, ix: usize, iz: usize) -> Option<f32> {
        let (n, w) = (self.chunk_cells, self.chunks_x());
        let (cx, cz) = ((ix / n).min(w - 1), (iz / n).min(self.chunks_z() - 1));
        let at = |cx: usize, cz: usize| {
            let i = cz * w + cx;
            self.layout.has_index(i).then(|| {
                let chunk = &self.chunks[self.layout.table[i] as usize];
                chunk.heights[(iz - cz * n) * (n + 1) + ix - cx * n]
            })
        };
        let (left, below) = (ix == cx * n && cx > 0, iz == cz * n && cz > 0);
        at(cx, cz)
            .or_else(|| left.then(|| at(cx - 1, cz)).flatten())
            .or_else(|| below.then(|| at(cx, cz - 1)).flatten())
            .or_else(|| (left && below).then(|| at(cx - 1, cz - 1)).flatten())
    }

    /// The rectangle's full-detail vertex (`ix`, `iz`); one no chunk on the map has is
    /// the nearest chunk's nearest.
    fn vertex(&self, ix: usize, iz: usize) -> Vec3 {
        let height = self.covered(ix, iz).unwrap_or_else(|| {
            let (n, w) = (self.chunk_cells, self.chunks_x());
            let index = (iz / n).min(self.chunks_z() - 1) * w + (ix / n).min(w - 1);
            let chunk = self.chunk(index);
            let (x0, z0) = self.chunk_corner(chunk);
            let (lx, lz) = (ix.clamp(x0, x0 + n) - x0, iz.clamp(z0, z0 + n) - z0);
            chunk.heights[lz * (n + 1) + lx]
        });
        Vec3::new(
            ix as f32 * self.cell + self.layout.lo.x,
            height,
            iz as f32 * self.cell + self.layout.lo.y,
        )
    }

    /// The chunk the ground at (x, z) is drawn from, and (x, z) in full-detail cells of
    /// the rectangle, clamped to it: past the map's edge (outside the rectangle, in a
    /// chunk that's out) the nearest chunk on the map, (x, z) clamped to its last cell, so
    /// the ground there is the edge triangles' planes.
    fn locate(&self, x: f32, z: f32) -> (&Chunk, f32, f32) {
        let lo = self.layout.lo;
        // (`max` first: NaN, from a car that blew up, reads as the rectangle's corner.)
        let gx = ((x - lo.x) / self.cell)
            .max(0.0)
            .min(self.cells_x as f32 - 1e-3);
        let gz = ((z - lo.y) / self.cell)
            .max(0.0)
            .min(self.cells_z as f32 - 1e-3);
        let n = self.chunk_cells;
        let index = gz as usize / n * self.chunks_x() + gx as usize / n;
        let chunk = self.chunk(index);
        if chunk.index == index {
            return (chunk, gx, gz);
        }
        let (x0, z0) = self.chunk_corner(chunk);
        let (x0, z0, end) = (x0 as f32, z0 as f32, n as f32 - 1e-3);
        (chunk, gx.clamp(x0, x0 + end), gz.clamp(z0, z0 + end))
    }

    /// The triangle of the rendered mesh that contains (x, z), wound counter-clockwise from above.
    fn triangle(&self, x: f32, z: f32) -> [Vec3; 3] {
        let (chunk, gx, gz) = self.locate(x, z);
        let (ix, iz) = (gx as usize, gz as usize);
        let (n, lo) = (self.chunk_cells, self.layout.lo);
        let (x0, z0) = self.chunk_corner(chunk);
        let vertex = |ix: usize, iz: usize| {
            Vec3::new(
                ix as f32 * self.cell + lo.x,
                chunk.heights[(iz - z0) * (n + 1) + ix - x0],
                iz as f32 * self.cell + lo.y,
            )
        };
        let (a, b) = (vertex(ix, iz), vertex(ix + 1, iz));
        let (c, d) = (vertex(ix, iz + 1), vertex(ix + 1, iz + 1));
        let bc = chunk.splits_bc(ix - x0, iz - z0, n);
        let [first, second] = cell_triangles([a, b, c, d], bc);
        let (u, v) = (gx.fract(), gz.fract());
        if (bc && u + v < 1.0) || (!bc && u > v) {
            first
        } else {
            second
        }
    }

    /// Whether full-detail cell (`ix`, `iz`) of the rectangle is split along its b–c
    /// diagonal (from (`ix` + 1, `iz`) to (`ix`, `iz` + 1)) rather than a–d (see
    /// `split_bc`). Always a–d in coarse chunks (so a coarse chunk's cell, named by its
    /// lowest full-detail cell, is a–d too) and in chunks that are out.
    pub(crate) fn splits_bc(&self, ix: usize, iz: usize) -> bool {
        let n = self.chunk_cells;
        let (cx, cz) = (ix / n, iz / n);
        if cx >= self.chunks_x() || cz >= self.chunks_z() {
            return false;
        }
        let index = cz * self.chunks_x() + cx;
        self.has_chunk(index) && self.chunk(index).splits_bc(ix - cx * n, iz - cz * n, n)
    }

    /// Makes every vertex on a side two chunks on the map share have one height in both:
    /// the last of them's (row-major), as when the map was one grid written chunk by chunk
    /// (a coarse chunk beside one at full detail takes its neighbour's heights).
    fn share_edges(&mut self) {
        let (n, w) = (self.chunk_cells, self.chunks_x());
        for k in 0..self.chunks.len() {
            let index = self.chunks[k].index;
            let c = IVec2::new((index % w) as i32, (index / w) as i32);
            // The neighbours before it (row-major) and what they share: x and z ranges in
            // this chunk's vertices.
            for d in [
                IVec2::NEG_X,
                IVec2::NEG_Y,
                IVec2::NEG_ONE,
                IVec2::new(1, -1),
            ] {
                let Some(other) = self.layout.index(c + d).filter(|&i| self.has_chunk(i)) else {
                    continue;
                };
                let span = |d: i32| match d {
                    -1 => 0..=0,
                    0 => 0..=n,
                    _ => n..=n,
                };
                let mut shared = Vec::new();
                for lz in span(d.y) {
                    for lx in span(d.x) {
                        let value = self.chunks[k].heights[lz * (n + 1) + lx];
                        let (ox, oz) = (lx as i32 - d.x * n as i32, lz as i32 - d.y * n as i32);
                        shared.push((oz as usize * (n + 1) + ox as usize, value));
                    }
                }
                let o = self.layout.table[other] as usize;
                for (v, value) in shared {
                    self.chunks[o].heights[v] = value;
                }
            }
        }
    }

    /// Each full-detail cell's split (`split_bc` of the 4 × 4 heights around it, clamped
    /// at the map's edge); cells of coarse chunks stay a–d: their full-detail vertices lie
    /// on the coarse triangles (`on_coarse_grid`), which a cell split the other way would
    /// cut across.
    fn find_splits(&mut self) {
        let (nx, nz, n) = (self.cells_x, self.cells_z, self.chunk_cells);
        let splits: Vec<Vec<u64>> = (self.chunks.iter())
            .map(|chunk| {
                if chunk.step != 1 {
                    return Vec::new();
                }
                let (x0, z0) = self.chunk_corner(chunk);
                // Its heights and one vertex round it (`h` is one behind: (i, j) is
                // (x0 + i − 1, z0 + j − 1)), clamped at the rectangle's edge; past the
                // map's edge, this chunk's own nearest vertex.
                let p = n + 3;
                let mut h = vec![0.0; p * p];
                for j in 0..p {
                    for i in 0..p {
                        let (ix, iz) = (
                            (x0 + i).saturating_sub(1).min(nx),
                            (z0 + j).saturating_sub(1).min(nz),
                        );
                        let (lx, lz) = (ix.wrapping_sub(x0), iz.wrapping_sub(z0));
                        h[j * p + i] = if lx <= n && lz <= n {
                            chunk.heights[lz * (n + 1) + lx]
                        } else {
                            self.covered(ix, iz).unwrap_or_else(|| {
                                let (lx, lz) =
                                    (ix.clamp(x0, x0 + n) - x0, iz.clamp(z0, z0 + n) - z0);
                                chunk.heights[lz * (n + 1) + lx]
                            })
                        };
                    }
                }
                let mut bits = vec![0u64; (n * n).div_ceil(64)];
                for lz in 0..n {
                    for lx in 0..n {
                        let around = std::array::from_fn(|j| {
                            std::array::from_fn(|i| h[(lz + j) * p + lx + i])
                        });
                        if split_bc(around) {
                            let k = lz * n + lx;
                            bits[k / 64] |= 1 << (k % 64);
                        }
                    }
                }
                bits
            })
            .collect();
        for (chunk, splits) in self.chunks.iter_mut().zip(splits) {
            chunk.splits = splits;
        }
    }

    /// The terrain's height and upward normal at (x, z), without the roads on it.
    pub fn land(&self, x: f32, z: f32) -> (f32, Vec3) {
        let [a, b, c] = self.triangle(x, z);
        let normal = (b - a).cross(c - a).normalize();
        // Plane through `a`: normal · (p - a) = 0, solved for y.
        let y = a.y - (normal.x * (x - a.x) + normal.z * (z - a.z)) / normal.y;
        (y, normal)
    }

    /// Land use class at (x, z) (classes as in `tools/bake`; past the map's edge the
    /// nearest chunk's).
    pub fn land_class(&self, x: f32, z: f32) -> u8 {
        let (chunk, gx, gz) = self.locate(x, z);
        let (x0, z0) = self.chunk_corner(chunk);
        let m = self.chunk_cells / chunk.step;
        let local = |g: f32, o: usize| (g as usize - o) / chunk.step;
        chunk.classes[local(gz, z0) * m + local(gx, x0)]
    }

    /// The full-detail grid's cell (m).
    pub fn cell_size(&self) -> f32 {
        self.cell
    }

    /// A chunk's side in full-detail cells.
    pub fn chunk_cells(&self) -> usize {
        self.chunk_cells
    }

    /// How coarsely a chunk is drawn and its land use kept: a cell of it is this many
    /// full-detail cells along each side (1 is full detail; for a chunk that's out, the
    /// nearest one's on the map).
    pub fn chunk_step(&self, index: usize) -> usize {
        self.chunk(index).step
    }

    /// The land's height at (x, z) as its chunk's ground mesh draws it (at the chunk's
    /// resolution, `ground_mesh`), without the roads on it.
    pub fn drawn_land(&self, x: f32, z: f32) -> f32 {
        let (chunk, gx, gz) = self.locate(x, z);
        let s = chunk.step;
        let n = self.chunk_cells;
        let (x0, z0) = self.chunk_corner(chunk);
        let (ix, iz) = (gx as usize / s * s, gz as usize / s * s);
        let (fx, fz) = ((gx - ix as f32) / s as f32, (gz - iz as f32) / s as f32);
        let h = |ix: usize, iz: usize| chunk.heights[(iz - z0) * (n + 1) + ix - x0];
        let (a, b) = (h(ix, iz), h(ix + s, iz));
        let (c, d) = (h(ix, iz + s), h(ix + s, iz + s));
        on_cell_triangles([a, b, c, d], chunk.splits_bc(ix - x0, iz - z0, n), fx, fz)
    }

    /// How far `p` is from the edge of the nearest road, track, path or sidewalk on the
    /// ground, or the reach of a waterway's bed (m; negative on it), at most `max` (at most
    /// `JOIN_REACH`, 2 m: farther ones aren't looked at). Bridges don't count.
    pub fn road_clearance(&self, p: Vec2, max: f32) -> f32 {
        let max = max.min(JOIN_REACH);
        self.road_grid
            .near(p)
            .iter()
            .filter_map(|&(r, i)| {
                let road = self.roads.get(r as usize)?;
                if road.bridge {
                    return None;
                }
                let i = i as usize;
                let (a, b) = (road.points[i], road.points[i + 1]);
                let length = a.distance(b).max(1e-6);
                let t = ((p - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
                let off = a.lerp(b, t).distance(p);
                Some(if road.kind == RoadKind::Water {
                    off - water::reach(road.width)
                } else {
                    off - road.width_at(road.along[i] + t * length) / 2.0
                })
            })
            .fold(max, f32::min)
    }

    /// As `road_clearance` (at most `max`, at most `EDGE_REACH`, 6 m), and which way is
    /// away from that nearest edge (normalised; zero where there's none or on its line).
    pub fn road_edge(&self, p: Vec2, max: f32) -> (f32, Vec2) {
        let mut nearest = (max.min(EDGE_REACH), Vec2::ZERO);
        for &(r, i) in self.road_grid.around(p) {
            let Some(road) = self.roads.get(r as usize).filter(|r| !r.bridge) else {
                continue;
            };
            let i = i as usize;
            let (a, b) = (road.points[i], road.points[i + 1]);
            let length = a.distance(b).max(1e-6);
            let t = ((p - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
            let on = a.lerp(b, t);
            let off = on.distance(p);
            let clear = if road.kind == RoadKind::Water {
                off - water::reach(road.width)
            } else {
                off - road.width_at(road.along[i] + t * length) / 2.0
            };
            if clear < nearest.0 {
                nearest = (clear, (p - on).normalize_or_zero());
            }
        }
        nearest
    }

    /// Height and upward normal of the ground at (x, z) beneath any bridge: the roads
    /// where there are any, else the terrain.
    pub fn sample(&self, x: f32, z: f32) -> (f32, Vec3) {
        let ground = self.ground(x, z, f32::NEG_INFINITY);
        (ground.height, ground.normal)
    }

    /// What the ground at (x, z) beneath any bridge is.
    pub fn surface(&self, x: f32, z: f32) -> Surface {
        self.ground(x, z, f32::NEG_INFINITY).surface
    }

    /// Height and normal of the ground under `p` (see `ground`).
    pub fn ground_under(&self, p: Vec3) -> (f32, Vec3) {
        let ground = self.ground(p.x, p.z, p.y);
        (ground.height, ground.normal)
    }

    /// The ground at (x, z) for something at height `y`: the highest surface at most
    /// `LEVEL_REACH` above it (or the lowest, if none is), so a bridge's deck carries what's
    /// on it and lets what's under it pass. The surfaces are the bridges' decks, and the
    /// roads covering the point (blended where they overlap, see `ROAD_FADE`), else the
    /// terrain (and its land use, or a waterway on it).
    pub fn ground(&self, x: f32, z: f32, y: f32) -> Ground {
        self.ground_and_roads(x, z, y).0
    }

    /// `ground`, and the height of the roads on the ground there (blended), if any cover
    /// it.
    /// Whether `p` is on a road on the ground (not a bridge or waterway), at least
    /// `margin` in from its edge.
    fn under_road(&self, p: Vec2, margin: f32) -> bool {
        self.road_grid.near(p).iter().any(|&(r, i)| {
            let (r, i) = (r as usize, i as usize);
            let Some(road) = self.roads.get(r) else {
                return false;
            };
            if road.bridge || road.kind == RoadKind::Water {
                return false;
            }
            let (a, b) = (road.points[i], road.points[i + 1]);
            let length = a.distance(b).max(1e-6);
            let t = ((p - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
            let off = a.lerp(b, t).distance(p);
            off + margin <= road.width_at(road.along[i] + t * length) / 2.0
        })
    }

    fn ground_and_roads(&self, x: f32, z: f32, y: f32) -> (Ground, Option<f32>) {
        let p = Vec2::new(x, z);
        // Per road covering it or within `JOIN_REACH` of it, the segment it reaches
        // furthest over the point with: (road, how far inside its edge, segment, how far
        // along it).
        let mut reach: [(usize, f32, usize, f32); 12] = [(usize::MAX, 0.0, 0, 0.0); 12];
        let mut count = 0;
        let mut water = false;
        // The highest raised strip (sidewalk) covering it: height, slope, kind.
        let mut raised: Option<(f32, Vec2, RoadKind)> = None;
        let mut corner = None;
        for &(r, i) in self.road_grid.near(p) {
            let (r, i) = (r as usize, i as usize);
            let Some(road) = self.roads.get(r) else {
                let c = &self.corners[r - self.roads.len()];
                if corner.is_none() {
                    corner = c.at(p).map(|(height, normal)| Ground {
                        height,
                        normal,
                        surface: c.kind.surface(),
                    });
                }
                continue;
            };
            let (a, b) = (road.points[i], road.points[i + 1]);
            let length = a.distance(b).max(1e-6);
            let along = (b - a) / length;
            let t = ((p - a).dot(along) / length).clamp(0.0, 1.0);
            let off = a.lerp(b, t).distance(p);
            let s = road.along[i] + t * length;
            let margin = road.width_at(s) / 2.0 - off;
            if margin <= -JOIN_REACH || (margin < 0.0 && road.meets.is_empty()) {
                continue;
            }
            if road.kind == RoadKind::Water {
                water |= margin >= 0.0;
                continue;
            }
            if road.raised {
                // A sidewalk's own ground where it covers the point (the highest of any),
                // its kerb bevelled.
                if margin >= 0.0 {
                    let rise = (road.heights[i + 1] - road.heights[i]) / length;
                    let mut height = road.heights[i] + rise * t * length;
                    let right = (p - a).dot(along.perp());
                    let mut slope = along * rise;
                    if road.kerbed && right < 0.0 {
                        let into = road.width_at(s) / 2.0 + right;
                        if into < KERB_BEVEL {
                            height -= KERB_BEVEL - into;
                            slope += along.perp();
                        }
                    }
                    if raised.is_none_or(|(h, _, _)| height > h) {
                        raised = Some((height, slope, road.kind));
                    }
                }
                continue;
            }
            match reach[..count].iter_mut().find(|c| c.0 == r) {
                Some(entry) if entry.1 >= margin => {}
                Some(entry) => *entry = (r, margin, i, t),
                None if count < 12 => {
                    reach[count] = (r, margin, i, t);
                    count += 1;
                }
                None => {}
            }
        }
        // Each one's height there with its relief, and fade towards its ends: (road, how
        // far inside its edge, fade, height, slope as d height / d (x, z)).
        let mut near: [(usize, f32, f32, f32, Vec2); 12] =
            [(usize::MAX, 0.0, 0.0, 0.0, Vec2::ZERO); 12];
        for (entry, &(r, margin, i, t)) in near.iter_mut().zip(&reach[..count]) {
            let road = &self.roads[r];
            let (a, b) = (road.points[i], road.points[i + 1]);
            let length = a.distance(b).max(1e-6);
            let along = (b - a) / length;
            let off = a.lerp(b, t).distance(p);
            let s = road.along[i] + t * length;
            let to_end = s.min(road.along[road.along.len() - 1] - s);
            let fade = (to_end / ROAD_FADE).clamp(0.02, 1.0);
            let side = along.perp();
            let right = (p - a).dot(side);
            let rise = (road.heights[i + 1] - road.heights[i]) / length;
            let (bump, tilt) = road.relief(s, right, margin.max(0.0));
            let height = road.heights[i] + rise * t * length - road.crown * off + bump;
            let slope = along * (rise + tilt.x) + side * (tilt.y - road.crown * right.signum());
            *entry = (r, margin, fade, height, slope);
        }
        let near = &near[..count];
        // Each road's weight: how far inside its edge; near a road it meets, as if both
        // edges were `JOIN_REACH` further out, each scaled by how near the other's and
        // its own edge are (so at the point where the two edges part, they're even).
        let mut covering: [(usize, f32, f32, Vec2, bool); 12] =
            [(usize::MAX, 0.0, 0.0, Vec2::ZERO, false); 12];
        let mut count = 0;
        for &(r, margin, fade, height, slope) in near {
            let road = &self.roads[r];
            let nearness = |margin: f32| smoothstep((margin + JOIN_REACH) / JOIN_REACH);
            let joined = near
                .iter()
                .filter(|o| road.meets.binary_search(&(o.0 as u32)).is_ok())
                .map(|o| nearness(o.1))
                .fold(0.0, f32::max);
            let own = if margin >= 0.0 { margin.max(1e-3) } else { 0.0 };
            let weight = own.max(joined * nearness(margin) * (margin + JOIN_REACH)) * fade;
            if weight > 0.0 {
                covering[count] = (r, weight, height, slope, margin >= 0.0);
                count += 1;
            }
        }
        // On a road only where one covers the point.
        let on = |bridges: bool| {
            near.iter()
                .any(|c| c.1 >= 0.0 && self.roads[c.0].bridge == bridges)
        };
        let covering = &covering[..count];
        // The roads on the ground, and the bridges, each blended among themselves (or all
        // together: `None`).
        let blend = |bridges: Option<bool>| {
            let layer = || {
                covering
                    .iter()
                    .filter(move |c| bridges.is_none_or(|b| self.roads[c.0].bridge == b))
            };
            let total: f32 = layer().map(|c| c.1).sum();
            // The surface is the one drawn: the best road covering the point.
            let main = layer()
                .filter(|c| c.4)
                .reduce(|a, b| {
                    if outranks(&self.roads, b.0, a.0) {
                        b
                    } else {
                        a
                    }
                })
                .or_else(|| layer().max_by(|a, b| a.1.total_cmp(&b.1)))?;
            let slope = layer().map(|c| c.1 * c.3).sum::<Vec2>() / total;
            Some(Ground {
                height: layer().map(|c| c.1 * c.2).sum::<f32>() / total,
                normal: Vec3::new(-slope.x, 1.0, -slope.y).normalize(),
                surface: self.roads[main.0].kind.surface(),
            })
        };
        let blended = blend(Some(false)).filter(|_| on(false));
        let mut roads = blended;
        // A sidewalk wins where it's above the roads (its lowered kerbs stand 2 cm up).
        if let Some((height, slope, kind)) = raised
            && roads.is_none_or(|r| height >= r.height - 0.01)
        {
            roads = Some(Ground {
                height,
                normal: Vec3::new(-slope.x, 1.0, -slope.y).normalize(),
                surface: kind.surface(),
            });
        }
        let below = roads.or(corner).unwrap_or_else(|| {
            let (height, normal) = self.land(x, z);
            let surface = if water {
                Surface::Water
            } else {
                land_surface(self.land_class(x, z))
            };
            Ground {
                height,
                normal,
                surface,
            }
        });
        let ground = match blend(Some(true)).filter(|_| on(true)) {
            // Level with the roads on the ground (where they meet a bridge's end): one.
            Some(deck) if (deck.height - below.height).abs() < LEVEL_REACH / 2.0 => {
                blend(None).unwrap()
            }
            Some(deck) if deck.height <= y + LEVEL_REACH && deck.height > below.height => deck,
            _ => below,
        };
        (ground, blended.map(|r| r.height))
    }

    /// Divides the corners' spokes (`CORNER_LATTICE` apart) and sets their heights to
    /// follow the roads: a point on a road is on its surface as the ribbons are drawn
    /// (blended where roads overlap), one off the roads blends the surfaces at the near
    /// roads' edges, weighted by how near each edge is. So a corner meets every road
    /// at its edge's height and runs smoothly between them; the ground beyond its arc
    /// joins it there (`cut`).
    fn settle_corners(&mut self) {
        // Natively spread over the cores (a fifth of a second on one); the web has one.
        #[cfg(not(target_arch = "wasm32"))]
        let settled: Vec<(usize, Vec<Vec<f32>>)> = {
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
            let share = self.corners.len().div_ceil(threads).max(1);
            let this = &*self;
            std::thread::scope(|scope| {
                let parts: Vec<_> = this
                    .corners
                    .chunks(share)
                    .map(|part| {
                        scope.spawn(move || {
                            part.iter()
                                .map(|corner| this.corner_spokes(corner))
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                parts
                    .into_iter()
                    .flat_map(|part| part.join().expect("settling corners"))
                    .collect()
            })
        };
        #[cfg(target_arch = "wasm32")]
        let settled: Vec<(usize, Vec<Vec<f32>>)> = self
            .corners
            .iter()
            .map(|corner| self.corner_spokes(corner))
            .collect();
        for (corner, (n, spokes)) in self.corners.iter_mut().zip(settled) {
            corner.divisions = n;
            corner.spokes = spokes;
        }
    }

    fn corner_spokes(&self, corner: &Corner) -> (usize, Vec<Vec<f32>>) {
        let e = corner.points[0];
        let longest = corner.points[1..]
            .iter()
            .map(|p| p.xz().distance(e.xz()))
            .fold(0.0, f32::max);
        let n = ((longest / CORNER_LATTICE).ceil() as usize).clamp(1, 16);
        // The road segments near it: those it lies between, whose edges its arc meets.
        let (lo, hi) = corner
            .points
            .iter()
            .fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
                (lo.min(p.xz()), hi.max(p.xz()))
            });
        let mut near: Vec<(usize, usize)> = Vec::new();
        let (c0, c1) = (self.road_grid.cell(lo - 4.0), self.road_grid.cell(hi + 4.0));
        for cz in c0.1..=c1.1 {
            for cx in c0.0..=c1.0 {
                for &(r, i) in self.road_grid.at(cx, cz) {
                    let (r, i) = (r as usize, i as usize);
                    let keep = self
                        .roads
                        .get(r)
                        .is_some_and(|road| road.for_cars() && !road.bridge);
                    if keep {
                        near.push((r, i));
                    }
                }
            }
        }
        near.sort_unstable();
        near.dedup();
        let roads_at = |p: Vec2| self.ground_and_roads(p.x, p.y, f32::NEG_INFINITY).1;
        let height = |p: Vec3| -> f32 {
            let q = p.xz();
            if let Some(h) = roads_at(q) {
                return h;
            }
            // Per road near: how far its edge is, and a point just inside it there.
            let mut edges: Vec<(usize, f32, Vec2)> = Vec::new();
            for &(r, i) in &near {
                let road = &self.roads[r];
                let (a, b) = (road.points[i], road.points[i + 1]);
                let length = a.distance(b).max(1e-6);
                let t = ((q - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
                let centre = a.lerp(b, t);
                let off = centre.distance(q);
                let half = road.width_at(road.along[i] + t * length) / 2.0;
                let beyond = (off - half).max(0.0);
                let inside = centre + (q - centre).normalize_or_zero() * (half - 0.05).max(0.0);
                match edges.iter_mut().find(|e| e.0 == r) {
                    Some(e) if beyond < e.1 => *e = (r, beyond, inside),
                    Some(_) => {}
                    None => edges.push((r, beyond, inside)),
                }
            }
            // Their surfaces there, each weighted by how near: smooth between the roads,
            // and each one's own at its edge. (Those much farther than the nearest count
            // for next to nothing.)
            let nearest = edges.iter().map(|e| e.1).fold(f32::INFINITY, f32::min);
            let (mut sum, mut weights) = (0.0, 0.0);
            for (_, beyond, inside) in edges.into_iter().filter(|e| e.1 < nearest + 8.0) {
                if let Some(h) = roads_at(inside) {
                    let w = 1.0 / (beyond + 0.05).powi(2);
                    sum += w * h;
                    weights += w;
                }
            }
            if weights > 0.0 { sum / weights } else { p.y }
        };
        // The first point is every spoke's first.
        let middle = height(e);
        let spokes = corner.points[1..]
            .iter()
            .map(|&b| {
                let mut heights = vec![middle];
                heights.extend((1..=n).map(|k| height(e + (b - e) * (k as f32 / n as f32))));
                heights
            })
            .collect();
        (n, spokes)
    }

    /// Whether (x, z) is inside the rescue line (`EDGE_RESCUE` in from the map's edge):
    /// where cars may be, trees grow and shots stand.
    pub fn inside(&self, x: f32, z: f32) -> bool {
        self.within(Vec2::new(x, z), EDGE_RESCUE)
    }

    /// Whether `p` is more than `margin` in from the map's edge (`edge_distance`; a
    /// margin under `grid::LOOK` chunks).
    pub fn within(&self, p: Vec2, margin: f32) -> bool {
        self.edge_distance(p) > margin
    }

    /// Whether `p` is inside the edge barricades' line and `SET_DOWN_IN` more: where a car
    /// may be set down on the road.
    pub fn set_down_inside(&self, p: Vec2) -> bool {
        self.within(p, EDGE_BARRICADES + SET_DOWN_IN)
    }

    /// `count` spots on the paved road nearest the spawn point, `spacing` metres apart, as
    /// (position in xz, yaw facing along the road). The first is the closest point on the
    /// road to the spawn point, facing in the road direction closest to the spawn heading;
    /// the others line up behind it. On a one-way road they face its legal way.
    pub fn road_spawns(&self, spawn: &Spawn, count: usize, spacing: f32) -> Vec<(Vec2, f32)> {
        // None on a map without roads (the web's placeholder, `empty`).
        let Some((road, i, start)) = self.closest_set_down(spawn.at, |r| {
            r.for_cars() && r.kind.paved() && r.width >= 5.0
        }) else {
            return Vec::new();
        };
        // Face along the spawn heading; without one, so there's more road behind.
        let n = road.points.len();
        let forward = match spawn.direction() {
            _ if road.oneway != 0 => road.oneway > 0,
            None => i >= n / 2,
            Some(heading) => (road.points[i + 1] - road.points[i]).dot(heading) >= 0.0,
        };
        // Walk backwards from the start; the cars face the other way.
        let behind: Vec<Vec2> = if forward {
            road.points[..=i].iter().rev().copied().collect()
        } else {
            road.points[i + 1..].to_vec()
        };
        let mut points = vec![start];
        points.extend(behind);
        points.dedup();
        let mut spawns = Vec::new();
        let mut next = 0.0;
        let mut travelled = 0.0;
        for pair in points.windows(2) {
            let length = pair[0].distance(pair[1]);
            while spawns.len() < count && next <= travelled + length {
                let along = pair[0].lerp(pair[1], (next - travelled) / length);
                let facing = (pair[0] - pair[1]) / length;
                spawns.push((along, (-facing.x).atan2(-facing.y)));
                next += spacing;
            }
            travelled += length;
        }
        spawns
    }

    /// A spot on the drivable road closest to `p` (inside the edge barricades), as (position in xz,
    /// yaw facing along the road in the direction closest to `heading`, on a one-way road
    /// its legal way): in the right-hand lane where the traffic has a lane each way, on the
    /// motorway's carriageways on the hard shoulder (or the merge or exit lane in its place,
    /// `Layout::shoulder_place`), on other one-way roads in the legal way's through lane
    /// (`lanes::oneway_through`: the rightmost, the middle with one lane), else in the
    /// middle. Where R sets a car down.
    pub fn drive_spot(&self, p: Vec2, heading: Vec2) -> Option<(Vec2, f32)> {
        self.drive_spot_along(p, heading, 0.0)
    }

    /// Like `drive_spot`, but `shift` metres along that road from the point nearest to `p`
    /// (towards its last point if positive, its first if negative; the other way if it
    /// ends before, else to its end), so a car stuck on a road isn't put back where it was.
    pub fn drive_spot_along(&self, p: Vec2, heading: Vec2, shift: f32) -> Option<(Vec2, f32)> {
        let (road, i, point) = self.closest_set_down(p, Road::for_cars)?;
        let (i, point) = match walk_along(&road.points, i, point, shift) {
            // The road ends before: the other way instead.
            Err(_) => walk_along(&road.points, i, point, -shift).unwrap_or_else(|end| end),
            Ok(moved) => moved,
        };
        if !self.set_down_inside(point) {
            return if shift == 0.0 {
                None
            } else {
                self.drive_spot_along(p, heading, 0.0)
            };
        }
        let along = (road.points[i + 1] - road.points[i]).normalize_or(Vec2::NEG_Y);
        let facing = match road.oneway {
            0 if along.dot(heading) < 0.0 => -along,
            0 => along,
            way => f32::from(way) * along,
        };
        let at = road.along[i] + point.distance(road.points[i]);
        if road.shoulder
            && let Some(r) = self.roads.iter().position(|o| std::ptr::eq(o, road))
            && let Some(place) = crate::lanes::Layouts::one(self, r).shoulder_place(road, at)
        {
            // (Right of the centreline as seen along the points.)
            let right = Vec2::new(-along.y, along.x);
            return Some((point + place * right, (-facing.x).atan2(-facing.y)));
        }
        let right = Vec2::new(-facing.y, facing.x);
        let lane = (crate::lanes::oneway_through(road, road.width))
            .or_else(|| crate::traffic::network::lane_offset(road.width))
            .unwrap_or(0.0);
        Some((point + lane * right, (-facing.x).atan2(-facing.y)))
    }

    /// The point on a paved road nearest to `p`, the road's direction there (on a one-way
    /// road its legal way) and its width.
    pub fn paved_road_near(&self, p: Vec2) -> Option<(Vec2, Vec2, f32)> {
        let (road, i, point) = self.closest_set_down(p, |r| r.for_cars() && r.kind.paved())?;
        let along = (road.points[i + 1] - road.points[i]).normalize_or(Vec2::NEG_Y)
            * if road.oneway < 0 { -1.0 } else { 1.0 };
        Some((point, along, road.width))
    }

    /// The way along the roads (not streams) from `p`, about `length` metres: from the
    /// road near `p` (within `ROAD_FROM_NEAR` of the nearest) that runs most nearly along
    /// `heading` (a little nearer counting as much as a little straighter), the way of it nearer `heading`, and at its end on along the road meeting
    /// it there that goes on straightest (none turning more than 45°: it stops there). Its
    /// points (about a metre apart, `p`'s point on the road first) with the road's width
    /// at each.
    pub fn road_from(&self, p: Vec2, heading: Vec2, length: f32) -> Vec<(Vec2, f32)> {
        const ROAD_FROM_NEAR: f32 = 4.0;
        // (Per metre off `p`, against running along `heading`.)
        const ROAD_FROM_OFF: f32 = 0.15;
        const MEET: f32 = 1.5;
        let heading = heading.normalize_or(Vec2::NEG_Y);
        let on = |r: &Road, i: usize| {
            let (a, b) = (r.points[i], r.points[i + 1]);
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
            (a.lerp(b, t), t)
        };
        let segments = || {
            (self.roads.iter().enumerate())
                .filter(|(_, r)| r.for_cars() && r.points.len() >= 2)
                .flat_map(|(k, r)| (0..r.points.len() - 1).map(move |i| (k, i)))
        };
        let Some(nearest) = segments()
            .map(|(k, i)| on(&self.roads[k], i).0.distance(p))
            .min_by(f32::total_cmp)
        else {
            return Vec::new();
        };
        let Some((mut k, i)) = segments()
            .filter(|&(k, i)| on(&self.roads[k], i).0.distance(p) <= nearest + ROAD_FROM_NEAR)
            .max_by(|&(k, i), &(l, j)| {
                // Running along `heading`, and near (of one road, its segment at `p`).
                let score = |r: &Road, i: usize| {
                    let along = (r.points[i + 1] - r.points[i]).normalize_or_zero();
                    along.dot(heading).abs() - ROAD_FROM_OFF * on(r, i).0.distance(p)
                };
                score(&self.roads[k], i).total_cmp(&score(&self.roads[l], j))
            })
        else {
            return Vec::new();
        };
        let road = &self.roads[k];
        let (start, t) = on(road, i);
        let mut forward = (road.points[i + 1] - road.points[i]).dot(heading) >= 0.0;
        let width = road.width_at(road.along[i] + t * (road.along[i + 1] - road.along[i]));
        let mut way = vec![(start, width)];
        let mut walked = 0.0;
        // The points of road `k` from point `from` on, the way it's walked.
        let mut from = if forward { i + 1 } else { i };
        // (Hops from road to road, at most: a ring of roads shorter than `length` ends.)
        for _ in 0..64 {
            let road = &self.roads[k];
            let n = road.points.len();
            let indices: Vec<usize> = if forward {
                (from..n).collect()
            } else {
                (0..=from).rev().collect()
            };
            for j in indices {
                let point = road.points[j];
                let last = way.last().unwrap().0;
                walked += last.distance(point);
                if last.distance(point) > 1e-3 {
                    way.push((point, road.width_at(road.along[j])));
                }
                if walked >= length {
                    return way;
                }
            }
            // At its end: on along the road meeting it there that goes on straightest.
            let end = way.last().unwrap().0;
            let came = (end - way[way.len().saturating_sub(2)].0).normalize_or(heading);
            let next = (self.roads.iter().enumerate())
                .filter(|&(l, r)| l != k && r.for_cars() && r.points.len() >= 2)
                .flat_map(|(l, r)| {
                    let n = r.points.len();
                    [
                        (l, true, r.points[0], r.points[1]),
                        (l, false, r.points[n - 1], r.points[n - 2]),
                    ]
                })
                .filter(|&(_, _, at, _)| at.distance(end) < MEET)
                .map(|(l, fwd, at, then)| (l, fwd, (then - at).normalize_or_zero().dot(came)))
                .filter(|&(.., straight)| straight > std::f32::consts::FRAC_1_SQRT_2)
                .max_by(|a, b| a.2.total_cmp(&b.2));
            let Some((l, fwd, _)) = next else {
                return way;
            };
            k = l;
            forward = fwd;
            let n = self.roads[k].points.len();
            from = if forward { 1 } else { n - 2 };
        }
        way
    }

    /// The point closest to `p` on the roads that pass `keep`, inside the rescue line:
    /// (road, segment start index, point).
    pub fn closest_on_road(
        &self,
        p: Vec2,
        keep: impl Fn(&Road) -> bool,
    ) -> Option<(&Road, usize, Vec2)> {
        self.closest_where(p, keep, |point| self.inside(point.x, point.y))
    }

    /// The same, where a car may be set down (`set_down_inside`).
    fn closest_set_down(
        &self,
        p: Vec2,
        keep: impl Fn(&Road) -> bool,
    ) -> Option<(&Road, usize, Vec2)> {
        self.closest_where(p, keep, |point| self.set_down_inside(point))
    }

    fn closest_where(
        &self,
        p: Vec2,
        keep: impl Fn(&Road) -> bool,
        inside: impl Fn(Vec2) -> bool,
    ) -> Option<(&Road, usize, Vec2)> {
        self.roads
            .iter()
            .filter(|r| keep(r))
            .flat_map(|r| {
                r.points.windows(2).enumerate().map(move |(i, pair)| {
                    let (a, b) = (pair[0], pair[1]);
                    let t =
                        ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                    (r, i, a.lerp(b, t))
                })
            })
            .filter(|(_, _, point)| inside(*point))
            .min_by(|a, b| a.2.distance(p).total_cmp(&b.2.distance(p)))
    }

    /// Number of chunks of the rectangle round the map, numbered row-major in z; only
    /// those `has_chunk` says are on the map.
    pub fn chunk_count(&self) -> usize {
        self.layout.edge.len()
    }

    /// The chunk of the rectangle containing (x, z), clamped to it (whether on the map or
    /// not).
    pub fn chunk_at(&self, p: Vec2) -> usize {
        let size = self.chunk_cells as f32 * self.cell;
        let (chunks_x, chunks_z) = (self.chunks_x(), self.chunks_z());
        let index = |v: f32, count: usize| ((v / size).max(0.0) as usize).min(count - 1);
        let lo = self.layout.lo;
        index(p.y - lo.y, chunks_z) * chunks_x + index(p.x - lo.x, chunks_x)
    }

    /// Lower and upper corners of a chunk in the xz plane.
    pub fn chunk_bounds(&self, index: usize) -> (Vec2, Vec2) {
        let chunks_x = self.chunks_x();
        let size = self.chunk_cells as f32 * self.cell;
        let lo =
            Vec2::new((index % chunks_x) as f32, (index / chunks_x) as f32) * size + self.layout.lo;
        (lo, lo + size)
    }

    /// Flat-shaded ground of one chunk, at the chunk's resolution: every triangle gets its
    /// own vertices, coloured by land use and slope (with `crops` drawn, their fields as
    /// grass: `land_color`). None for a chunk that's out.
    pub fn ground_mesh(&self, index: usize, crops: bool, mesh: &mut FlatMesh) {
        if !self.has_chunk(index) {
            return;
        }
        let per_side = self.chunks_x();
        let chunk = self.chunk(index);
        let s = chunk.step;
        let m = self.chunk_cells / s;
        let (cx, cz) = (index % per_side, index / per_side);
        for jz in 0..m {
            for jx in 0..m {
                let (ix, iz) = (
                    cx * self.chunk_cells + jx * s,
                    cz * self.chunk_cells + jz * s,
                );
                let (a, b) = (self.vertex(ix, iz), self.vertex(ix + s, iz));
                let (c, d) = (self.vertex(ix, iz + s), self.vertex(ix + s, iz + s));
                for tri in cell_triangles([a, b, c, d], self.splits_bc(ix, iz)) {
                    let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize();
                    let class = chunk.classes[jz * m + jx];
                    let up = self.bank_up(tri, normal.y);
                    mesh.triangle(tri, land_color(class, up, ix * 31 + iz * 17, crops));
                }
            }
        }
    }
}

/// The road segments (road, segment start) whose ribbons reach into each cell of a grid
/// over the map, and the corners ((road count + corner, 0)), in compressed rows. Kept in
/// blocks of a chunk each, only for the chunks on the map: a cell elsewhere has none.
#[derive(Clone)]
struct RoadGrid {
    lo: Vec2,
    /// A cell's side (m): `ROAD_CELL`, or a little more so a chunk is a whole number of
    /// them.
    cell: f32,
    /// Cells along x and z of the whole rectangle, and along a block's side.
    cells_x: usize,
    cells_z: usize,
    per_block: usize,
    /// Blocks (chunks) along x, and per block its place among those kept (`u32::MAX`: none).
    blocks_x: usize,
    blocks: Vec<u32>,
    /// Where each kept cell's entries start in `entries` (block by block, one more than
    /// there are kept cells).
    starts: Vec<u32>,
    entries: Vec<(u32, u32)>,
}

impl RoadGrid {
    fn new(roads: &[Road], corners: &[Corner], layout: &Layout) -> Self {
        let per_block = ((layout.side / ROAD_CELL).floor() as usize).max(1);
        let cell = layout.side / per_block as f32;
        let mut kept = 0;
        let blocks = (layout.edge.iter())
            .map(|&e| {
                if e == OUT {
                    u32::MAX
                } else {
                    kept += 1;
                    kept - 1
                }
            })
            .collect();
        let mut grid = Self {
            lo: layout.lo,
            cell,
            cells_x: layout.chunks_x * per_block,
            cells_z: layout.chunks_z * per_block,
            per_block,
            blocks_x: layout.chunks_x,
            blocks,
            starts: Vec::new(),
            entries: Vec::new(),
        };
        let mut cells: Vec<Vec<(u32, u32)>> =
            vec![Vec::new(); kept as usize * per_block * per_block];
        let mut put = |grid: &Self, (x0, z0): (usize, usize), (x1, z1): (usize, usize), entry| {
            for cz in z0..=z1 {
                for cx in x0..=x1 {
                    if let Some(k) = grid.kept(cx, cz) {
                        cells[k].push(entry);
                    }
                }
            }
        };
        for (r, road) in roads.iter().enumerate() {
            for (i, pair) in road.points.windows(2).enumerate() {
                // A waterway as far as its bed reaches (`Terrain::water`) and its banks
                // (`Terrain::bank_up`).
                let reach = if road.kind == RoadKind::Water {
                    let banks = water::reach(road.width) + water::BANKS;
                    Vec2::splat(banks.max(road.widest() / 2.0 + JOIN_REACH))
                } else {
                    Vec2::splat(road.widest() / 2.0 + JOIN_REACH)
                };
                let (lo, hi) = (pair[0].min(pair[1]) - reach, pair[0].max(pair[1]) + reach);
                put(&grid, grid.cell(lo), grid.cell(hi), (r as u32, i as u32));
            }
        }
        for (c, corner) in corners.iter().enumerate() {
            let (lo, hi) = corner
                .points
                .iter()
                .fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
                    (lo.min(p.xz()), hi.max(p.xz()))
                });
            put(
                &grid,
                grid.cell(lo),
                grid.cell(hi),
                ((roads.len() + c) as u32, 0),
            );
        }
        grid.starts.push(0);
        for cell in cells {
            grid.entries.extend(cell);
            grid.starts.push(grid.entries.len() as u32);
        }
        grid
    }

    /// Cell (`cx`, `cz`)'s place among the kept cells, if its chunk is on the map.
    fn kept(&self, cx: usize, cz: usize) -> Option<usize> {
        let b = self.per_block;
        let slot = self.blocks[cz / b * self.blocks_x + cx / b];
        (slot != u32::MAX).then(|| (slot as usize * b + cz % b) * b + cx % b)
    }

    fn cell(&self, p: Vec2) -> (usize, usize) {
        let index = |v: f32, count: usize| ((v / self.cell).max(0.0) as usize).min(count - 1);
        (
            index(p.x - self.lo.x, self.cells_x),
            index(p.y - self.lo.y, self.cells_z),
        )
    }

    /// The entries of cell (`cx`, `cz`).
    fn at(&self, cx: usize, cz: usize) -> &[(u32, u32)] {
        match self.kept(cx, cz) {
            Some(k) => &self.entries[self.starts[k] as usize..self.starts[k + 1] as usize],
            None => &[],
        }
    }

    /// The entries of `p`'s cell and the eight round it: every segment whose edge comes
    /// within `ROAD_CELL` + `JOIN_REACH` of `p` (some twice).
    fn around(&self, p: Vec2) -> impl Iterator<Item = &(u32, u32)> {
        let (cx, cz) = self.cell(p);
        let (x0, x1) = (cx.saturating_sub(1), (cx + 1).min(self.cells_x - 1));
        let (z0, z1) = (cz.saturating_sub(1), (cz + 1).min(self.cells_z - 1));
        (z0..=z1).flat_map(move |z| (x0..=x1).flat_map(move |x| self.at(x, z)))
    }

    fn near(&self, p: Vec2) -> &[(u32, u32)] {
        let (cx, cz) = self.cell(p);
        self.at(cx, cz)
    }
}

/// Ribbons along the roads, set on the ground as the physics sees it and meshed per chunk,
/// and the bridges' structure under and beside their decks.
pub struct RoadRibbons {
    /// Per chunk, the (road, point) pairs whose quads start there.
    by_chunk: Vec<Vec<(usize, usize)>>,
    /// Per chunk, the corners whose first point is in it.
    corners: Vec<Vec<usize>>,
    /// Per chunk, the foot bridges' piers standing in it.
    piers: Vec<Vec<Pier>>,
}

impl RoadRibbons {
    pub fn new(terrain: &Terrain) -> Self {
        let mut by_chunk = vec![Vec::new(); terrain.chunk_count()];
        for (r, road) in terrain.roads.iter().enumerate() {
            for (i, p) in road.points[..road.points.len() - 1].iter().enumerate() {
                by_chunk[terrain.chunk_at(*p)].push((r, i));
            }
        }
        let mut corners = vec![Vec::new(); terrain.chunk_count()];
        for (c, corner) in terrain.corners.iter().enumerate() {
            corners[terrain.chunk_at(corner.points[0].xz())].push(c);
        }
        let mut piers = vec![Vec::new(); terrain.chunk_count()];
        for pier in terrain.piers() {
            piers[terrain.chunk_at(pier.center)].push(pier);
        }
        Self {
            by_chunk,
            corners,
            piers,
        }
    }

    /// The ribbon quads starting in one chunk, into `mesh`, and the bridges' slabs,
    /// parapets and piers into `structure`. Ribbon vertices are at most `DRAPE_STEP` apart across
    /// the road (with one on the crown), each on the ground at the road's own level (its
    /// surface blended with overlapping roads; a bridge's deck, or what passes under it);
    /// waterways lie on the terrain.
    pub fn mesh(
        &self,
        terrain: &Terrain,
        index: usize,
        mesh: &mut FlatMesh,
        structure: &mut FlatMesh,
    ) {
        self.mesh_painted(terrain, index, mesh, structure, None);
    }

    /// `mesh`, and the road markings on the ribbons into `paint` (`markings.rs`: they lie
    /// on the ribbons' rows, and where a better road covers a ribbon there's none).
    pub fn mesh_painted(
        &self,
        terrain: &Terrain,
        index: usize,
        mesh: &mut FlatMesh,
        structure: &mut FlatMesh,
        mut paint: Option<(&crate::markings::Markings, &mut FlatMesh)>,
    ) {
        for &(r, i) in &self.by_chunk[index] {
            // Waterways are the water's surface (`Terrain::water_mesh`).
            if terrain.roads[r].kind == RoadKind::Water {
                continue;
            }
            let strip = Strip::new(terrain, r, i);
            let (road, fine, across) = (strip.road, strip.fine, strip.across);
            let rows: Vec<Vec<Vec3>> = (0..=fine).map(|k| strip.row(k, 0..=across)).collect();
            let color = road.kind.color();
            // Where a better road covers it, only what's left (no two ribbons on top of
            // each other, but for a sliver along the better one's edge).
            let covered = strip.covered(r);
            for pair in rows.windows(2) {
                let (near, far) = (&pair[0], &pair[1]);
                for j in 0..across {
                    let (a, b) = (near[j], near[j + 1]);
                    let (c, d) = (far[j], far[j + 1]);
                    for tri in [[a, b, c], [b, d, c]] {
                        uncovered(tri, &covered, |tri| mesh.triangle(tri, color));
                    }
                }
            }
            if let Some((markings, paint)) = paint.as_mut() {
                markings.segment(&strip, r, &rows, &covered, paint);
            }
            let (near, far) = (&rows[0], &rows[fine]);
            if road.raised {
                // The kerb's face down from its left edge (and from the ends), facing the
                // road, so nothing shows through under the sidewalk's edge.
                let down = Vec3::Y * KERB_FACE;
                for pair in rows.windows(2) {
                    let (a, b) = (pair[0][0], pair[1][0]);
                    let out = -strip.side(i).extend(0.0).xzy();
                    structure.facing([a, b, b - down], KERB_COLOR, out);
                    structure.facing([a, b - down, a - down], KERB_COLOR, out);
                }
                let n = road.points.len();
                for (row, first) in [(near, true), (far, false)] {
                    if (first && i != 0) || (!first && i + 2 != n) {
                        continue;
                    }
                    let ahead = (far[across / 2] - near[across / 2]).with_y(0.0);
                    let out = if first { -ahead } else { ahead };
                    for w in row.windows(2) {
                        let (a, b) = (w[0], w[1]);
                        structure.facing([a, b, b - down], KERB_COLOR, out);
                        structure.facing([a, b - down, a - down], KERB_COLOR, out);
                    }
                }
            }
            if road.bridge && road.kind != RoadKind::Water {
                let edges = |row: &[Vec3], i: usize| {
                    [(row[0], -strip.side(i)), (row[across], strip.side(i))]
                };
                bridge_segment(
                    edges(near, i),
                    edges(far, i + 1),
                    (i == 0, i + 2 == road.points.len()),
                    structure,
                );
            }
        }
        for pier in &self.piers[index] {
            pier.mesh(structure);
        }
        // (The corners are part of the ground: `cut`.)
    }
}

/// One segment of a road's ribbon as drawn: from point `i` to the next, in `fine` + 1 rows
/// across the road of `across` + 1 vertices each.
pub(crate) struct Strip<'a> {
    terrain: &'a Terrain,
    pub(crate) road: &'a Road,
    pub(crate) i: usize,
    /// Rows along: finer where there's more to see (twice on rough roads, four times
    /// around bumps and potholes).
    pub(crate) fine: usize,
    pub(crate) across: usize,
}

impl<'a> Strip<'a> {
    pub(crate) fn new(terrain: &'a Terrain, r: usize, i: usize) -> Self {
        let road = &terrain.roads[r];
        let fine = if road.feature_near(road.along[i], 1.0) {
            4
        } else if road.roughness >= 64.0 {
            2
        } else {
            1
        };
        let step = DRAPE_STEP / fine as f32;
        let width = road
            .width_at(road.along[i])
            .max(road.width_at(road.along[i + 1]));
        let across = 2 * (width / 2.0 / step).ceil().max(1.0) as usize;
        Self {
            terrain,
            road,
            i,
            fine,
            across,
        }
    }

    fn width(&self, i: usize) -> f32 {
        self.road.width_at(self.road.along[i])
    }

    /// Half the road across at point `i`: where it meets another road's end at an angle,
    /// along the mitre between them, stretched to keep the width.
    fn side(&self, i: usize) -> Vec2 {
        let (points, n) = (&self.road.points, self.road.points.len());
        let tangent =
            (points[(i + 1).min(n - 1)] - points[i.saturating_sub(1)]).normalize_or_zero();
        let join = match i {
            0 => self.road.joins[0],
            i if i == n - 1 => self.road.joins[1],
            _ => None,
        };
        let (across, stretch) = match join {
            Some(mitre) => (mitre, 1.0 / mitre.dot(tangent).max(0.7)),
            None => (tangent, 1.0),
        };
        Vec2::new(-across.y, across.x) * stretch * self.width(i) / 2.0
    }

    /// Row `k`'s centre, half the road across from there to the right, and the centreline's
    /// height.
    fn frame(&self, k: usize) -> (Vec2, Vec2, f32) {
        let (road, i) = (self.road, self.i);
        // The last row is exactly the next segment's first (lerping to 1 can round off).
        let f = k as f32 / self.fine as f32;
        let mix = |a: f32, b: f32| if k == self.fine { b } else { a + (b - a) * f };
        let mix2 = |a: Vec2, b: Vec2| if k == self.fine { b } else { a.lerp(b, f) };
        let points = &road.points;
        let centre = mix2(points[i], points[i + 1]);
        let here = road.width_at(mix(road.along[i], road.along[i + 1]));
        let (near, far) = (self.side(i), self.side(i + 1));
        let stretch = mix(
            near.length() / self.width(i),
            far.length() / self.width(i + 1),
        );
        let side = mix2(near, far).normalize_or_zero() * stretch * here;
        (centre, side, mix(road.heights[i], road.heights[i + 1]))
    }

    /// The ribbon in the xz plane, as convex pieces (counter-clockwise) between its rows,
    /// moved `inset` in from its sides and from the road's ends.
    fn pieces(&self, inset: f32) -> impl Iterator<Item = Vec<Vec2>> + '_ {
        let edges = move |k: usize| {
            let (centre, side, _) = self.frame(k);
            let side = side * (1.0 - inset / side.length().max(1e-3));
            [centre - side, centre + side]
        };
        let n = self.road.points.len();
        (0..self.fine).flat_map(move |k| {
            let ([mut l0, mut r0], [mut l1, mut r1]) = (edges(k), edges(k + 1));
            let first = self.i == 0 && k == 0 && self.road.joins[0].is_none();
            let last = self.i + 2 == n && k + 1 == self.fine && self.road.joins[1].is_none();
            let ahead = ((l1 + r1) - (l0 + r0)).normalize_or_zero() * inset;
            if first {
                (l0, r0) = (l0 + ahead, r0 + ahead);
            }
            if last {
                (l1, r1) = (l1 - ahead, r1 - ahead);
            }
            convex([l0, r0, r1, l1])
        })
    }

    /// What of this segment better roads cover (see `outranks`), as convex pieces
    /// (counter-clockwise, `SEAM_OVERLAP` in from their edges). Bridges and waterways
    /// cover nothing and are never covered.
    pub(crate) fn covered(&self, r: usize) -> Vec<Vec<Vec2>> {
        let (terrain, road, i) = (self.terrain, self.road, self.i);
        if !level(road) {
            return Vec::new();
        }
        // Mitred ends are stretched up to 1/0.7.
        let reach = road.widest() / 2.0 / 0.7 + 0.1;
        let (p, q) = (road.points[i], road.points[i + 1]);
        terrain.covered_in(p.min(q) - reach, p.max(q) + reach, |b| {
            b != r && outranks(&terrain.roads, b, r)
        })
    }
}

/// A road on the ground's level: not a bridge or a waterway.
fn level(road: &Road) -> bool {
    !road.bridge && road.kind != RoadKind::Water
}

impl Terrain {
    /// What the roads on the ground (not bridges or waterways) that `over` picks cover
    /// between `lo` and `hi`, as convex pieces (counter-clockwise, `SEAM_OVERLAP` in from
    /// their edges).
    fn covered_in(&self, lo: Vec2, hi: Vec2, over: impl Fn(usize) -> bool) -> Vec<Vec<Vec2>> {
        let grid = &self.road_grid;
        let ((x0, z0), (x1, z1)) = (grid.cell(lo), grid.cell(hi));
        let mut found: Vec<(usize, usize)> = Vec::new();
        for cz in z0..=z1 {
            for cx in x0..=x1 {
                for &(b, j) in grid.at(cx, cz) {
                    let b = b as usize;
                    if self.roads.get(b).is_some_and(level) && over(b) {
                        found.push((b, j as usize));
                    }
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found
            .into_iter()
            .flat_map(|(b, j)| {
                Strip::new(self, b, j)
                    .pieces(SEAM_OVERLAP)
                    .filter(|piece| {
                        let (a, z) = bounds(piece);
                        a.x <= hi.x && a.y <= hi.y && z.x >= lo.x && z.y >= lo.y
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }
}

impl<'a> Strip<'a> {
    /// Row `k`'s vertices `js` (0 at the left edge, `across` at the right one).
    pub(crate) fn row(&self, k: usize, js: impl Iterator<Item = usize>) -> Vec<Vec3> {
        let (road, terrain) = (self.road, self.terrain);
        let (centre, side, level) = self.frame(k);
        js.map(|j| {
            let u = 2.0 * j as f32 / self.across as f32 - 1.0;
            let p = centre + side * u;
            // Looked up a little inside the edge, which may lie just outside the
            // segments' cover on a bend (and would drop off a bridge).
            let q = centre + side * u * 0.98;
            let ground = terrain.ground(q.x, q.y, level).height;
            Vec3::new(p.x, ground + road.kind.lift(), p.y)
        })
        .collect()
    }
}

/// 0 below 0, 1 above 1, smoothly between.
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The lower and upper corners of a polygon's bounding box.
fn bounds(poly: &[Vec2]) -> (Vec2, Vec2) {
    poly.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
        (lo.min(*p), hi.max(*p))
    })
}

/// Twice a polygon's signed area (positive counter-clockwise).
fn area2(poly: &[Vec2]) -> f32 {
    (0..poly.len())
        .map(|k| poly[k].perp_dot(poly[(k + 1) % poly.len()]))
        .sum()
}

/// A quad as convex polygons, counter-clockwise: itself, or (bent past convex, on a
/// tight bend) its two triangles.
fn convex(quad: [Vec2; 4]) -> Vec<Vec<Vec2>> {
    let turns = (0..4).map(|k| {
        let (a, b, c) = (quad[k], quad[(k + 1) % 4], quad[(k + 2) % 4]);
        (b - a).perp_dot(c - b)
    });
    let (left, right) = turns.fold((0, 0), |(l, r), t| {
        (l + (t > 0.0) as usize, r + (t < 0.0) as usize)
    });
    let pieces = if left == 0 || right == 0 {
        vec![quad.to_vec()]
    } else {
        vec![
            vec![quad[0], quad[1], quad[2]],
            vec![quad[0], quad[2], quad[3]],
        ]
    };
    pieces
        .into_iter()
        .filter_map(|mut p| {
            let a = area2(&p);
            if a < 0.0 {
                p.reverse();
            }
            (a.abs() > 1e-6).then_some(p)
        })
        .collect()
}

/// The parts of convex polygon `p` outside convex polygon `q` (both counter-clockwise),
/// as convex polygons, into `out`.
fn subtract(p: Vec<Vec2>, q: &[Vec2], out: &mut Vec<Vec<Vec2>>) {
    let mut rest = p;
    for k in 0..q.len() {
        let (a, b) = (q[k], q[(k + 1) % q.len()]);
        // Inside q is left of a → b.
        let side = |v: Vec2| (b - a).perp_dot(v - a);
        let (mut inside, mut outside) = (Vec::new(), Vec::new());
        for m in 0..rest.len() {
            let (u, v) = (rest[m], rest[(m + 1) % rest.len()]);
            let (su, sv) = (side(u), side(v));
            if su >= 0.0 {
                inside.push(u);
            }
            if su <= 0.0 {
                outside.push(u);
            }
            if (su > 0.0 && sv < 0.0) || (su < 0.0 && sv > 0.0) {
                let x = u.lerp(v, su / (su - sv));
                inside.push(x);
                outside.push(x);
            }
        }
        if outside.len() >= 3 && area2(&outside) > 1e-6 {
            out.push(outside);
        }
        if inside.len() < 3 || area2(&inside) <= 1e-6 {
            return;
        }
        rest = inside;
    }
}

/// What of triangle `tri` lies outside the convex polygons `covered`, as triangles in its
/// plane, each to `emit` (the whole triangle if nothing covers it).
pub(crate) fn uncovered(tri: [Vec3; 3], covered: &[Vec<Vec2>], mut emit: impl FnMut([Vec3; 3])) {
    let flat = tri.map(|v| v.xz());
    let (lo, hi) = bounds(&flat);
    let mut over = covered.iter().filter(|q| {
        let (a, b) = bounds(q);
        a.x < hi.x && a.y < hi.y && b.x > lo.x && b.y > lo.y
    });
    let Some(first) = over.next() else {
        return emit(tri);
    };
    let det = (flat[1] - flat[0]).perp_dot(flat[2] - flat[0]);
    if det.abs() < 1e-9 {
        return emit(tri);
    }
    // Clipped near the triangle's first corner, where f32 has room for the decimals.
    let origin = flat[0];
    let local = |v: &Vec2| *v - origin;
    let start: Vec<Vec2> = flat.iter().map(local).collect();
    let start = if det < 0.0 {
        start.into_iter().rev().collect()
    } else {
        start
    };
    let mut pieces = vec![start];
    for q in std::iter::once(first).chain(over) {
        let q: Vec<Vec2> = q.iter().map(local).collect();
        let mut left = Vec::new();
        for piece in pieces {
            subtract(piece, &q, &mut left);
        }
        pieces = left;
        if pieces.is_empty() {
            return;
        }
    }
    // Heights on the triangle's plane.
    let (e1, e2) = (flat[1] - flat[0], flat[2] - flat[0]);
    let lift = |p: Vec2| {
        let (u, v) = (p.perp_dot(e2) / det, e1.perp_dot(p) / det);
        let y = tri[0].y + (tri[1].y - tri[0].y) * u + (tri[2].y - tri[0].y) * v;
        Vec3::new(p.x + origin.x, y, p.y + origin.y)
    };
    for piece in pieces {
        for k in 1..piece.len() - 1 {
            emit([lift(piece[0]), lift(piece[k]), lift(piece[k + 1])]);
        }
    }
}

/// Sets each road's `meets`:the roads on the ground (not bridges or waterways) it shares
/// a point with (a junction).
fn find_meetings(roads: &mut [Road]) {
    let on_ground = |road: &Road| !road.bridge && !road.raised && road.kind != RoadKind::Water;
    let mut at: std::collections::HashMap<IVec2, Vec<u32>> = Default::default();
    for (r, road) in roads.iter().enumerate().filter(|(_, road)| on_ground(road)) {
        for &p in &road.points {
            at.entry((p * 100.0).round().as_ivec2())
                .or_default()
                .push(r as u32);
        }
    }
    let mut meets = vec![Vec::new(); roads.len()];
    for there in at.values().filter(|there| there.len() > 1) {
        for &a in there {
            meets[a as usize].extend(there.iter().filter(|&&b| b != a));
        }
    }
    for (road, mut meets) in roads.iter_mut().zip(meets) {
        meets.sort_unstable();
        meets.dedup();
        road.meets = meets;
    }
}

/// Where roads on the same level (not waterways) end at one point, sets the `joins` there
/// of the two running on into each other most straight (bending less than a right angle;
/// where more end there, as wide as each other there) to the direction halfway between
/// theirs. (Any others ending there end square, under the better roads:
/// `Strip::covered`.)
fn join_ends(roads: &mut [Road]) {
    // A road's end: (road, 0 for its first point or 1 for its last).
    type End = (usize, usize);
    let mut at: std::collections::HashMap<IVec2, Vec<End>> = Default::default();
    for (r, road) in roads.iter().enumerate() {
        if road.kind == RoadKind::Water {
            continue;
        }
        let n = road.points.len();
        for (end, i) in [(0, 0), (1, n - 1)] {
            let key = (road.points[i] * 100.0).round().as_ivec2();
            at.entry(key).or_default().push((r, end));
        }
    }
    // A road's direction at an end, pointing along it from first to last.
    let direction = |road: &Road, end: usize| {
        let p = &road.points;
        let n = p.len();
        match end {
            0 => (p[1] - p[0]).normalize_or_zero(),
            _ => (p[n - 1] - p[n - 2]).normalize_or_zero(),
        }
    };
    // Sorted, so the same map always joins the same way.
    let mut meetings: Vec<Vec<End>> = at.into_values().filter(|m| m.len() >= 2).collect();
    meetings.sort_unstable();
    for meeting in meetings {
        // Per pair: both directions as running from the first into the second.
        let mut best: Option<(End, End, Vec2, Vec2)> = None;
        for (k, &(a, ea)) in meeting.iter().enumerate() {
            for &(b, eb) in &meeting[k + 1..] {
                let (wa, wb) = (roads[a].ends[ea].0, roads[b].ends[eb].0);
                let alike = meeting.len() == 2 || (wa - wb).abs() < 0.01;
                let unlike = roads[a].bridge != roads[b].bridge || roads[a].path != roads[b].path;
                if a == b || unlike || !alike {
                    continue;
                }
                let into = |road: usize, end: usize| {
                    let d = direction(&roads[road], end);
                    if (road == a) == (end == 1) { d } else { -d }
                };
                let (da, db) = (into(a, ea), into(b, eb));
                if best.is_none_or(|(_, _, ba, bb)| da.dot(db) > ba.dot(bb)) {
                    best = Some(((a, ea), (b, eb), da, db));
                }
            }
        }
        let Some(((a, ea), (b, eb), da, db)) = best else {
            continue;
        };
        let mean = (da + db).normalize_or_zero();
        // Only bends gentler than a right angle.
        if mean == Vec2::ZERO || da.dot(db) < 0.0 {
            continue;
        }
        roads[a].joins[ea] = Some(if ea == 1 { mean } else { -mean });
        roads[b].joins[eb] = Some(if eb == 0 { mean } else { -mean });
    }
}

/// How far a bridge's slab reaches below its deck's edges (m).
pub const DECK_DEPTH: f32 = 0.9;
/// A bridge's parapets: their height above the deck and their thickness (m).
pub const PARAPET_HEIGHT: f32 = 0.9;
pub const PARAPET_WIDTH: f32 = 0.3;
const CONCRETE: [f32; 4] = [0.55, 0.54, 0.51, 1.0];

/// A foot bridge (a path's bridge) longer than this gets piers, at most this far apart
/// (m); road bridges have none.
pub const PIER_SPAN: f32 = 25.0;
/// A pier's thickness along its bridge (m)...
pub const PIER_THICKNESS: f32 = 0.6;
/// ...how much narrower than the deck it is on each side (m)...
const PIER_INSET: f32 = 0.2;
/// ...and how far it keeps off the roads, paths and waterways under it (m), moving along
/// the bridge to find room (a pier with none is left out).
const PIER_CLEAR: f32 = 1.0;

/// A pier under a foot bridge: a concrete box from below the ground to the slab's bottom.
#[derive(Clone, Debug)]
pub struct Pier {
    pub center: Vec2,
    /// Along the bridge (normalised).
    pub axis: Vec2,
    /// Half its size across the bridge.
    pub half_across: f32,
    pub bottom: f32,
    pub top: f32,
}

impl Pier {
    /// Its box, for collisions.
    pub fn solid(&self) -> crate::physics::collision::Upright {
        crate::physics::collision::Upright {
            center: self.center,
            half: Vec2::new(PIER_THICKNESS / 2.0, self.half_across),
            bottom: self.bottom,
            top: self.top,
            angle: self.axis.to_angle(),
        }
    }

    /// Its four sides into `mesh`.
    fn mesh(&self, mesh: &mut FlatMesh) {
        let along = self.axis * PIER_THICKNESS / 2.0;
        let across = self.axis.perp() * self.half_across;
        let corners = [
            along + across,
            along - across,
            -along - across,
            -along + across,
        ]
        .map(|c| self.center + c);
        for k in 0..4 {
            let (a, b) = (corners[k], corners[(k + 1) % 4]);
            let out = ((a + b) / 2.0 - self.center).extend(0.0).xzy();
            let (a0, a1) = (a.extend(self.bottom).xzy(), a.extend(self.top).xzy());
            let (b0, b1) = (b.extend(self.bottom).xzy(), b.extend(self.top).xzy());
            mesh.facing([a0, b0, a1], CONCRETE, out);
            mesh.facing([b0, b1, a1], CONCRETE, out);
        }
    }
}

impl Terrain {
    /// The piers under the foot bridges: one where each span would be longer than
    /// `PIER_SPAN`, evenly spaced, each moved along the bridge (by up to a third of a span)
    /// to keep `PIER_CLEAR` off what's under it.
    pub fn piers(&self) -> Vec<Pier> {
        let mut piers = Vec::new();
        let bridges = self
            .roads
            .iter()
            .filter(|r| r.bridge && r.path && r.kind != RoadKind::Water);
        for road in bridges {
            let total = road.along[road.along.len() - 1];
            let spans = (total / PIER_SPAN).ceil() as usize;
            let room = total / spans as f32 / 3.0;
            for k in 1..spans {
                let want = total * k as f32 / spans as f32;
                let offsets = (0..=(room / 0.5) as usize)
                    .flat_map(|j| [j as f32 * 0.5, -(j as f32) * 0.5])
                    .skip(1);
                let pier = std::iter::once(0.0)
                    .chain(offsets)
                    .find_map(|s| self.pier_at(road, want + s));
                piers.extend(pier);
            }
        }
        piers
    }

    /// A pier `s` metres along `road`, if there's room for it below.
    fn pier_at(&self, road: &Road, s: f32) -> Option<Pier> {
        let i = road
            .along
            .partition_point(|&a| a <= s)
            .clamp(1, road.points.len() - 1)
            - 1;
        let (a, b) = (road.points[i], road.points[i + 1]);
        let length = (road.along[i + 1] - road.along[i]).max(1e-6);
        let t = ((s - road.along[i]) / length).clamp(0.0, 1.0);
        let center = a.lerp(b, t);
        let axis = (b - a).normalize_or_zero();
        let width = road.width_at(s);
        let half_across = width / 2.0 - PIER_INSET;
        let mut bottom = f32::INFINITY;
        let steps = (half_across / 0.5).ceil() as i32;
        for u in -steps..=steps {
            for v in [-0.5, 0.0, 0.5] {
                let p = center
                    + axis.perp() * (u as f32 / steps.max(1) as f32 * half_across)
                    + axis * (v * PIER_THICKNESS);
                if self.road_clearance(p, PIER_CLEAR) < PIER_CLEAR {
                    return None;
                }
                bottom = bottom.min(self.sample(p.x, p.y).0);
            }
        }
        let height = road.heights[i] + (road.heights[i + 1] - road.heights[i]) * t;
        let top = height - road.crown * width / 2.0 - DECK_DEPTH;
        (top - bottom > 0.5).then_some(Pier {
            center,
            axis,
            half_across,
            bottom: bottom - 0.5,
            top,
        })
    }
}

/// One piece of a bridge between two rows across it: for each row the deck's left and
/// right edge with a horizontal vector pointing out of that edge, and whether the piece
/// starts or ends the bridge (which then gets an end face).
fn bridge_segment(
    near: [(Vec3, Vec2); 2],
    far: [(Vec3, Vec2); 2],
    (start, end): (bool, bool),
    mesh: &mut FlatMesh,
) {
    let up = Vec3::Y;
    // Per side and row: deck edge, parapet's outer top, outer bottom, inner top.
    let corners = |(edge, out): (Vec3, Vec2)| {
        let out = out.normalize_or_zero().extend(0.0).xzy() * PARAPET_WIDTH;
        let outer = edge + out;
        [
            edge,
            outer + up * PARAPET_HEIGHT,
            outer - up * DECK_DEPTH,
            edge + up * PARAPET_HEIGHT,
        ]
    };
    let mut quad = |a: Vec3, b: Vec3, c: Vec3, d: Vec3, outward: Vec3| {
        mesh.facing([a, b, c], CONCRETE, outward);
        mesh.facing([b, d, c], CONCRETE, outward);
    };
    let sides = [0, 1].map(|k| (corners(near[k]), corners(far[k]), near[k].1));
    for &(n, f, out) in &sides {
        let out = out.extend(0.0).xzy();
        // Outer face, top, inner face.
        quad(n[2], n[1], f[2], f[1], out);
        quad(n[3], n[1], f[3], f[1], up);
        quad(n[0], n[3], f[0], f[3], -out);
    }
    // Underside, between the outer bottoms.
    let ((ln, lf, _), (rn, rf, _)) = (sides[0], sides[1]);
    quad(ln[2], rn[2], lf[2], rf[2], -up);
    // End faces: the slab under the deck.
    for (cap, (l, r), toward) in [
        (start, (ln, rn), lf[0] - ln[0]),
        (end, (lf, rf), ln[0] - lf[0]),
    ] {
        if cap {
            quad(l[2], r[2], l[0], r[0], -toward);
        }
    }
}

/// Height at full-detail vertex (`lx`, `lz`) of a chunk stored at `step`, from its
/// `(m + 1)²` coarse vertices: on the coarse triangles, split along the same diagonal as
/// `Terrain::triangle`, so every full-detail triangle lies flat within a coarse one.
fn on_coarse_grid(coarse: &[f32], m: usize, step: usize, lx: usize, lz: usize) -> f32 {
    let (ix, iz) = ((lx / step).min(m - 1), (lz / step).min(m - 1));
    let u = (lx - ix * step) as f32 / step as f32;
    let v = (lz - iz * step) as f32 / step as f32;
    let h = |i: usize, j: usize| coarse[(iz + j) * (m + 1) + ix + i];
    on_cell_triangles([h(0, 0), h(1, 0), h(0, 1), h(1, 1)], false, u, v)
}

/// Whether a full-detail cell is split along its b–c diagonal rather than a–d, from the
/// 4 × 4 heights around it (`around[z][x]`; the cell's corners a, b, c, d are [1][1],
/// [1][2], [2][1], [2][2]): along the diagonal whose middle is nearer the middle of a
/// smooth surface through them (bicubic Catmull-Rom), so ridges and valleys run along
/// the triangles' edges instead of zigzagging across them. A tie is a–d.
pub(crate) fn split_bc(around: [[f32; 4]; 4]) -> bool {
    const W: [f32; 4] = [-1.0 / 16.0, 9.0 / 16.0, 9.0 / 16.0, -1.0 / 16.0];
    let middle: f32 = (0..16)
        .map(|k| W[k / 4] * W[k % 4] * around[k / 4][k % 4])
        .sum();
    let (a, b, c, d) = (around[1][1], around[1][2], around[2][1], around[2][2]);
    (middle - (b + c) / 2.0).abs() < (middle - (a + d) / 2.0).abs()
}

/// A grid cell's two triangles from its corners (a: low x and z, b: high x, c: high z,
/// d: high x and z), wound counter-clockwise from above: split along a–d, or with `bc`
/// along b–c (see `split_bc`).
pub(crate) fn cell_triangles<T: Copy>([a, b, c, d]: [T; 4], bc: bool) -> [[T; 3]; 2] {
    if bc {
        [[a, c, b], [b, c, d]]
    } else {
        [[a, d, b], [a, c, d]]
    }
}

/// A value per corner of a grid cell (a, b, c, d as `cell_triangles`) at (`u`, `v`)
/// across it (0..1 along x and z), on its triangles split along a–d or b–c.
pub(crate) fn on_cell_triangles([a, b, c, d]: [f32; 4], bc: bool, u: f32, v: f32) -> f32 {
    if bc {
        if u + v < 1.0 {
            a + (b - a) * u + (c - a) * v
        } else {
            d + (c - d) * (1.0 - u) + (b - d) * (1.0 - v)
        }
    } else if u > v {
        a + (b - a) * (u - v) + (d - a) * v
    } else {
        a + (c - a) * (v - u) + (d - a) * u
    }
}

/// A baked file's fingerprint (FNV-1a): players on a server must all drive the same map,
/// and a map sent by the server is checked by it.
pub fn fingerprint(file: &[u8]) -> u64 {
    file.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A chunk's `side`² heights (m), stored as centimetres predicted from their neighbours
/// before them (see `tools/bake`): low bytes, then high bytes.
fn predicted_heights(r: &mut Bytes, side: usize) -> Result<Vec<f32>, String> {
    let count = side * side;
    let (low, high) = (r.take(count)?, r.take(count)?);
    let mut cm = vec![0u16; count];
    for j in 0..side {
        for i in 0..side {
            let at = |i: usize, j: usize| cm[j * side + i];
            let guess = match (i, j) {
                (0, 0) => 0,
                (0, _) => at(0, j - 1),
                (_, 0) => at(i - 1, 0),
                _ => at(i - 1, j)
                    .wrapping_add(at(i, j - 1))
                    .wrapping_sub(at(i - 1, j - 1)),
            };
            let k = j * side + i;
            cm[k] = guess.wrapping_add(u16::from_le_bytes([low[k], high[k]]));
        }
    }
    Ok(cm.into_iter().map(|h| h as f32 / 100.0).collect())
}

/// Little-endian reader over the baked file; reading past its end is an error (a file
/// cut short or not a map), never a panic: a map may come from a server.
struct Bytes<'a>(&'a [u8]);

/// Why a file that inflated isn't a whole map.
const CUT_SHORT: &str = "the file ends too soon";

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let (head, rest) = self.0.split_at_checked(n).ok_or(CUT_SHORT)?;
        self.0 = rest;
        Ok(head)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        Ok(self.take(N)?.try_into().expect("N bytes"))
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Result<u32, String> {
        self.array().map(u32::from_le_bytes)
    }

    /// A float, which must be a number.
    fn f32(&mut self) -> Result<f32, String> {
        let value = self.array().map(f32::from_le_bytes)?;
        if value.is_finite() {
            Ok(value)
        } else {
            Err("a number in the file isn't one".into())
        }
    }

    fn f64(&mut self) -> Result<f64, String> {
        self.array().map(f64::from_le_bytes)
    }

    /// How many of something follow, each at least `least` bytes long: no more than the
    /// rest of the file holds (so a damaged count can't ask for more than there is).
    fn count(&mut self, least: usize) -> Result<usize, String> {
        let count = self.u32()? as usize;
        if count.saturating_mul(least) > self.0.len() {
            return Err(CUT_SHORT.into());
        }
        Ok(count)
    }

    /// A point in the plane, which must lie on the map's rectangle or near it.
    fn point(&mut self, layout: &Layout) -> Result<Vec2, String> {
        on_map(Vec2::new(self.f32()?, self.f32()?), layout)
    }
}

/// `p`, if it lies on the map's rectangle or near it.
fn on_map(p: Vec2, layout: &Layout) -> Result<Vec2, String> {
    let near = |p: Vec2| p.cmpge(layout.lo - OFF_MAP).all() && p.cmple(layout.hi() + OFF_MAP).all();
    if near(p) {
        Ok(p)
    } else {
        Err(format!("a point ({}, {}) is far off the map", p.x, p.y))
    }
}

/// Accumulates flat-shaded, vertex-coloured triangles.
#[derive(Default, Clone)]
pub struct FlatMesh {
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) normals: Vec<[f32; 3]>,
    pub(crate) colors: Vec<[f32; 4]>,
}

impl FlatMesh {
    /// A triangle wound to face upward.
    pub fn triangle(&mut self, tri: [Vec3; 3], color: [f32; 4]) {
        self.facing(tri, color, Vec3::Y);
    }

    /// A triangle wound so that its normal points to the same side as `outward`.
    pub fn facing(&mut self, [a, mut b, mut c]: [Vec3; 3], color: [f32; 4], outward: Vec3) {
        let mut normal = (b - a).cross(c - a).normalize_or_zero();
        if normal.dot(outward) < 0.0 {
            (b, c, normal) = (c, b, -normal);
        }
        for v in [a, b, c] {
            self.positions.push(v.to_array());
            self.normals.push(normal.to_array());
            self.colors.push(color);
        }
    }

    /// How many triangles it has.
    pub fn triangles(&self) -> usize {
        self.positions.len() / 3
    }

    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    /// Adds another mesh's triangles.
    pub fn append(&mut self, other: FlatMesh) {
        self.positions.extend(other.positions);
        self.normals.extend(other.normals);
        self.colors.extend(other.colors);
    }

    pub fn build(self) -> Mesh {
        let indices = (0..self.positions.len() as u32).collect();
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(indices))
    }

    /// The mesh with its vertices relative to `origin` (for an entity placed there).
    pub fn build_around(mut self, origin: Vec3) -> Mesh {
        for p in &mut self.positions {
            *p = (Vec3::from_array(*p) - origin).to_array();
        }
        self.build()
    }
}

/// Land use class of paved areas (see `tools/bake`).
const PAVED: u8 = 10;
/// Land use classes of front gardens' lawns and farms' yards (see `tools/bake`).
const LAWN: u8 = 11;
const YARD: u8 = 12;
/// Grass (land use class).
const MEADOW: u8 = 6;

/// What the ground of a land use class (see `tools/bake`) is.
fn land_surface(class: u8) -> Surface {
    match class {
        2..=5 => Surface::Field,
        7 | 8 => Surface::Forest,
        9 => Surface::Water,
        PAVED => Surface::Asphalt,
        YARD => Surface::Gravel,
        _ => Surface::Grass,
    }
}

/// Natural ground facing up less than this (its normal's y) is bare earth.
const STEEP: f32 = 0.85;

/// Ground colour for a land use class (see `tools/bake`), with steep natural slopes
/// showing bare earth.
pub fn ground_color(class: u8, up: f32, variation: usize) -> [f32; 4] {
    let jitter = (hash(variation as u32) - 0.5) * 0.04;
    let base = match class {
        1 => Vec3::new(0.42, 0.56, 0.33),     // residential: gardens
        2 => Vec3::new(0.78, 0.68, 0.42),     // field: ripe grain
        3 => Vec3::new(0.70, 0.62, 0.42),     // field: stubble
        4 => Vec3::new(0.52, 0.41, 0.30),     // field: ploughed
        5 => Vec3::new(0.46, 0.60, 0.26),     // field: green crop
        6 => Vec3::new(0.36, 0.58, 0.28),     // meadow
        7 => Vec3::new(0.32, 0.44, 0.24),     // scrub
        8 => Vec3::new(0.17, 0.32, 0.15),     // forest
        9 => Vec3::new(0.22, 0.42, 0.58),     // water
        PAVED => Vec3::new(0.30, 0.30, 0.32), // paved area
        LAWN => Vec3::new(0.30, 0.56, 0.22),  // a front garden's lawn
        YARD => Vec3::new(0.55, 0.50, 0.42),  // a farm's gravel yard
        _ => Vec3::new(0.34, 0.53, 0.27),     // unmapped: grass
    };
    let natural = !matches!(class, 8..=10 | YARD);
    let base = if natural && up < STEEP {
        Vec3::new(0.47, 0.40, 0.33)
    } else {
        base
    };
    (base + Vec3::splat(jitter)).extend(1.0).to_array()
}

/// The ground's colour as drawn in 3D: as `ground_color` (the map's), but a lake is grass
/// (its bed under the waterline is mud, `Terrain::wet_ground`, and the water's surface is
/// drawn over it, `water`), and where `crops` are drawn their fields are too (the soil
/// under them out to their foot is `crops::soil`'s, which follows their outline).
fn land_color(class: u8, up: f32, variation: usize, crops: bool) -> [f32; 4] {
    let grass = class == water::WATER || (crops && crate::crops::crop_of(class).is_some());
    ground_color(if grass { 0 } else { class }, up, variation)
}

/// Integer hash to [0, 1).
pub fn hash(n: u32) -> f32 {
    let mut h = n.wrapping_mul(0x27d4_eb2d) ^ 0x1656_67b1;
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    (h & 0x00ff_ffff) as f32 / 16_777_216.0
}

/// From `point` on the segment starting at `points[i]`, `shift` metres along the line
/// (towards its last point if positive): the segment and point there, or `Err` with its
/// end if it ends before.
fn walk_along(
    points: &[Vec2],
    mut i: usize,
    mut point: Vec2,
    shift: f32,
) -> Result<(usize, Vec2), (usize, Vec2)> {
    let mut left = shift.abs();
    while left > 0.0 {
        let to = if shift > 0.0 {
            points[i + 1]
        } else {
            points[i]
        };
        let gap = point.distance(to);
        if gap >= left {
            return Ok((i, point.move_towards(to, left)));
        }
        left -= gap;
        point = to;
        if shift > 0.0 && i + 2 < points.len() {
            i += 1;
        } else if shift < 0.0 && i > 0 {
            i -= 1;
        } else {
            return Err((i, point));
        }
    }
    Ok((i, point))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_baked_map_says_where_it_is() {
        let frame = Terrain::baked().frame.unwrap();
        assert_eq!(frame, crate::osm::Frame::around(50.0118569, 10.8455963));
        assert_eq!(frame.zone, 32);
    }

    #[test]
    fn the_baked_map_knows_its_roads_classes_and_junction_lines() {
        let terrain = Terrain::baked();
        let of = |class| terrain.roads.iter().filter(move |r| r.class == class);
        // The motorway's carriageways, one way each, two or three lanes (some of its links
        // are tagged both ways).
        let motorways = of(RoadClass::Motorway).count();
        assert!(motorways >= 30);
        assert!(of(RoadClass::Motorway).filter(|r| r.oneway == 0).count() * 4 < motorways);
        assert!(of(RoadClass::Motorway).any(|r| r.lanes == 3));
        for class in [
            RoadClass::Primary,
            RoadClass::Secondary,
            RoadClass::Tertiary,
        ] {
            assert!(of(class).count() >= 50, "{class:?}");
            assert!(of(class).all(|r| r.for_cars()), "{class:?}");
        }
        assert!(of(RoadClass::Residential).count() >= 300);
        // Paths, sidewalks and waterways are of no class.
        let not_for_cars = terrain.roads.iter().filter(|r| !r.for_cars() || r.raised);
        assert!(
            not_for_cars
                .into_iter()
                .all(|r| r.class == RoadClass::Other)
        );
        // Every stop and give-way line is on a road for cars, within it.
        assert!(terrain.junction_lines.len() >= 200);
        assert!(terrain.junction_lines.iter().any(|l| l.stop));
        for line in &terrain.junction_lines {
            let road = &terrain.roads[line.road];
            assert!(road.for_cars() && !road.raised);
            assert!((0.0..=road.along[road.along.len() - 1] + 0.01).contains(&line.along));
        }
    }

    #[test]
    fn the_baked_map_knows_turn_pockets_and_what_road_ends_run_into() {
        let terrain = Terrain::baked();
        let roads = &terrain.roads;
        for (r, road) in roads.iter().enumerate() {
            for (end, into) in road.runs_into.iter().enumerate() {
                // Ends that run into each other know each other.
                if let Some((other, other_end)) = *into {
                    assert_eq!(roads[other].runs_into[other_end], Some((r, end)));
                }
                // A tapered end runs into the road it widens to (a motorway carriageway
                // may go on into it at a ramp's node).
                if road.ends[end].1 > 0.0 {
                    let (other, _) = (into.or_else(|| crate::lanes::goes_on(roads, r, end)))
                        .expect("a tapered end runs into a road");
                    assert!((roads[other].width - road.ends[end].0).abs() < 0.01);
                }
            }
            if road.lanes == 0 {
                assert_eq!((road.forward.count, road.backward.count), (0, 0));
            }
        }
        // The B 279's pockets (as way 203963625): two lanes one way, the left one turning
        // left, one lane the other way; the centre line not to be crossed. Per pocket: the
        // way with the turn lane and the end it starts at.
        let pockets: Vec<(usize, &Lanes, &Lanes, usize)> = (roads.iter().enumerate())
            .filter(|(_, road)| road.class == RoadClass::Primary && road.oneway == 0)
            .flat_map(|(r, road)| {
                [
                    (r, &road.forward, &road.backward, 0),
                    (r, &road.backward, &road.forward, 1),
                ]
            })
            .filter(|(r, pocket, back, _)| {
                let lanes = pocket.lanes();
                (roads[*r].lanes, lanes.len(), back.count) == (3, 2, 1)
                    && lanes[0].turns == turn::LEFT
                    && lanes[1].turns & turn::THROUGH != 0
            })
            .collect();
        assert!(pockets.len() >= 20, "{} pockets", pockets.len());
        for (_, pocket, back, _) in &pockets {
            let changes = pocket.lanes().iter().map(|l| l.change);
            if pocket.lanes()[0].change != LaneChange::Untagged {
                let tagged = [LaneChange::NotLeft, LaneChange::Yes];
                assert!(changes.eq(tagged));
                assert_eq!(back.lanes()[0].change, LaneChange::No);
            }
        }
        // At half of them the narrower road before widens into it (the others start at a
        // junction or behind another pocket).
        let widened = (pockets.iter())
            .filter(|(r, _, _, start)| {
                roads[*r].runs_into[*start].is_some_and(|(other, end)| {
                    roads[other].ends[end].1 > 0.0 && roads[other].width < roads[*r].width
                })
            })
            .count();
        assert!(
            widened * 5 > pockets.len() * 2,
            "{widened} of {}",
            pockets.len()
        );
    }

    #[test]
    fn spawns_are_read_from_text() {
        assert_eq!(
            Spawn::parse("-2984.5 -2007.2 180"),
            Ok(Spawn {
                at: Vec2::new(-2984.5, -2007.2),
                heading: Some(180.0)
            })
        );
        assert_eq!(Spawn::parse("10,-20").map(|s| s.heading), Ok(None));
        assert!(Spawn::parse("10").is_err());
        assert!(Spawn::parse("10 x").is_err());
        assert!(Spawn::parse("1 2 3 4").is_err());
        assert!(Spawn::parse("NaN 2").is_err());
    }

    #[test]
    fn spawns_lie_on_a_road() {
        let terrain = Terrain::baked();
        let spawn = Spawn::DEFAULT;
        let spawns = terrain.road_spawns(&spawn, 3, 9.0);
        assert_eq!(spawns.len(), 3);
        assert!(spawns[0].0.distance(spawns[2].0) > 10.0);
        // At the spawn point (Gerach), facing along the spawn heading.
        assert!(spawns[0].0.distance(spawn.at) < 30.0);
        for (p, yaw) in &spawns {
            let facing = Vec2::new(-yaw.sin(), -yaw.cos());
            assert!(
                facing.dot(spawn.direction().unwrap()) > 0.5,
                "facing {facing} at {p}"
            );
        }
    }

    #[test]
    fn drive_spots_lie_on_a_road_facing_the_heading() {
        let terrain = Terrain::baked();
        let on_road = |p: Vec2| {
            terrain.roads.iter().any(|road| {
                road.kind != RoadKind::Water
                    && road.points.windows(2).any(|pair| {
                        let (a, b) = (pair[0], pair[1]);
                        let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                        a.lerp(b, t).distance(p) < road.width / 2.0
                    })
            })
        };
        for &(x, z) in &[(0.0, 0.0), (1500.0, -2000.0), (-3000.0, 2500.0)] {
            for heading in [Vec2::X, Vec2::NEG_Y] {
                let (spot, yaw) = terrain.drive_spot(Vec2::new(x, z), heading).unwrap();
                assert!(on_road(spot), "{spot} isn't on a road");
                assert!(terrain.inside(spot.x, spot.y));
                let facing = Vec2::new(-yaw.sin(), -yaw.cos());
                assert!(
                    facing.dot(heading) >= 0.0,
                    "facing {facing}, heading {heading}"
                );
            }
        }
    }

    #[test]
    fn drive_spots_move_along_the_road() {
        let terrain = Terrain::baked();
        let p = Vec2::new(1500.0, -2000.0);
        let (spot, _) = terrain.drive_spot(p, Vec2::X).unwrap();
        for shift in [-25.0, -8.0, 8.0, 25.0] {
            let (moved, _) = terrain.drive_spot_along(p, Vec2::X, shift).unwrap();
            let apart = moved.distance(spot);
            assert!(
                apart > 0.5 * shift.abs() && apart < shift.abs() + 0.5,
                "{shift} m along the road is {apart} m away"
            );
            // Still on that road: the nearest spot from there is itself.
            let (again, _) = terrain.drive_spot(moved, Vec2::X).unwrap();
            assert!(again.distance(moved) < 0.1, "{moved} isn't in the lane");
        }
    }

    #[test]
    fn roads_have_their_surface_and_the_land_its_own() {
        let terrain = Terrain::baked();
        // At each road's middle, the road's own surface, but for a few crossings.
        let (mut seen, mut own, mut count) = (Vec::new(), 0, 0);
        for road in terrain.roads.iter().filter(|r| r.kind != RoadKind::Water) {
            let p = road.points[road.points.len() / 2];
            own += (terrain.surface(p.x, p.y) == road.kind.surface()) as usize;
            count += 1;
            if !seen.contains(&road.kind) {
                seen.push(road.kind);
            }
        }
        assert!(own as f32 > 0.97 * count as f32, "{own} of {count}");
        // Asphalt, gravel, dirt, cobbles, and the sidewalks' slabs and cycle tracks.
        assert_eq!(seen.len(), 6, "{seen:?}");
        // Away from the roads, the land use decides.
        let forest = (0..10_000)
            .map(|i| {
                Vec2::new(
                    (i % 100) as f32 * 80.0 - 4000.0,
                    (i / 100) as f32 * 80.0 - 4000.0,
                )
            })
            .find(|&p| terrain.land_class(p.x, p.y) == 8 && terrain.road_grid.near(p).is_empty())
            .unwrap();
        assert_eq!(terrain.surface(forest.x, forest.y), Surface::Forest);
    }

    #[test]
    fn bridges_carry_whats_on_them_and_let_roads_pass_under() {
        let terrain = Terrain::baked();
        let mut underpasses = 0;
        for road in terrain
            .roads
            .iter()
            .filter(|r| r.bridge && r.kind != RoadKind::Water)
        {
            for (i, (&p, &centre)) in road.points.iter().zip(&road.heights).enumerate() {
                let deck = terrain.ground(p.x, p.y, centre).height;
                assert!(
                    (deck - centre).abs() < 0.2,
                    "deck at {deck}, road at {centre}, {i} of {} at {p}, top {}, under {}",
                    road.points.len(),
                    terrain.ground(p.x, p.y, f32::INFINITY).height,
                    terrain.sample(p.x, p.y).0
                );
                let (under, _) = terrain.sample(p.x, p.y);
                // Well below, and a road there (where the terrain lies a little lower).
                if deck - under > 4.0 && under > terrain.land(p.x, p.y).0 + 0.02 {
                    underpasses += 1;
                    assert_eq!(terrain.ground(p.x, p.y, under + 0.3).height, under);
                    assert_eq!(terrain.ground(p.x, p.y, deck + 0.3).height, deck);
                }
            }
        }
        assert!(underpasses > 10, "{underpasses} points over roads");
    }

    #[test]
    fn potholes_and_bumps_are_in_the_road() {
        let mut terrain = Terrain::baked();
        // The middle of a long asphalt road, away from others.
        let (r, i) = terrain
            .roads
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind == RoadKind::Asphalt && !r.bridge && r.points.len() > 100)
            .find_map(|(r, road)| {
                let i = road.points.len() / 2;
                let p = road.points[i];
                (terrain
                    .road_grid
                    .near(p)
                    .iter()
                    .all(|&(o, _)| o as usize == r))
                .then_some((r, i))
            })
            .unwrap();
        let (p, along) = (terrain.roads[r].points[i], terrain.roads[r].along[i]);
        let before = terrain.sample(p.x, p.y).0;
        let feature = |kind, along, size, height| Feature {
            kind,
            along,
            right: 0.0,
            size,
            height,
        };
        terrain.roads[r].features = vec![
            feature(crate::relief::FeatureKind::Pothole, along, 0.8, -0.06),
            feature(crate::relief::FeatureKind::Bump, along + 5.0, 0.6, 0.08),
        ];
        let dip = terrain.sample(p.x, p.y).0 - before;
        assert!((dip + 0.06).abs() < 0.002, "pothole {dip} m deep");
        // The bump goes right across, also near the edge.
        let ahead = (terrain.roads[r].points[i + 5] - p).normalize();
        let q = p + ahead * 5.0 + ahead.perp() * (terrain.roads[r].width / 2.0 - 0.3);
        let without = {
            let saved = std::mem::take(&mut terrain.roads[r].features);
            let h = terrain.sample(q.x, q.y).0;
            terrain.roads[r].features = saved;
            h
        };
        let rise = terrain.sample(q.x, q.y).0 - without;
        assert!(rise > 0.05, "bump {rise} m high");
    }

    #[test]
    fn the_terrain_stays_under_bridge_decks() {
        let terrain = Terrain::baked();
        for road in terrain
            .roads
            .iter()
            .filter(|r| r.bridge && r.kind != RoadKind::Water)
        {
            let n = road.points.len();
            // Not at the ends, where the approaches carry on.
            for i in 1..n - 1 {
                let p = road.points[i];
                let across = (road.points[i + 1] - road.points[i - 1]).normalize().perp();
                for u in [-0.45, -0.25, 0.0, 0.25, 0.45] {
                    let q = p + across * u * road.width;
                    let deck = road.heights[i] - road.crown * (u * road.width).abs();
                    let land = terrain.land(q.x, q.y).0;
                    assert!(
                        land < deck - 0.05,
                        "terrain {land} through a deck at {deck}, at {q}"
                    );
                }
            }
        }
    }

    #[test]
    fn no_barrier_stands_under_a_bridge() {
        // Bridges draw their own parapets: no barrier runs along one under its deck (and
        // parapets), nor stands across a road for cars under or beside one (away from its ends, where
        // the approaches' rails begin).
        let terrain = Terrain::baked();
        let bridges: Vec<&Road> = (terrain.roads.iter())
            .filter(|r| r.bridge && r.kind != RoadKind::Water)
            .collect();
        let on_road_for_cars = |p: Vec2| {
            terrain.road_grid.near(p).iter().any(|&(r, i)| {
                let road = &terrain.roads[r as usize];
                let (a, b) = (road.points[i as usize], road.points[i as usize + 1]);
                let t = ((p - a).dot(b - a) / a.distance_squared(b).max(1e-6)).clamp(0.0, 1.0);
                road.for_cars() && !road.bridge && a.lerp(b, t).distance(p) < road.width / 2.0
            })
        };
        let mut found = Vec::new();
        for fence in &terrain.fences {
            for w in fence.points.windows(2) {
                let heading = (w[1] - w[0]).normalize_or_zero();
                let steps = (w[0].distance(w[1]) / 0.5).ceil().max(1.0) as usize;
                for k in 0..steps {
                    let p = w[0].lerp(w[1], (k as f32 + 0.5) / steps as f32);
                    for road in &bridges {
                        // Inside the span only (not beyond its ends).
                        let n = road.points.len();
                        let under = road.points.windows(2).enumerate().find_map(|(i, s)| {
                            let along = s[1] - s[0];
                            let t = (p - s[0]).dot(along) / along.length_squared().max(1e-6);
                            let off = s[0].lerp(s[1], t.clamp(0.0, 1.0)).distance(p);
                            let at = road.along[i] + t * s[0].distance(s[1]);
                            ((0.0..=1.0).contains(&t) && at > 2.0 && at < road.along[n - 1] - 2.0)
                                .then_some((off, along.normalize_or_zero()))
                        });
                        let Some((off, along)) = under else { continue };
                        let half = road.width / 2.0;
                        if (off < half + PARAPET_WIDTH + 0.2 && along.dot(heading).abs() > 0.7)
                            || (off < half + 3.0 && on_road_for_cars(p))
                        {
                            found.push(p);
                        }
                    }
                }
            }
        }
        found.dedup_by(|a, b| a.distance(*b) < 5.0);
        assert!(found.is_empty(), "barriers under bridges at {found:?}");
    }

    #[test]
    fn foot_bridges_span_the_motorway() {
        // The foot bridges over the motorway (Gerach's Autobahn corridor), their decks
        // well above it and their piers off it.
        let terrain = Terrain::baked();
        let piers = terrain.piers();
        for at in [Vec2::new(8524.0, -5458.0), Vec2::new(2399.0, 4289.0)] {
            let bridge = (terrain.roads.iter())
                .find(|r| r.bridge && r.path && r.points.iter().any(|p| p.distance(at) < 15.0))
                .unwrap_or_else(|| panic!("no foot bridge at {at}"));
            let mut over = 0;
            for (i, &p) in bridge.points.iter().enumerate() {
                let below = terrain.ground(p.x, p.y, f32::NEG_INFINITY);
                let motorway = terrain.road_grid.near(p).iter().any(|&(r, _)| {
                    let road = &terrain.roads[r as usize];
                    road.class == RoadClass::Motorway && !road.bridge && terrain.under_road(p, 0.0)
                });
                if motorway {
                    over += 1;
                    let clearance = bridge.heights[i] - DECK_DEPTH - below.height;
                    assert!(clearance > 4.5, "{clearance} m over the motorway at {p}");
                }
            }
            assert!(
                over > 10,
                "the bridge at {at} crosses the motorway for {over} m"
            );
            let near: Vec<&Pier> = piers
                .iter()
                .filter(|p| p.center.distance(at) < 60.0)
                .collect();
            assert!(!near.is_empty(), "no piers under the bridge at {at}");
            for pier in near {
                assert!(terrain.road_clearance(pier.center, 2.0) >= 1.0, "{pier:?}");
                assert!(pier.top > pier.bottom + 1.0);
            }
        }
        // Solid: their boxes reach from below the ground to the slab.
        for pier in &piers {
            let solid = pier.solid();
            assert!(solid.bottom < solid.top && solid.half.x > 0.2 && solid.half.y > 0.5);
        }
    }

    #[test]
    fn where_roads_overlap_only_the_best_is_drawn() {
        let terrain = Terrain::baked();
        let ribbons = RoadRibbons::new(&terrain);
        // How far inside each road (on the ground or not) `p` is, where it's inside.
        let inside = |p: Vec2| {
            let mut found: Vec<(usize, f32)> = Vec::new();
            for &(r, i) in terrain.road_grid.near(p) {
                let Some(road) = terrain.roads.get(r as usize) else {
                    continue;
                };
                let (a, b) = (road.points[i as usize], road.points[i as usize + 1]);
                let length = a.distance(b).max(1e-6);
                let t = (p - a).dot(b - a) / (length * length);
                // Ribbons end square.
                let n = road.points.len();
                if (t < 0.0 && i == 0) || (t > 1.0 && i as usize + 2 == n) {
                    continue;
                }
                let t = t.clamp(0.0, 1.0);
                let s = road.along[i as usize] + t * length;
                let margin = road.width_at(s) / 2.0 - a.lerp(b, t).distance(p);
                match found.iter_mut().find(|f| f.0 == r as usize) {
                    Some(f) => f.1 = f.1.max(margin),
                    None => found.push((r as usize, margin)),
                }
            }
            found.retain(|f| f.1 >= 0.0);
            found
        };
        let (mut checked, mut wrong) = (0, Vec::new());
        // At the junction the user found (a cobbled lane into Grubenweg), around Gerach
        // and in Baunach.
        for centre in [
            Vec2::new(-2945.5, -1939.2),
            Vec2::new(-2984.5, -2007.2),
            Vec2::new(-87.0, 2286.0),
        ] {
            let index = terrain.chunk_at(centre);
            let (mut roads, mut structure) = (FlatMesh::default(), FlatMesh::default());
            ribbons.mesh(&terrain, index, &mut roads, &mut structure);
            for (t, color) in roads.positions.chunks(3).zip(roads.colors.chunks(3)) {
                let c = t
                    .iter()
                    .fold(Vec2::ZERO, |c, v| c + Vec2::new(v[0], v[2]) / 3.0);
                let found = inside(c);
                let level = |r: usize| {
                    let road = &terrain.roads[r];
                    !road.bridge && road.kind != RoadKind::Water
                };
                if found.iter().any(|f| !level(f.0)) {
                    continue;
                }
                let best = found.iter().copied().reduce(|a, b| {
                    if outranks(&terrain.roads, b.0, a.0) {
                        b
                    } else {
                        a
                    }
                });
                if let Some((r, _)) = best.filter(|b| b.1 > 0.1 && found.len() > 1) {
                    checked += 1;
                    if color[0] != terrain.roads[r].kind.color() {
                        wrong.push(c);
                    }
                }
            }
        }
        assert!(
            checked > 200,
            "only {checked} triangles where roads overlap"
        );
        assert!(
            wrong.is_empty(),
            "{} of {checked} triangles show a lesser road, e.g. {:?}",
            wrong.len(),
            &wrong[..wrong.len().min(8)]
        );
    }

    #[test]
    fn physics_matches_full_detail_render_triangles() {
        let terrain = Terrain::baked();
        let full: Vec<usize> = (0..terrain.chunk_count())
            .filter(|&c| terrain.has_chunk(c) && terrain.chunk_step(c) == 1)
            .step_by(97)
            .collect();
        assert!(full.len() > 10);
        let (mut b_to_c, mut triangles) = (0, 0);
        for index in full {
            let mut mesh = FlatMesh::default();
            terrain.ground_mesh(index, false, &mut mesh);
            for tri in mesh.positions.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|k| Vec3::from_array(tri[k]));
                let p = (a + b * 2.0 + c * 3.0) / 6.0;
                let normal = (b - a).cross(c - a);
                let plane_y = a.y - (normal.x * (p.x - a.x) + normal.z * (p.z - a.z)) / normal.y;
                let (y, up) = terrain.land(p.x, p.z);
                // (f32 at 5 km off the middle, on slopes up to 45°: a few mm.)
                assert!((y - plane_y).abs() < 5e-3, "{p}: {y} drawn at {plane_y}");
                assert!(up.dot(normal.normalize()) > 0.9999, "{p}");
                assert!((terrain.drawn_land(p.x, p.z) - plane_y).abs() < 5e-3, "{p}");
                // A triangle with corners at both low x and high x, low z and high z
                // isn't the b–c split's.
                triangles += 1;
                let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
                let corner = |v: Vec3| v.x == lo.x && v.z == lo.z || v.x == hi.x && v.z == hi.z;
                if !(corner(a) && corner(b) || corner(b) && corner(c) || corner(c) && corner(a)) {
                    b_to_c += 1;
                }
            }
        }
        // Both diagonals are used.
        assert!(
            b_to_c * 5 > triangles && b_to_c * 5 < triangles * 4,
            "{b_to_c} of {triangles}"
        );
    }

    /// `flat` at full detail with its heights `height(x, z)`.
    fn full_detail(height: impl Fn(f32, f32) -> f32) -> Terrain {
        let mut terrain = Terrain::flat();
        let m = terrain.chunk_cells;
        for chunk in &mut terrain.chunks {
            chunk.step = 1;
            chunk.classes = vec![PAVED; m * m];
        }
        terrain.set_heights(height);
        terrain
    }

    /// A ridge or valley along either of the cells' diagonals lies along the triangles'
    /// edges: its crest is at its height all along, not cut by triangles zigzagging across.
    #[test]
    fn a_ridge_along_either_diagonal_is_an_edge() {
        for along_ad in [true, false] {
            for sign in [1.0, -1.0] {
                let across = |x: f32, z: f32| if along_ad { x - z } else { x + z };
                let terrain = full_detail(|x, z| 50.0 - sign * 0.4 * across(x, z).abs());
                for k in 0..300 {
                    let t = k as f32 * 1.37 - 205.0;
                    let p = if along_ad {
                        Vec2::new(t, t)
                    } else {
                        Vec2::new(t, -t)
                    };
                    let (y, _) = terrain.land(p.x, p.y);
                    assert!(
                        (y - 50.0).abs() < 1e-3,
                        "a–d {along_ad}, {sign}: {y} at {p}"
                    );
                    assert!((terrain.drawn_land(p.x, p.y) - 50.0).abs() < 1e-3);
                }
            }
        }
    }

    #[test]
    fn physics_matches_coarse_render_triangles() {
        let terrain = Terrain::baked();
        let per_side = terrain.chunks_x();
        let mut coarse_chunks = 0;
        for chunk in terrain.chunks.iter().filter(|c| c.step > 1) {
            let index = chunk.index;
            coarse_chunks += 1;
            let s = chunk.step;
            let (ix, iz) = (
                (index % per_side) * terrain.chunk_cells,
                (index / per_side) * terrain.chunk_cells,
            );
            let (a, b) = (terrain.vertex(ix, iz), terrain.vertex(ix + s, iz));
            let (c, d) = (terrain.vertex(ix, iz + s), terrain.vertex(ix + s, iz + s));
            // Points inside each rendered coarse triangle lie on its plane.
            for tri in [[a, d, b], [a, c, d]] {
                let p = (tri[0] + tri[1] * 2.0 + tri[2] * 3.0) / 6.0;
                let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
                let plane_y = tri[0].y
                    - (normal.x * (p.x - tri[0].x) + normal.z * (p.z - tri[0].z)) / normal.y;
                assert!((terrain.land(p.x, p.z).0 - plane_y).abs() < 1e-3);
            }
        }
        assert!(coarse_chunks > 0);
    }

    /// `tiny_file`'s content (inflated) with one of everything a map holds besides: a
    /// bump on the road, a stop line, a zebra, a house, a fence, a corner and a garden's tree.
    fn tiny_map_with_everything() -> Vec<u8> {
        let mut out = miniz_oxide::inflate::decompress_to_vec_zlib(&Terrain::tiny_file(0)).unwrap();
        // No features, junction lines, zebras, buildings, fences, corners, plants or lakes.
        out.truncate(out.len() - 32);
        let floats = |out: &mut Vec<u8>, floats: &[f32]| {
            for f in floats {
                out.extend_from_slice(&f.to_le_bytes());
            }
        };
        let u32s = |out: &mut Vec<u8>, n: u32| out.extend_from_slice(&n.to_le_bytes());
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        out.push(1);
        floats(&mut out, &[50.0, 1.0, 4.0, 0.08]);
        // A stop line 60 m along the road.
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        out.push(1);
        floats(&mut out, &[60.0]);
        // A zebra 80 m along it.
        u32s(&mut out, 1);
        u32s(&mut out, 0);
        floats(&mut out, &[80.0]);
        u32s(&mut out, 1);
        floats(&mut out, &[2.0]);
        u32s(&mut out, 4);
        floats(&mut out, &[20.0, 20.0, 30.0, 20.0, 30.0, 30.0, 20.0, 30.0]);
        out.push(0);
        // Its id, a house, gabled, a red roof, untagged walls, facing the road, old.
        out.extend_from_slice(&77u64.to_le_bytes());
        out.extend_from_slice(&[0, 2, 1, 170, 50, 40, 0, 0, 0, 0]);
        floats(&mut out, &[-1.0, 0.0]);
        out.push(1);
        u32s(&mut out, 1);
        out.push(0);
        floats(&mut out, &[1.2]);
        u32s(&mut out, 2);
        floats(&mut out, &[-20.0, -50.0, -20.0, 50.0]);
        u32s(&mut out, 1);
        out.push(0);
        u32s(&mut out, 3);
        floats(&mut out, &[3.0, 40.0, 0.0, 8.0, 40.0, 0.0, 3.0, 45.0, 0.0]);
        // A small tree in a garden.
        u32s(&mut out, 1);
        out.push(1);
        floats(&mut out, &[10.0, 10.0, 4.0]);
        // No lakes (they need a chunk at full detail).
        u32s(&mut out, 0);
        out
    }

    /// Reads a map's content as the game reads a server's: the file, the houses and trees
    /// to hit, the road network.
    fn read_as_a_server_map(content: &[u8]) -> Result<(), String> {
        let file = miniz_oxide::deflate::compress_to_vec_zlib(content, 1);
        let mut terrain = Terrain::parse(&file)?;
        terrain.obstacles = crate::obstacles::build(&terrain);
        crate::traffic::network::Network::new(&terrain);
        crate::markings::Markings::new(&terrain);
        Ok(())
    }

    /// A map file that isn't whole, isn't a map, or is damaged anywhere (a server may send
    /// anything with its fingerprint) is an error saying why, never a panic.
    #[test]
    fn a_damaged_map_file_is_an_error() {
        let file = Terrain::tiny_file(0);
        for length in 0..file.len() {
            assert!(Terrain::parse(&file[..length]).is_err(), "cut at {length}");
        }
        let mut seed = 1u32;
        let garbage: Vec<u8> = (0..file.len())
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            })
            .collect();
        assert!(Terrain::parse(&garbage).is_err());
        // Inflating, but cut short or damaged in every byte in turn.
        let content = tiny_map_with_everything();
        read_as_a_server_map(&content).unwrap();
        let mut panics = Vec::new();
        let mut errors = std::collections::BTreeSet::new();
        let mut tries: Vec<Vec<u8>> = (0..content.len()).map(|n| content[..n].to_vec()).collect();
        for i in 0..content.len() {
            let byte = content[i];
            for value in [
                0,
                1,
                2,
                0x7f,
                0x80,
                0xff,
                byte ^ 1,
                byte ^ 0x10,
                byte ^ 0x40,
            ] {
                let mut damaged = content.clone();
                damaged[i] = value;
                tries.push(damaged);
            }
        }
        for (k, content) in tries.iter().enumerate() {
            match std::panic::catch_unwind(|| read_as_a_server_map(content)) {
                Ok(Ok(())) => {}
                Ok(Err(why)) => {
                    errors.insert(
                        why.split_once(" (")
                            .map_or(why.clone(), |(why, _)| why.into()),
                    );
                }
                Err(_) => panics.push(k),
            }
        }
        assert!(panics.is_empty(), "{} panicked: {panics:?}", panics.len());
        for why in ["the file ends too soon", "no road is of kind 128"] {
            assert!(errors.contains(why), "{errors:?}");
        }
    }

    /// The land's creases and breakovers (about 20 s): per kind of land, the creases (the
    /// angle between the normals of the triangles either side of an edge) over 5°, 10°,
    /// 15° and 20° per km², and near roads the breakover over a wheelbase (2.5 m: the
    /// change in slope between its 1.25 m halves) along the grid (0°, 90°) and across it
    /// (45° along the cells' a–d diagonals, 135° across them). Ground within 1.5 m of a
    /// road's edge (the road's own surface, its cut edge) isn't counted.
    #[test]
    #[ignore]
    fn land_creases() {
        let terrain = Terrain::baked();
        let (nx, nz, cell) = (terrain.cells_x, terrain.cells_z, terrain.cell);
        let half = -terrain.bounds().0;
        // Per cell: how far its middle is from the nearest road for cars' edge (up to
        // `NEAR` + 1) and from any road's on the ground (up to `CLEAR` + 1).
        const NEAR: f32 = 20.0;
        const CLEAR: f32 = 1.5;
        let mut to_car = vec![f32::INFINITY; nx * nz];
        let mut to_any = vec![f32::INFINITY; nx * nz];
        for road in terrain
            .roads
            .iter()
            .filter(|r| !r.bridge && r.kind != RoadKind::Water)
        {
            let reach = road.widest() / 2.0 + if road.for_cars() { NEAR } else { CLEAR } + 1.0;
            for (i, pair) in road.points.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let (lo, hi) = (a.min(b) - reach, a.max(b) + reach);
                let index =
                    |v: f32, h: f32, n: usize| ((v + h) / cell).clamp(0.0, n as f32 - 1.0) as usize;
                let length = a.distance(b).max(1e-6);
                for iz in index(lo.y, half.y, nz)..=index(hi.y, half.y, nz) {
                    for ix in index(lo.x, half.x, nx)..=index(hi.x, half.x, nx) {
                        let p = (Vec2::new(ix as f32, iz as f32) + 0.5) * cell - half;
                        let t = ((p - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
                        let off = a.lerp(b, t).distance(p)
                            - road.width_at(road.along[i] + t * length) / 2.0;
                        let k = iz * nx + ix;
                        to_any[k] = to_any[k].min(off);
                        if road.for_cars() {
                            to_car[k] = to_car[k].min(off);
                        }
                    }
                }
            }
        }
        let cell_of = |p: Vec2| {
            let g = (p + half) / cell;
            (g.x >= 0.0 && g.y >= 0.0 && g.x < nx as f32 && g.y < nz as f32)
                .then(|| g.y as usize * nx + g.x as usize)
        };
        // 0: full detail near roads for cars, 1: other full detail, 2: coarse; None: by a
        // road (not counted).
        let kind = |k: usize| {
            let (ix, iz) = (k % nx, k / nx);
            let chunk = (iz / terrain.chunk_cells) * terrain.chunks_x() + ix / terrain.chunk_cells;
            if to_any[k] < CLEAR {
                None
            } else if terrain.chunk_step(chunk) > 1 {
                Some(2)
            } else if to_car[k] < NEAR {
                Some(0)
            } else {
                Some(1)
            }
        };
        let kinds: Vec<Option<usize>> = (0..nx * nz).map(kind).collect();
        let normal = |p: Vec2| terrain.land(p.x, p.y).1;
        let angle = |a: Vec3, b: Vec3| a.dot(b).clamp(-1.0, 1.0).acos().to_degrees();
        const OVER: [f32; 4] = [5.0, 10.0, 15.0, 20.0];
        let mut creases = [[0u64; 4]; 3];
        let mut cells = [0u64; 3];
        let e = 0.01 * cell;
        for iz in 0..nz {
            for ix in 0..nx {
                let k = iz * nx + ix;
                let Some(kind) = kinds[k] else { continue };
                cells[kind] += 1;
                let o = Vec2::new(ix as f32, iz as f32) * cell - half;
                let at = |x: f32, z: f32| o + Vec2::new(x, z) * cell;
                // Its own diagonal (whichever it is), its low-z and low-x sides.
                let mut pairs = vec![(at(0.25, 0.5), at(0.75, 0.5))];
                if iz > 0 && kinds[k - nx].is_some() {
                    pairs.push((at(0.5, 0.0) + Vec2::Y * e, at(0.5, 0.0) - Vec2::Y * e));
                }
                if ix > 0 && kinds[k - 1].is_some() {
                    pairs.push((at(0.0, 0.5) + Vec2::X * e, at(0.0, 0.5) - Vec2::X * e));
                }
                for (p, q) in pairs {
                    let a = angle(normal(p), normal(q));
                    for (n, over) in OVER.iter().enumerate() {
                        if a > *over {
                            creases[kind][n] += 1;
                        }
                    }
                }
            }
        }
        println!("creases per km² (cells within {CLEAR} m of a road's edge left out)");
        println!(
            "{:<30} {:>9} {:>8} {:>8} {:>8} {:>8}",
            "", "km²", ">5°", ">10°", ">15°", ">20°"
        );
        for (kind, name) in [
            "full detail, ≤ 20 m of a road",
            "full detail, farther",
            "coarse (8 m)",
        ]
        .iter()
        .enumerate()
        {
            let km2 = cells[kind] as f64 * (cell as f64).powi(2) / 1e6;
            let per = creases[kind].map(|c| c as f64 / km2);
            println!(
                "{name:<30} {km2:>9.2} {:>8.0} {:>8.0} {:>8.0} {:>8.0}",
                per[0], per[1], per[2], per[3]
            );
        }
        // Breakovers near roads: four starts per cell, hashed within it, each way.
        let hash = |k: u64| {
            let mut h = k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            h ^= h >> 29;
            h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
            (
                (h >> 40) as f32 / (1u64 << 24) as f32,
                ((h >> 16) & 0xff_ffff) as f32 / (1u64 << 24) as f32,
            )
        };
        let ways = [0.0f32, 45.0, 90.0, 135.0];
        let mut histograms = vec![vec![0u64; 901]; ways.len()];
        for k in (0..nx * nz).filter(|&k| kinds[k] == Some(0)) {
            let o = Vec2::new((k % nx) as f32, (k / nx) as f32) * cell - half;
            for s in 0..4u64 {
                let (u, v) = hash(k as u64 * 4 + s);
                let p = o + Vec2::new(u, v) * cell;
                for (w, way) in ways.iter().enumerate() {
                    let d = Vec2::from_angle(way.to_radians());
                    let ps = [p, p + d * 1.25, p + d * 2.5];
                    if ps
                        .iter()
                        .any(|&q| cell_of(q).is_none_or(|c| kinds[c] != Some(0)))
                    {
                        continue;
                    }
                    let h = ps.map(|q| terrain.land(q.x, q.y).0);
                    let slope = |a: f32, b: f32| ((b - a) / 1.25).atan().to_degrees();
                    let change = (slope(h[1], h[2]) - slope(h[0], h[1])).abs();
                    histograms[w][((change * 10.0) as usize).min(900)] += 1;
                }
            }
        }
        println!("breakover over 2.5 m near roads (degrees; share of samples over 5°, 10°, 15°)");
        println!(
            "{:<6} {:>9} {:>6} {:>6} {:>7} {:>6} {:>8} {:>8} {:>8}",
            "way", "samples", "p99", "p99.9", "p99.99", "max", ">5°", ">10°", ">15°"
        );
        for (w, way) in ways.iter().enumerate() {
            let histogram = &histograms[w];
            let total: u64 = histogram.iter().sum();
            let quantile = |q: f64| {
                let mut seen = 0;
                for (bin, &n) in histogram.iter().enumerate() {
                    seen += n;
                    if seen as f64 >= q * total as f64 {
                        return bin as f32 / 10.0;
                    }
                }
                90.0
            };
            let over = |deg: usize| histogram[deg * 10..].iter().sum::<u64>() as f64 / total as f64;
            let max = histogram.iter().rposition(|&n| n > 0).unwrap_or(0) as f32 / 10.0;
            println!(
                "{:<6} {total:>9} {:>6.1} {:>6.1} {:>7.1} {max:>6.1} {:>7.3}% {:>7.3}% {:>7.4}%",
                format!("{way}°"),
                quantile(0.99),
                quantile(0.999),
                quantile(0.9999),
                over(5) * 100.0,
                over(10) * 100.0,
                over(15) * 100.0,
            );
        }
    }
}
