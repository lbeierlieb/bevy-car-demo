//! Real-world terrain baked by `tools/bake`: a heightfield rendered flat-shaded and queried
//! analytically (the physics sees exactly the triangles that are drawn, but right beside
//! the roads, where the ground is cut to meet their edges: `cut`), and roads with their
//! own heights on it (`Terrain::ground`), drawn as ribbons on that same surface. Meshes
//! are built per chunk, on demand (see `scenery`).

use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

use crate::buildings::{
    Age, BuildingKind, Premises, PremisesKind, RoofShape, RoofTone, SurveyRoof,
};
use crate::fences::{Fence, FenceKind};
use crate::physics::collision::Obstacles;
use crate::physics::surface::Surface;
use crate::relief::{Feature, Waves};

mod bridges;
mod corners;
mod cut;
mod detail;
pub mod drives;
pub mod edge;
pub mod edging;
mod file;
mod fixtures;
pub mod format;
pub mod grid;
#[cfg(test)]
mod ground_before;
pub(crate) mod growth;
pub mod lots;
#[cfg(test)]
mod mask_tests;
#[cfg(test)]
pub(crate) mod memory;
mod mesh;
pub mod patches;
mod rails;
mod ribbons;
mod road;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod smooth_tests;
mod spots;
pub mod stream;
#[cfg(test)]
mod tests;
mod village;
pub mod water;
mod ways;
#[cfg(test)]
mod yard_tests;

pub use bridges::{DECK_DEPTH, PARAPET_HEIGHT, PARAPET_WIDTH, PIER_SPAN, PIER_THICKNESS, Pier};
pub use corners::Corner;
pub use drives::{Drive, DriveKind};
pub use file::fingerprint;
pub use lots::Lot;
pub use mesh::{FlatMesh, ground_color, hash};
pub use patches::Patch;
pub use rails::{LevelCrossing, RailLine, gather_crossings};
pub use ribbons::RoadRibbons;
pub(crate) use ribbons::{Strip, uncovered};
pub use road::{
    CycleLane, JunctionLine, Lane, LaneChange, Lanes, Lie, MOST_LANES, Road, RoadClass, RoadKind,
    Signals, Zebra, turn,
};
pub use spots::Spawn;
pub use stream::List;
pub use water::{Water, WaterMesh};

use bridges::bridge_segment;
use format::class::{MEADOW, PAVED};
pub(crate) use mesh::STEEP;
use mesh::land_surface;
use ribbons::{RoadGrid, bounds, smoothstep};
use road::{find_meetings, join_ends, outranks};

/// Gerach (96161, Bavaria) and the country round it: the chunks of `map/gerach.chunks`,
/// about 114 km², as a path from the repo's root (the server and the editors read it at
/// startup; the game has no map of its own, it streams the server's).
pub const TERRAIN_FILE: &str = "assets/gerach.terrain";
/// The same built into the tests (`Terrain::baked`).
#[cfg(test)]
const BAKED: &[u8] = include_bytes!("../assets/gerach.terrain");
/// Where Gerach (the repo's map) is and where its data comes from (the central menu says it).
pub const ABOUT_GERACH: &str = "Map: Gerach to Rattelsdorf and Baunach, Bavaria. Map data © \
     OpenStreetMap contributors (ODbL). Elevation: DGM1 © Bayerische Vermessungsverwaltung \
     (CC BY 4.0).";
/// The same for a map baked in Saxony (the bake takes GeoSN's lidar there): GeoSN's licence
/// asks to say the heights were changed.
pub const ABOUT_SAXONY: &str = "Map: Saxony. Map data © OpenStreetMap contributors \
     (ODbL). Elevation: DGM1, Quelle: GeoSN, dl-de/by-2-0 (heights changed).";
/// Gerach's centre (latitude, longitude), as it was baked.
pub const GERACH_CENTER: (f64, f64) = (50.0118569, 10.8455963);
/// The map's edge (see "The map's edge" in `src/editor/CLAUDE.md`): barricades close
/// every road for cars where it crosses the line this far in from the edge (m;
/// `Terrain::edge_barricades`), and a car whose middle is past the line this far in is
/// rescued (`Terrain::inside`).
pub const EDGE_BARRICADES: f32 = format::edge::BARRICADES as f32;
pub const EDGE_RESCUE: f32 = 20.0;
/// A car is set down on the road (R, the rescue past the edge, spawns)
/// at least this far inside the barricades (m), never on the stub beyond them.
pub const SET_DOWN_IN: f32 = 10.0;
/// Maximum spacing of road ribbon vertices, along and across the road.
const DRAPE_STEP: f32 = 1.0;
/// Cell size of the grid of road segments, for looking up the surface (m).
const ROAD_CELL: f32 = 4.0;
/// A corner's spokes are divided about this finely (m), its surface following the roads'
/// where it meets them (see `Terrain::settle_corners`).
const CORNER_LATTICE: f32 = 1.5;
/// Where roads overlap (junctions), the surface blends them, each by how far inside its
/// edge the point is and its share there (`Road::lies`: small at a road's ends, and next to
/// nothing where it comes to a through road). Roads meeting at a junction also blend into
/// each other out to this far beyond their edges (m): where two roads leaving a junction at different grades part, their edges
/// meet at one height instead of a step, and the surface warps between them over this.
const JOIN_REACH: f32 = 2.0;
/// What `Terrain::ground` passes a road's segment over by, beyond what its reckoning
/// would (m): far more than that reckoning's rounding, a few of the coordinates' last
/// bits (half a millimetre at 4 km), so a segment passed over is one it would pass over.
const SURE: f32 = 0.05;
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
const KERB_COLOR: [f32; 4] = [0.33, 0.326, 0.317, 1.0];

/// A road's segment reaching furthest over a point among its road's (`ground_and_roads`),
/// and its reckoning there.
#[derive(Clone, Copy, Default)]
struct Reach {
    road: usize,
    /// How far inside the road's edge the point is (m).
    margin: f32,
    /// The segment (from point `segment` to the next), its length and direction, and the
    /// point's nearest place on it: the share along it, how far off it, and how far
    /// along the road.
    segment: usize,
    t: f32,
    length: f32,
    along: Vec2,
    off: f32,
    s: f32,
}

/// What a lookup gathers from the roads and corners near its point: per road covering it
/// or within `JOIN_REACH` of it, the segment it reaches furthest over the point with
/// (`Reach`; of two alike, the first), whether a waterway covers it, the highest raised
/// strip (sidewalk) covering it (height, slope, kind), and the first corner it's in.
#[derive(Default)]
struct Gathered {
    reach: [Reach; 12],
    count: usize,
    water: bool,
    raised: Option<(f32, Vec2, RoadKind)>,
    corner: Option<Ground>,
}

/// The roads' segments and the corners that can be under any point of a box, for many
/// lookups there (`Terrain::ground_near`; a wheel's over a chassis step). A lookup in the
/// box finds with them what it finds through the road grid's cell of its point, to the
/// bit: that cell's entries are among them, in the same order (by road, then segment),
/// and the others reach too short to count there.
#[derive(Clone, Debug, Default)]
pub struct GroundNear {
    #[cfg(test)]
    lo: Vec2,
    #[cfg(test)]
    hi: Vec2,
    /// Per road (ascending): it, and its segments' run in `segments`.
    roads: Vec<(u32, std::ops::Range<usize>)>,
    /// Per segment (ascending by road and point): its first point's number, its ends, and
    /// its length and direction as a lookup reckons them.
    segments: Vec<(usize, Vec2, Vec2, f32, Vec2)>,
    /// The corners (as numbered in the road grid: after the roads; ascending).
    corners: Vec<u32>,
    /// The grid's entries in the box as `Terrain::ground_near` sorts them (kept for the
    /// next filling, so a `GroundNear` refilled allocates nothing once grown).
    entries: Vec<(u32, u32)>,
}

#[cfg(test)]
impl GroundNear {
    /// Whether (x, z) is in its box.
    fn holds(&self, x: f32, z: f32) -> bool {
        (self.lo.x..=self.hi.x).contains(&x) && (self.lo.y..=self.hi.y).contains(&z)
    }
}

/// A segment's length and direction as a lookup reckons them.
#[inline]
fn segment_shape(a: Vec2, b: Vec2) -> (f32, Vec2) {
    let length = a.distance(b).max(1e-6);
    (length, (b - a) / length)
}

impl Gathered {
    /// Gathers road `r`'s segments `ks` at `p` (`segment`: each one's first point's
    /// number and its ends; `shape`: its length and direction, wanted only for those not
    /// passed over).
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn road(
        &mut self,
        p: Vec2,
        r: usize,
        road: &Road,
        ks: std::ops::Range<usize>,
        segment: impl Fn(usize) -> (usize, Vec2, Vec2),
        shape: impl Fn(usize) -> (f32, Vec2),
    ) {
        // A segment is passed over at once where its box is too far from the point for
        // the reckoning below to keep it: beyond its road's reach (its edge, or
        // `JOIN_REACH` past it for a road meeting others: only those count from beyond
        // their edges), or (a road on the ground or a bridge) no further over the point
        // than a segment of its road found before. That reckoning is most of a lookup's
        // time; it would pass these over too, so the answers are the same to the bit
        // (`SURE` covers its rounding).
        let gap = |k: usize| {
            let (_, a, b) = segment(k);
            let gap = (a.min(b) - p).max(p - a.max(b)).max(Vec2::ZERO);
            gap.length_squared()
        };
        let (most, out) = road_reach(road);
        // A road's segments nearest box first, so the others are passed over against it
        // (the sidewalks' and waterways' in order: they aren't).
        let layered = road.raised || road.kind == RoadKind::Water;
        let nearest = if layered {
            ks.start
        } else {
            let nearest = (ks.clone().map(|k| (k, gap(k))))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((ks.start, f32::INFINITY));
            if nearest.1 > out * out {
                return;
            }
            nearest.0
        };
        let others = ks.clone().filter(move |&k| k != nearest);
        for k in std::iter::once(nearest).chain(others) {
            let gap = gap(k);
            if gap > out * out {
                continue;
            }
            if !layered
                && let Some(found) = self.reach[..self.count].iter().find(|c| c.road == r)
                && most > found.margin
                && gap >= (most - found.margin) * (most - found.margin)
            {
                continue;
            }
            let (i, a, b) = segment(k);
            let (length, along) = shape(k);
            let t = ((p - a).dot(along) / length).clamp(0.0, 1.0);
            let off = a.lerp(b, t).distance(p);
            let s = road.along[i] + t * length;
            let half = road.width_at(s) / 2.0;
            let margin = half - off;
            if margin <= -JOIN_REACH || (margin < 0.0 && road.meets.is_empty()) {
                continue;
            }
            if road.kind == RoadKind::Water {
                self.water |= margin >= 0.0;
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
                        let into = half + right;
                        if into < KERB_BEVEL {
                            height -= KERB_BEVEL - into;
                            slope += along.perp();
                        }
                    }
                    if self.raised.is_none_or(|(h, _, _)| height > h) {
                        self.raised = Some((height, slope, road.kind));
                    }
                }
                continue;
            }
            let found = Reach {
                road: r,
                margin,
                segment: i,
                t,
                length,
                along,
                off,
                s,
            };
            let count = self.count;
            match self.reach[..count].iter_mut().find(|c| c.road == r) {
                Some(entry)
                    if entry.margin > margin || (entry.margin == margin && entry.segment < i) => {}
                Some(entry) => *entry = found,
                None if count < 12 => {
                    self.reach[count] = found;
                    self.count += 1;
                }
                None => {}
            }
        }
    }

    /// Takes corner `c` if the point `p` is in it and none was found before.
    #[inline]
    fn corner(&mut self, c: &Corner, p: Vec2) {
        if self.corner.is_none() {
            self.corner = c.at(p).map(|(height, normal)| Ground {
                height,
                normal,
                surface: c.kind.surface(),
            });
        }
    }
}

/// How far a road's segment's box may be from a point and still count there (squared:
/// `out`²; m): half the road's most width and `SURE` (`most`), and `JOIN_REACH` more for
/// a road meeting others.
#[inline]
fn road_reach(road: &Road) -> (f32, f32) {
    let most = road.half_width_most() + SURE;
    let out = if road.meets.is_empty() {
        most
    } else {
        most + JOIN_REACH
    };
    (most, out)
}

#[cfg(test)]
thread_local! {
    /// Whether lookups among a `GroundNear`'s are checked against the road grid's.
    static CHECK_NEAR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// In the tests, a lookup among `near`'s is in its box (unless the box or the point isn't
/// a place at all: a car whose simulation blew up, which the server puts back), and (while
/// `Terrain::checking_near`) the same to the bit as the road grid's (`full`).
#[cfg(test)]
fn check_near<T: PartialEq + std::fmt::Debug>(
    near: &GroundNear,
    x: f32,
    z: f32,
    got: impl FnOnce() -> T,
    full: impl FnOnce() -> T,
) {
    let place = x.is_finite() && z.is_finite() && near.lo.is_finite() && near.hi.is_finite();
    assert!(near.holds(x, z) || !place, "({x}, {z}) outside {near:?}");
    if CHECK_NEAR.get() {
        assert_eq!(got(), full(), "at ({x}, {z})");
    }
}

/// A `Ground`'s bits, for comparing.
#[cfg(test)]
fn ground_bits(g: &Ground) -> (u32, [u32; 3], Surface) {
    (
        g.height.to_bits(),
        g.normal.to_array().map(f32::to_bits),
        g.surface,
    )
}

#[cfg(test)]
thread_local! {
    /// The ground lookups made on this thread while `Terrain::lookups_in` records them.
    static LOOKUPS: std::cell::RefCell<Option<Vec<(Vec3, bool, bool)>>> =
        const { std::cell::RefCell::new(None) };
}

pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        // The server and the editors put their map in first; the game starts on none (it
        // streams the server's, `net::map_stream`).
        if !app.world().contains_resource::<Terrain>() {
            app.insert_resource(Terrain::empty());
        }
        app.init_resource::<Spawn>();
    }
}

/// The ground somewhere: its height, upward normal, and what it is.
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    pub height: f32,
    pub normal: Vec3,
    pub surface: Surface,
}

/// The map. Its lists are shared by its clones (`Shared` and `Arc`s): a clone is cheap (the
/// tests clone Gerach a lot, the scenery's builds hold one).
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
    /// `Layout::table` finds a chunk's. Shared by clones (`chunks_mut` copies the list for
    /// one that changes it, `Arc::make_mut` a chunk), so a clone is cheap (the scenery's
    /// builds hold one), and so is a streamed map's list put together again (each chunk
    /// its group's).
    chunks: std::sync::Arc<Vec<std::sync::Arc<Chunk>>>,
    /// Height above sea level of the map's y = 0 (its lowest point).
    pub base: f32,
    /// Where the map is on Earth: its centre and the UTM zone its x and z are aligned
    /// with (`None` for the test grounds).
    pub frame: Option<crate::osm::Frame>,
    pub roads: Shared<Road>,
    /// The insides of turns between roads leaving a junction, curbed.
    pub corners: Shared<Corner>,
    /// The parking lots (`lots.rs`), and which reach into each chunk.
    pub lots: Shared<Lot>,
    lot_grid: lots::LotGrid,
    /// The driveways and the paths to the doors (`drives.rs`), and which reach into each
    /// chunk.
    pub drives: Shared<Drive>,
    drive_grid: lots::LotGrid,
    /// The sport pitches, running tracks and cemeteries' paths (`patches.rs`), and which
    /// reach into each chunk.
    pub patches: Shared<Patch>,
    patch_grid: lots::LotGrid,
    /// The gates in the front fences (before the doors).
    pub gates: Shared<Vec2>,
    /// The things in the gardens (`crate::things`).
    pub things: Shared<crate::things::Thing>,
    /// The street lanterns along the village roads (`crate::lanterns`).
    pub lanterns: Shared<crate::lanterns::Lantern>,
    /// The power lines' supports and spans (`crate::things::power`; the supports on the
    /// map are in `things` too).
    pub power: std::sync::Arc<crate::things::power::Lines>,
    /// What stands on the place-name signs (`crate::things::signs`, by their place).
    pub boards: Shared<crate::things::signs::Board>,
    /// The railway lines trains run on (`rails.rs`, `crate::rail`).
    pub rail_lines: Shared<RailLine>,
    /// The bushes and small trees of the front gardens.
    pub plants: Shared<Plant>,
    /// Stop and give-way lines across the roads.
    pub junction_lines: Shared<JunctionLine>,
    /// Traffic signals on the roads.
    pub signals: Shared<Signals>,
    /// The zebra crossings (painted only: traffic doesn't stop for them).
    pub zebras: Shared<Zebra>,
    /// Per chunk, its lake's levels if a lake reaches into it (see `water`).
    /// Shared by clones as `chunks` are.
    lakes: std::sync::Arc<Vec<Option<std::sync::Arc<water::LakeChunk>>>>,
    /// The road segments and corners near each cell, for `surface`.
    /// Shared by clones (it never changes once built; a map made anew builds its own).
    road_grid: std::sync::Arc<RoadGrid>,
    pub buildings: Shared<Building>,
    /// The buildings' real shapes from the survey (`Building::shape`).
    /// Shared by clones.
    pub shapes: std::sync::Arc<Vec<Shape>>,
    /// Fences, walls, hedges and guard rails.
    pub fences: Shared<Fence>,
    /// Houses and tree trunks as boxes, for collisions (filled in at startup, see
    /// `obstacles.rs`; empty in tests unless built).
    pub obstacles: Obstacles,
    /// A hash of the baked file it was read from (0 for the test grounds): players on a
    /// server must all drive the same map.
    pub fingerprint: u64,
    /// For a map streamed in groups of chunks (`stream`): which are here and what each
    /// brought. `None` for a whole map (every chunk here).
    stream: Option<std::sync::Arc<stream::Streamed>>,
}

/// The height a query answers on a chunk of the map that isn't here (a streamed map's,
/// `stream`): far below any ground, so nothing rests on it. Ask `Terrain::resident` (or
/// watch with `watch_missing`) before trusting an answer near the resident chunks' edge.
pub const MISSING: f32 = -1.0e4;

thread_local! {
    /// Whether a query on this thread touched a chunk that isn't here (`watch_missing`).
    static MISSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Notes that a query needed a chunk that isn't here.
#[cold]
fn note_missing() {
    MISSED.with(|m| m.set(true));
}

/// Runs `f` (terrain queries on this thread) and says whether any of them needed a chunk
/// of the map that isn't here (a streamed map's, `stream`): then what it found may differ
/// from the whole map's. Never on a whole map.
pub fn watch_missing<R>(f: impl FnOnce() -> R) -> (R, bool) {
    let before = MISSED.with(|m| m.replace(false));
    let value = f();
    let missed = MISSED.with(|m| m.replace(before));
    if missed {
        note_missing();
    }
    (value, missed)
}

/// A list shared by clones (a clone copies a pointer), read as a `Vec`; changing it
/// (`DerefMut`) copies it first if a clone shares it, so clones never see each other's
/// changes.
pub struct Shared<T>(std::sync::Arc<Vec<T>>);

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Default for Shared<T> {
    fn default() -> Self {
        Self(Default::default())
    }
}

impl<T> std::ops::Deref for Shared<T> {
    type Target = Vec<T>;

    fn deref(&self) -> &Vec<T> {
        &self.0
    }
}

impl<T: Clone> std::ops::DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        std::sync::Arc::make_mut(&mut self.0)
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<T: PartialEq> PartialEq<Vec<T>> for Shared<T> {
    fn eq(&self, other: &Vec<T>) -> bool {
        *self.0 == *other
    }
}

impl<T> From<Vec<T>> for Shared<T> {
    fn from(list: Vec<T>) -> Self {
        Self(list.into())
    }
}

impl<T> FromIterator<T> for Shared<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        Self(std::sync::Arc::new(items.into_iter().collect()))
    }
}

impl<'a, T> IntoIterator for &'a Shared<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<'a, T: Clone> IntoIterator for &'a mut Shared<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        std::sync::Arc::make_mut(&mut self.0).iter_mut()
    }
}

#[derive(Clone)]
struct Chunk {
    /// Its index in the rectangle (row-major in z).
    index: usize,
    /// Resolution as a step in grid cells (1 is full detail).
    step: usize,
    /// Land use class per cell at that resolution, row-major in z (classes as in `tools/bake`).
    classes: Vec<u8>,
    /// Heights at its full-detail grid vertices (`Heights`; read with `height`).
    heights: Heights,
    /// Per full-detail cell (row-major in z), one bit: split along its b–c diagonal rather
    /// than a–d (`split_bc`; empty for coarse chunks: always a–d). Every user of the
    /// grid's triangles asks `splits_bc`, so the physics drives on what is drawn.
    splits: Vec<u64>,
    /// Per cell at its resolution (as `classes`), the aerial photo's tint over its class's
    /// colour: brightness and greenness (`format::tint`; empty for a map without).
    tint: Vec<[i8; 2]>,
    /// Per cell at its resolution, which way the land is worked (`ways`; empty where none is),
    /// on a streamed map; any map's is read with `Terrain::ways`.
    ways: Vec<u8>,
    /// The villages' ground at half a metre (`format::village`: its cells packed two a
    /// byte; empty where it has none).
    village: Vec<u8>,
    /// The lines of its borders where the parcel map is traced (by the cell).
    borders: Vec<village::Border>,
    /// The edgings on it.
    edgings: Vec<edging::Edging>,
}

impl Chunk {
    /// The height of its full-detail vertex (`lx`, `lz`), `n` cells a side.
    #[inline]
    fn height(&self, lx: usize, lz: usize, n: usize) -> f32 {
        self.heights.at(lx, lz, n, self.step)
    }

    /// Whether its cell (`lx`, `lz`) (in full-detail cells from its corner) is split b–c.
    fn splits_bc(&self, lx: usize, lz: usize, n: usize) -> bool {
        let k = lz * n + lx;
        self.splits
            .get(k / 64)
            .is_some_and(|w| w >> (k % 64) & 1 != 0)
    }
}

/// A chunk's heights at its full-detail grid vertices (`(n + 1)²` for `n` cells a side,
/// row-major in z; a coarse chunk's on its coarse triangles, `on_coarse_grid`). A vertex
/// on the side two chunks share has the same height in both (`Terrain::share_edges`).
/// Every height reads exactly as it would from a list of every vertex's `f32`.
#[derive(Clone)]
enum Heights {
    /// As the file has them: centimetres at the chunk's own vertices (`(n / step + 1)²`),
    /// the full-detail ones between on its coarse triangles; and its sides' vertices
    /// (`rim`) where `share_edges` gave them other heights (none if it gave none).
    Packed {
        cm: Vec<u16>,
        rim: Option<Box<[f32]>>,
    },
    /// Every vertex's (the tests' made-up terrains).
    Full(Vec<f32>),
}

impl Heights {
    /// Vertex (`lx`, `lz`)'s height in a chunk of `n` cells a side stored at `step`.
    #[inline]
    fn at(&self, lx: usize, lz: usize, n: usize, step: usize) -> f32 {
        match self {
            Self::Full(heights) => heights[lz * (n + 1) + lx],
            Self::Packed { cm, rim } => {
                if let Some(rim) = rim
                    && let Some(k) = rim_index(lx, lz, n)
                {
                    return rim[k];
                }
                packed(cm, lx, lz, n, step)
            }
        }
    }

    /// Gives vertex (`lx`, `lz`) the height `value`.
    fn set(&mut self, lx: usize, lz: usize, n: usize, step: usize, value: f32) {
        if let Self::Packed { cm, rim } = self {
            match rim_index(lx, lz, n) {
                Some(_)
                    if rim.is_none()
                        && packed(cm, lx, lz, n, step).to_bits() == value.to_bits() =>
                {
                    return;
                }
                Some(k) => {
                    let rim = rim.get_or_insert_with(|| {
                        (0..4 * n)
                            .map(|k| {
                                let (lx, lz) = rim_vertex(k, n);
                                packed(cm, lx, lz, n, step)
                            })
                            .collect()
                    });
                    rim[k] = value;
                    return;
                }
                None => {
                    self.full(n, step);
                }
            }
        }
        if let Self::Full(heights) = self {
            heights[lz * (n + 1) + lx] = value;
        }
    }

    /// Every vertex's height, to change any of them.
    fn full(&mut self, n: usize, step: usize) -> &mut Vec<f32> {
        if let Self::Packed { .. } = self {
            let all = (0..(n + 1) * (n + 1))
                .map(|v| self.at(v % (n + 1), v / (n + 1), n, step))
                .collect();
            *self = Self::Full(all);
        }
        match self {
            Self::Full(heights) => heights,
            Self::Packed { .. } => unreachable!("made full above"),
        }
    }

    /// The heap it holds (bytes).
    #[cfg(test)]
    fn memory(&self) -> usize {
        match self {
            Self::Full(heights) => heights.capacity() * 4,
            Self::Packed { cm, rim } => cm.capacity() * 2 + rim.as_ref().map_or(0, |r| r.len() * 4),
        }
    }
}

/// A packed chunk's vertex (`lx`, `lz`) from its centimetres (as `Heights::at` without the
/// sides' own heights).
#[inline]
fn packed(cm: &[u16], lx: usize, lz: usize, n: usize, step: usize) -> f32 {
    let height = metres;
    if step == 1 {
        height(cm[lz * (n + 1) + lx])
    } else {
        let m = n / step;
        on_coarse_grid(|i, j| height(cm[j * (m + 1) + i]), m, step, lx, lz)
    }
}

/// Centimetres in metres, exactly as `f32::from(cm) / 100.0` (the file's heights as they
/// were always read), but without a division: through `f64`, whose product is near
/// enough that rounding it to `f32` never lands otherwise (`metres_are_exact` tries every
/// value).
#[inline]
pub(super) fn metres(cm: u16) -> f32 {
    (f64::from(cm) * 0.01) as f32
}

/// A side's vertex (`lx`, `lz`)'s place in `Heights::Packed`'s `rim` (`4n` of them: the
/// first row, the last, then the first and last columns between), or `None` inside.
#[inline]
fn rim_index(lx: usize, lz: usize, n: usize) -> Option<usize> {
    if lz == 0 {
        Some(lx)
    } else if lz == n {
        Some(n + 1 + lx)
    } else if lx == 0 {
        Some(2 * (n + 1) + lz - 1)
    } else if lx == n {
        Some(2 * (n + 1) + n - 1 + lz - 1)
    } else {
        None
    }
}

/// The vertex at place `k` of `rim` (`rim_index` the other way).
fn rim_vertex(k: usize, n: usize) -> (usize, usize) {
    let row = n + 1;
    if k < row {
        (k, 0)
    } else if k < 2 * row {
        (k - row, n)
    } else if k < 2 * row + n - 1 {
        (0, k - 2 * row + 1)
    } else {
        (n, k - 2 * row - (n - 1) + 1)
    }
}

/// A chunk's place in `Layout::table` when it isn't here (a streamed map's).
const HERE_NOT: u32 = u32::MAX;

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

/// Where a map's edge is (`Terrain::outline`).
pub struct Outline(Layout);

impl Outline {
    /// `Terrain::within`.
    pub fn within(&self, p: Vec2, margin: f32) -> bool {
        self.0.distance_out(p) > margin
    }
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
    /// In a village's old core (near its church).
    pub core: bool,
    /// Its roof's tone in the aerial photo, if the map has it.
    pub tone: Option<RoofTone>,
    /// When it was built, if it's a home and the map tells.
    pub age: Option<Age>,
    /// Its roof as the survey has it, if it's drawn as its outline's fitted box (no `shape`)
    /// and the survey tells.
    pub survey: Option<SurveyRoof>,
    /// The share of its roof's sun side solar panels cover (0: none; `buildings.rs`).
    pub solar: f32,
    /// Its real shape (in `Terrain::shapes`), if the survey has one: drawn and solid as
    /// that instead of the fitted box (by the shape's own building; the others it stands
    /// for, pieces of the same outline or merged into it, draw nothing).
    pub shape: Option<u32>,
    /// What it is if it's a shop, a workshop or the like (a shape's: its parts').
    pub premises: Option<Premises>,
}

/// A building's real shape: the survey's buildings (LoD2) matched to it (the bake's
/// `shapes.rs`), each a part.
#[derive(Clone, Debug)]
pub struct Shape {
    /// The building whose looks it takes.
    pub building: usize,
    pub parts: Vec<ShapePart>,
}

/// One survey building: its footprint, its faces.
#[derive(Clone, Debug)]
pub struct ShapePart {
    /// The footprint's rings (filled even-odd).
    pub footprint: Vec<Vec<Vec2>>,
    /// The survey's ground over the reference (m): the faces' heights are over the mean of
    /// the ground at the first ring's points (the game's ground there, wherever the bake
    /// moved it).
    pub ground: f32,
    pub faces: Vec<ShapeFace>,
    /// What this part is (a home's barn or garage under one outline with it), its roof's
    /// tone, and the way its door or gate faces (unit; none: as the building's `front`,
    /// or a barn's without a gate).
    pub kind: BuildingKind,
    pub tone: Option<RoofTone>,
    pub way: Option<Vec2>,
    /// What it is if it's a shop, a workshop or the like.
    pub premises: Option<Premises>,
}

/// A planar wall or roof face: its points (x, height over the reference, z) going round
/// counter-clockwise seen from outside, and its triangles.
#[derive(Clone, Debug)]
pub struct ShapeFace {
    pub roof: bool,
    pub points: Vec<Vec3>,
    pub triangles: Vec<[u16; 3]>,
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
    /// Its crown's radius (m; 0: its kind's at its height): the survey's trees'.
    pub crown: f32,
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
    /// A narrow column of a conifer (a cemetery's thuja or cypress).
    Column = 5,
    /// A conifer (a spruce or pine) in the open country, as the forest's.
    Conifer = 6,
}

impl PlantKind {
    pub fn from_byte(byte: u8) -> Option<Self> {
        [
            Self::Bush,
            Self::GardenTree,
            Self::Broadleaf,
            Self::Fruit,
            Self::Bank,
            Self::Column,
            Self::Conifer,
        ]
        .get(usize::from(byte))
        .copied()
    }
}

impl Terrain {
    /// A copy of the map without its collision boxes (`obstacles`): for what's only drawn.
    pub fn without_obstacles(&self) -> Terrain {
        let mut clone = self.clone();
        clone.obstacles = Default::default();
        clone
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

    /// The chunks to change (the list copied first if a clone shares it; a chunk to
    /// change through `Arc::make_mut`).
    fn chunks_mut(&mut self) -> &mut Vec<std::sync::Arc<Chunk>> {
        std::sync::Arc::make_mut(&mut self.chunks)
    }

    /// Drops the aerial photo's tint (`Chunk::tint`), which only drawing the ground uses
    /// (`Chunk::cell_color`): the dedicated server's, which never draws, once the map is
    /// loaded. The fingerprint stays the file's; a map without its tint must never be
    /// split or written (the games draw the tint from the split files).
    pub fn drop_tint(&mut self) {
        if self.stream.is_some() {
            self.drop_groups_tint();
            return;
        }
        for chunk in self.chunks_mut() {
            std::sync::Arc::make_mut(chunk).tint = Vec::new();
        }
    }

    /// The map without the aerial photo's tint (the classes' own colours, for tests that
    /// tell what's drawn by its colour).
    #[cfg(test)]
    pub fn untinted(mut self) -> Self {
        self.drop_tint();
        self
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

    /// Where the map's edge is, by itself (small, unlike a clone of the map that others then
    /// change).
    pub fn outline(&self) -> Outline {
        Outline(self.layout.clone())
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

    /// Chunk `index`'s, or for a chunk that's out the nearest one's on the map; `None` if
    /// that isn't here (a streamed map's).
    #[inline]
    fn chunk(&self, index: usize) -> Option<&Chunk> {
        match self.layout.table[index] {
            HERE_NOT => None,
            slot => Some(&self.chunks[slot as usize]),
        }
    }

    /// Chunk `index`'s own, if it's on the map and here.
    #[inline]
    fn chunk_here(&self, index: usize) -> Option<&Chunk> {
        if self.layout.has_index(index) {
            self.chunk(index)
        } else {
            None
        }
    }

    /// Whether chunk `index` (of the rectangle) is on the map and here: always on a whole
    /// map, on a streamed one only while its group is (`stream`).
    pub fn chunk_resident(&self, index: usize) -> bool {
        self.chunk_here(index).is_some()
    }

    /// Whether the ground at (x, z) is here: the chunk it's drawn from (past the map's
    /// edge the nearest on it) is. Always on a whole map.
    pub fn resident(&self, x: f32, z: f32) -> bool {
        let index = self.chunk_at(Vec2::new(x, z));
        self.layout.table[index] != HERE_NOT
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
        // (A chunk on the map that isn't here is passed over: one beside it has the same
        // height on the side they share. If none here has it, it's `MISSING`.)
        let missing = std::cell::Cell::new(false);
        let at = |cx: usize, cz: usize| {
            let i = cz * w + cx;
            if !self.layout.has_index(i) {
                return None;
            }
            let chunk = self.chunk(i);
            missing.set(missing.get() || chunk.is_none());
            chunk.map(|chunk| chunk.height(ix - cx * n, iz - cz * n, n))
        };
        let (left, below) = (ix == cx * n && cx > 0, iz == cz * n && cz > 0);
        at(cx, cz)
            .or_else(|| left.then(|| at(cx - 1, cz)).flatten())
            .or_else(|| below.then(|| at(cx, cz - 1)).flatten())
            .or_else(|| (left && below).then(|| at(cx - 1, cz - 1)).flatten())
            .or_else(|| {
                missing.get().then(|| {
                    note_missing();
                    MISSING
                })
            })
    }

    /// The rectangle's full-detail vertex (`ix`, `iz`); one no chunk on the map has is
    /// the nearest chunk's nearest.
    fn vertex(&self, ix: usize, iz: usize) -> Vec3 {
        let height = self.covered(ix, iz).unwrap_or_else(|| {
            let (n, w) = (self.chunk_cells, self.chunks_x());
            let index = (iz / n).min(self.chunks_z() - 1) * w + (ix / n).min(w - 1);
            let Some(chunk) = self.chunk(index) else {
                note_missing();
                return MISSING;
            };
            let (x0, z0) = self.chunk_corner(chunk);
            let (lx, lz) = (ix.clamp(x0, x0 + n) - x0, iz.clamp(z0, z0 + n) - z0);
            chunk.height(lx, lz, n)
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
    /// the ground there is the edge triangles' planes. `None` if that chunk isn't here.
    #[inline]
    fn locate(&self, x: f32, z: f32) -> Option<(&Chunk, f32, f32)> {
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
        let Some(chunk) = self.chunk(index) else {
            note_missing();
            return None;
        };
        if chunk.index == index {
            return Some((chunk, gx, gz));
        }
        let (x0, z0) = self.chunk_corner(chunk);
        let (x0, z0, end) = (x0 as f32, z0 as f32, n as f32 - 1e-3);
        Some((chunk, gx.clamp(x0, x0 + end), gz.clamp(z0, z0 + end)))
    }

    /// The triangle of the rendered mesh that contains (x, z), wound counter-clockwise from
    /// above; `None` where the chunk isn't here.
    fn triangle(&self, x: f32, z: f32) -> Option<[Vec3; 3]> {
        let (chunk, gx, gz) = self.locate(x, z)?;
        let (ix, iz) = (gx as usize, gz as usize);
        let (n, lo) = (self.chunk_cells, self.layout.lo);
        let (x0, z0) = self.chunk_corner(chunk);
        let vertex = |ix: usize, iz: usize| {
            Vec3::new(
                ix as f32 * self.cell + lo.x,
                chunk.height(ix - x0, iz - z0, n),
                iz as f32 * self.cell + lo.y,
            )
        };
        let (a, b) = (vertex(ix, iz), vertex(ix + 1, iz));
        let (c, d) = (vertex(ix, iz + 1), vertex(ix + 1, iz + 1));
        let bc = chunk.splits_bc(ix - x0, iz - z0, n);
        let [first, second] = cell_triangles([a, b, c, d], bc);
        let (u, v) = (gx.fract(), gz.fract());
        Some(if (bc && u + v < 1.0) || (!bc && u > v) {
            first
        } else {
            second
        })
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
        if !self.has_chunk(index) {
            return false;
        }
        match self.chunk(index) {
            Some(chunk) => chunk.splits_bc(ix - cx * n, iz - cz * n, n),
            None => {
                note_missing();
                false
            }
        }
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
                        let value = self.chunks[k].height(lx, lz, n);
                        let (ox, oz) = (lx as i32 - d.x * n as i32, lz as i32 - d.y * n as i32);
                        shared.push((ox as usize, oz as usize, value));
                    }
                }
                let o = self.layout.table[other] as usize;
                let chunk = std::sync::Arc::make_mut(&mut self.chunks_mut()[o]);
                for (lx, lz, value) in shared {
                    chunk.heights.set(lx, lz, n, chunk.step, value);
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
                            chunk.height(lx, lz, n)
                        } else {
                            self.covered(ix, iz).unwrap_or_else(|| {
                                let (lx, lz) =
                                    (ix.clamp(x0, x0 + n) - x0, iz.clamp(z0, z0 + n) - z0);
                                chunk.height(lx, lz, n)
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
        for (chunk, splits) in self.chunks_mut().iter_mut().zip(splits) {
            std::sync::Arc::make_mut(chunk).splits = splits;
        }
    }

    /// The terrain's height and upward normal at (x, z), without the roads on it.
    /// `MISSING` where the chunk isn't here.
    pub fn land(&self, x: f32, z: f32) -> (f32, Vec3) {
        let Some([a, b, c]) = self.triangle(x, z) else {
            return (MISSING, Vec3::Y);
        };
        let normal = (b - a).cross(c - a).normalize();
        // Plane through `a`: normal · (p - a) = 0, solved for y.
        let y = a.y - (normal.x * (x - a.x) + normal.z * (z - a.z)) / normal.y;
        (y, normal)
    }

    /// Land use class at (x, z) (classes as in `tools/bake`; past the map's edge the
    /// nearest chunk's): paved in a parking lot or on a drive, else its cell's.
    pub fn land_class(&self, x: f32, z: f32) -> u8 {
        let p = Vec2::new(x, z);
        if self.lot_at(p).is_some() || self.drive_at(p).is_some() {
            return PAVED;
        }
        self.cell_class(x, z)
    }

    /// The class of the cell (x, z) is in, as the file has it (under a parking lot what's
    /// beneath it).
    fn cell_class(&self, x: f32, z: f32) -> u8 {
        // (Where the chunk isn't here, meadow: nothing grows or is drawn on it.)
        match self.locate(x, z) {
            Some((chunk, gx, gz)) => self.class_in(chunk, gx, gz),
            None => MEADOW,
        }
    }

    /// The class of the cell of `chunk` at the grid's (`gx`, `gz`), as `locate` gives them.
    fn class_in(&self, chunk: &Chunk, gx: f32, gz: f32) -> u8 {
        let (x0, z0) = self.chunk_corner(chunk);
        let m = self.chunk_cells / chunk.step;
        let local = |g: f32, o: usize| (g as usize - o) / chunk.step;
        chunk.classes[local(gz, z0) * m + local(gx, x0)]
    }

    /// How large chunk `index`'s cells are (m; its heights and land uses may be coarse).
    #[cfg(test)]
    pub(crate) fn chunk_cell(&self, index: usize) -> f32 {
        (self.chunk_here(index)).map_or(self.cell, |c| self.cell * c.step as f32)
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
        match self.chunk(index) {
            Some(chunk) => chunk.step,
            None => self.stream.as_ref().map_or(1, |s| s.step(index)),
        }
    }

    /// The land's height at (x, z) as its chunk's ground mesh draws it (at the chunk's
    /// resolution, `ground_mesh`), without the roads on it.
    pub fn drawn_land(&self, x: f32, z: f32) -> f32 {
        let Some((chunk, gx, gz)) = self.locate(x, z) else {
            return MISSING;
        };
        let s = chunk.step;
        let n = self.chunk_cells;
        let (x0, z0) = self.chunk_corner(chunk);
        let (ix, iz) = (gx as usize / s * s, gz as usize / s * s);
        let (fx, fz) = ((gx - ix as f32) / s as f32, (gz - iz as f32) / s as f32);
        let h = |ix: usize, iz: usize| chunk.height(ix - x0, iz - z0, n);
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
            .filter_map(|(r, i)| {
                let road = self.roads.get(r as usize)?;
                if road.bridge {
                    return None;
                }
                let (on, along) = road.nearest_on(i as usize, p);
                let off = on.distance(p);
                Some(if road.kind == RoadKind::Water {
                    off - water::reach(road.width)
                } else {
                    off - road.width_at(along) / 2.0
                })
            })
            .fold(max, f32::min)
    }

    /// How far `p` is from where cars drive on the ground: the nearest road for cars' edge
    /// or a curbed corner's outline (m; 0 on one), at most `max` (at most `EDGE_REACH`, 6
    /// m). Paths, sidewalks, waterways and bridges don't count.
    pub fn car_road_clearance(&self, p: Vec2, max: f32) -> f32 {
        (self.road_grid.around(p))
            .map(|(r, i)| self.clearance_of(r as usize, i as usize, p))
            .fold(max.min(EDGE_REACH), f32::min)
    }

    /// How far `p` is from the segment `i` of road `r`, or from the junction of that place (as the
    /// road grid counts them), if it's a road for cars on the ground (else infinitely).
    fn clearance_of(&self, r: usize, i: usize, p: Vec2) -> f32 {
        if let Some(road) = self.roads.get(r) {
            if road.bridge || !road.for_cars() {
                return f32::INFINITY;
            }
            let (on, along) = road.nearest_on(i, p);
            return (on.distance(p) - road.width_at(along) / 2.0).max(0.0);
        }
        let Some(corner) = self.corners.get(r - self.roads.len()) else {
            return f32::INFINITY;
        };
        let (mut inside, mut nearest) = (false, f32::INFINITY);
        let ends = corner.points.iter().cycle().skip(1);
        for (a, b) in corner.points.iter().zip(ends) {
            let (a, b) = (a.xz(), b.xz());
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                inside = !inside;
            }
            let d = b - a;
            let t = ((p - a).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0);
            nearest = nearest.min(p.distance(a + d * t));
        }
        if inside { 0.0 } else { nearest }
    }

    /// As `road_clearance` (at most `max`, at most `EDGE_REACH`, 6 m), and which way is
    /// away from that nearest edge (normalised; zero where there's none or on its line).
    pub fn road_edge(&self, p: Vec2, max: f32) -> (f32, Vec2) {
        let mut nearest = (max.min(EDGE_REACH), Vec2::ZERO);
        for (r, i) in self.road_grid.around(p) {
            let Some(road) = self.roads.get(r as usize).filter(|r| !r.bridge) else {
                continue;
            };
            let (on, along) = road.nearest_on(i as usize, p);
            let off = on.distance(p);
            let clear = if road.kind == RoadKind::Water {
                off - water::reach(road.width)
            } else {
                off - road.width_at(along) / 2.0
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
        // (No surface: finding it is the lookups of the lots and drives near.)
        let ground = self.ground_and_roads(x, z, f32::NEG_INFINITY, false).0;
        (ground.height, ground.normal)
    }

    /// What the ground at (x, z) beneath any bridge is.
    pub fn surface(&self, x: f32, z: f32) -> Surface {
        self.ground(x, z, f32::NEG_INFINITY).surface
    }

    /// Height and normal of the ground under `p` (see `ground`; the surface isn't looked
    /// for).
    pub fn ground_under(&self, p: Vec3) -> (f32, Vec3) {
        let ground = self.ground_and_roads(p.x, p.z, p.y, false).0;
        (ground.height, ground.normal)
    }

    /// The height of the ground under `p` (as `ground_under`'s, to the bit; the slope
    /// isn't worked out).
    pub fn height_under(&self, p: Vec3) -> f32 {
        self.ground_look::<false>(None, p.x, p.z, p.y, false)
            .0
            .height
    }

    /// The ground at (x, z) for something at height `y`: the highest surface at most
    /// `LEVEL_REACH` above it (or the lowest, if none is), so a bridge's deck carries what's
    /// on it and lets what's under it pass. The surfaces are the bridges' decks, and the
    /// roads covering the point (blended where they overlap, see `JOIN_REACH`), else the
    /// terrain (and its land use, or a waterway on it).
    pub fn ground(&self, x: f32, z: f32, y: f32) -> Ground {
        self.ground_and_roads(x, z, y, true).0
    }

    /// The roads' segments and corners that can be under any point of the box `lo`..`hi`
    /// (x, z), for `ground_in` and `height_under_in` there: every entry of the road
    /// grid's cells the box reaches into, but the segments too far from all of it to count
    /// anywhere in it (as a lookup passes them over by their boxes): into `near`, refilled
    /// in place (its buffers kept).
    pub fn ground_near(&self, lo: Vec2, hi: Vec2, near: &mut GroundNear) {
        let mut entries = std::mem::take(&mut near.entries);
        entries.clear();
        entries.extend(self.road_grid.in_box(lo, hi));
        entries.sort_unstable();
        entries.dedup();
        #[cfg(test)]
        {
            (near.lo, near.hi) = (lo, hi);
        }
        near.roads.clear();
        near.segments.clear();
        near.corners.clear();
        for &(r, i) in &entries {
            let Some(road) = self.roads.get(r as usize) else {
                near.corners.push(r);
                continue;
            };
            let (a, b) = (road.points[i as usize], road.points[i as usize + 1]);
            // Nearer no point of the box than its reach: every lookup there passes it over.
            let gap = (a.min(b) - hi).max(lo - a.max(b)).max(Vec2::ZERO);
            let out = road_reach(road).1;
            if gap.length_squared() > out * out {
                continue;
            }
            let k = near.segments.len();
            match near.roads.last_mut() {
                Some((last, ks)) if *last == r => ks.end = k + 1,
                _ => near.roads.push((r, k..k + 1)),
            }
            let (length, along) = segment_shape(a, b);
            near.segments.push((i as usize, a, b, length, along));
        }
        near.entries = entries;
    }

    /// `ground` at a point of `near`'s box (see `ground_near`), to the bit.
    pub fn ground_in(&self, near: &GroundNear, x: f32, z: f32, y: f32) -> Ground {
        let ground = self.ground_look::<true>(Some(near), x, z, y, true).0;
        #[cfg(test)]
        check_near(
            near,
            x,
            z,
            || ground_bits(&ground),
            || ground_bits(&self.ground(x, z, y)),
        );
        ground
    }

    /// `height_under` at a point of `near`'s box (see `ground_near`), to the bit.
    pub fn height_under_in(&self, near: &GroundNear, p: Vec3) -> f32 {
        let height = self
            .ground_look::<false>(Some(near), p.x, p.z, p.y, false)
            .0
            .height;
        #[cfg(test)]
        check_near(
            near,
            p.x,
            p.z,
            || height.to_bits(),
            || self.height_under(p).to_bits(),
        );
        height
    }

    /// Whether the lookups among a `GroundNear`'s on this thread are checked against the
    /// road grid's (see `check_near`), while `f` runs.
    #[cfg(test)]
    pub(crate) fn checking_near<R>(f: impl FnOnce() -> R) -> R {
        CHECK_NEAR.set(true);
        let result = f();
        CHECK_NEAR.set(false);
        result
    }

    /// The ground lookups `f` makes on this thread (each `ground_look`: the point at its
    /// height, and whether the surface and the slope were asked for), for tests that time
    /// them or compare their answers.
    #[cfg(test)]
    pub(crate) fn lookups_in(f: impl FnOnce()) -> Vec<(Vec3, bool, bool)> {
        LOOKUPS.set(Some(Vec::new()));
        f();
        LOOKUPS.take().unwrap_or_default()
    }

    /// A lookup `lookups_in` gave, made again.
    #[cfg(test)]
    pub(crate) fn lookup_again(&self, (p, surface, slope): (Vec3, bool, bool)) -> Ground {
        if slope {
            self.ground_and_roads(p.x, p.z, p.y, surface).0
        } else {
            self.ground_look::<false>(None, p.x, p.z, p.y, surface).0
        }
    }

    /// Whether `p` is on a road on the ground (not a bridge or waterway), at least
    /// `margin` in from its edge.
    fn under_road(&self, p: Vec2, margin: f32) -> bool {
        self.road_grid.near(p).any(|(r, i)| {
            let (r, i) = (r as usize, i as usize);
            let Some(road) = self.roads.get(r) else {
                return false;
            };
            if road.bridge || road.kind == RoadKind::Water {
                return false;
            }
            let (on, along) = road.nearest_on(i, p);
            on.distance(p) + margin <= road.width_at(along) / 2.0
        })
    }

    /// `ground`, and the height of the roads on the ground there (blended), if any cover
    /// it. (Off the roads, the surface is found only if `surface` says: else it's
    /// asphalt.)
    fn ground_and_roads(&self, x: f32, z: f32, y: f32, surface: bool) -> (Ground, Option<f32>) {
        self.ground_look::<true>(None, x, z, y, surface)
    }

    /// `ground_and_roads`, its normal worked out only with `SLOPE` (else straight up): the
    /// heights are the same to the bit either way. The roads and corners are looked for
    /// among `near`'s if given (its box holds the point), else in the road grid.
    fn ground_look<const SLOPE: bool>(
        &self,
        near: Option<&GroundNear>,
        x: f32,
        z: f32,
        y: f32,
        surface: bool,
    ) -> (Ground, Option<f32>) {
        #[cfg(test)]
        LOOKUPS.with_borrow_mut(|lookups| {
            if let Some(lookups) = lookups {
                lookups.push((Vec3::new(x, y, z), surface, SLOPE));
            }
        });
        let p = Vec2::new(x, z);
        let mut gathered = Gathered::default();
        match near {
            None => {
                for (r, segments) in self.road_grid.runs_near(p) {
                    let r = r as usize;
                    let Some(road) = self.roads.get(r) else {
                        gathered.corner(&self.corners[r - self.roads.len()], p);
                        continue;
                    };
                    let segment = |i: usize| (i, road.points[i], road.points[i + 1]);
                    let shape = |i: usize| segment_shape(road.points[i], road.points[i + 1]);
                    gathered.road(p, r, road, segments, segment, shape);
                }
            }
            Some(near) => {
                for (r, ks) in &near.roads {
                    let (r, road) = (*r as usize, &self.roads[*r as usize]);
                    let segment = |k: usize| {
                        let (i, a, b, _, _) = near.segments[k];
                        (i, a, b)
                    };
                    let shape = |k: usize| (near.segments[k].3, near.segments[k].4);
                    gathered.road(p, r, road, ks.clone(), segment, shape);
                }
                for &c in &near.corners {
                    gathered.corner(&self.corners[c as usize - self.roads.len()], p);
                }
            }
        }
        let Gathered {
            reach,
            count,
            water,
            raised,
            corner,
        } = gathered;
        let near = &reach[..count];
        // Each road's weight: how far inside its edge; near a road it meets, as if both
        // edges were `JOIN_REACH` further out, each scaled by how near the other's and
        // its own edge are (so at the point where the two edges part, they're even);
        // faded towards its ends. Then, for those weighing anything, its height there
        // with its relief and its slope (d height / d (x, z)).
        let mut covering: [(usize, f32, f32, Vec2, bool); 12] =
            [(usize::MAX, 0.0, 0.0, Vec2::ZERO, false); 12];
        let mut count = 0;
        for c in near {
            let road = &self.roads[c.road];
            let lying = road.lying(c.segment, c.t);
            let nearness = |margin: f32| smoothstep((margin + JOIN_REACH) / JOIN_REACH);
            let joined = near
                .iter()
                .filter(|o| road.meets.binary_search(&(o.road as u32)).is_ok())
                .map(|o| nearness(o.margin))
                .fold(0.0, f32::max);
            let margin = c.margin;
            let own = if margin >= 0.0 { margin.max(1e-3) } else { 0.0 };
            let weight = own.max(joined * nearness(margin) * (margin + JOIN_REACH)) * lying.share;
            if weight.is_nan() || weight <= 0.0 {
                continue;
            }
            let (i, t, length) = (c.segment, c.t, c.length);
            let side = c.along.perp();
            let right = (p - road.points[i]).dot(side);
            let rise = (road.heights[i + 1] - road.heights[i]) / length;
            let crown = road.crown * lying.crown;
            let on_road = road.heights[i] + rise * t * length + lying.bank * right - crown * c.off;
            let (height, slope) = if SLOPE {
                let (bump, tilt) = road.relief(c.s, right, margin.max(0.0));
                let side_slope = tilt.y + lying.bank - crown * right.signum();
                (
                    on_road + bump,
                    c.along * (rise + tilt.x) + side * side_slope,
                )
            } else {
                let bump = road.relief_height(c.s, right, margin.max(0.0));
                (on_road + bump, Vec2::ZERO)
            };
            covering[count] = (c.road, weight, height, slope, margin >= 0.0);
            count += 1;
        }
        // On a road only where one covers the point.
        let on = |bridges: bool| {
            near.iter()
                .any(|c| c.margin >= 0.0 && self.roads[c.road].bridge == bridges)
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
            let normal = if SLOPE {
                let slope = layer().map(|c| c.1 * c.3).sum::<Vec2>() / total;
                Vec3::new(-slope.x, 1.0, -slope.y).normalize()
            } else {
                Vec3::Y
            };
            Some(Ground {
                height: layer().map(|c| c.1 * c.2).sum::<f32>() / total,
                normal,
                // (In a parking lot the lot's.)
                surface: match &self.roads[main.0] {
                    road if road.in_lots.is_empty() => road.kind,
                    road => (near.iter().find(|c| c.road == main.0))
                        .map_or(road.kind, |c| road.kind_at(c.segment)),
                }
                .surface(),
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
                normal: if SLOPE {
                    Vec3::new(-slope.x, 1.0, -slope.y).normalize()
                } else {
                    Vec3::Y
                },
                surface: kind.surface(),
            });
        }
        let below = roads.or(corner).unwrap_or_else(|| {
            let (height, normal) = self.land(x, z);
            let surface = if !surface {
                Surface::default()
            } else if water {
                Surface::Water
            } else if let Some(lot) = self.lot_at(p) {
                lot.kind.surface()
            } else if let Some(paving) = self.drive_paving(p) {
                paving
            } else if let Some(patch) = self.patch_at(p) {
                patch.drives_as()
            } else {
                self.land_surface_at(x, z)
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

    /// The chunks of the rectangle that reach into the square `reach` m round `p` either
    /// way (every chunk whose middle is within `reach` of `p`, and some more), in index
    /// order.
    pub fn chunks_near(&self, p: Vec2, reach: f32) -> impl Iterator<Item = usize> + use<> {
        let size = self.chunk_cells as f32 * self.cell;
        let (chunks_x, chunks_z) = (self.chunks_x(), self.chunks_z());
        // The rows (or columns) a span `from..=to` (m from the rectangle's corner) meets.
        let span = |from: f32, to: f32, count: usize| {
            let (first, last) = ((from / size).floor(), (to / size).floor());
            if last < 0.0 || first >= count as f32 {
                return 0..0;
            }
            (first.max(0.0) as usize)..(last as usize).min(count - 1) + 1
        };
        let lo = self.layout.lo;
        let xs = span(p.x - reach - lo.x, p.x + reach - lo.x, chunks_x);
        let zs = span(p.y - reach - lo.y, p.y + reach - lo.y, chunks_z);
        zs.flat_map(move |z| xs.clone().map(move |x| z * chunks_x + x))
    }

    /// Lower and upper corners of a chunk in the xz plane.
    pub fn chunk_bounds(&self, index: usize) -> (Vec2, Vec2) {
        let chunks_x = self.chunks_x();
        let size = self.chunk_cells as f32 * self.cell;
        let lo =
            Vec2::new((index % chunks_x) as f32, (index / chunks_x) as f32) * size + self.layout.lo;
        (lo, lo + size)
    }
}

/// Height at full-detail vertex (`lx`, `lz`) of a chunk stored at `step`, from its
/// `(m + 1)²` coarse vertices (`coarse(i, j)`): on the coarse triangles, split along the
/// same diagonal as `Terrain::triangle`, so every full-detail triangle lies flat within a
/// coarse one.
#[inline]
fn on_coarse_grid(
    coarse: impl Fn(usize, usize) -> f32,
    m: usize,
    step: usize,
    lx: usize,
    lz: usize,
) -> f32 {
    let (ix, iz) = ((lx / step).min(m - 1), (lz / step).min(m - 1));
    let u = (lx - ix * step) as f32 / step as f32;
    let v = (lz - iz * step) as f32 / step as f32;
    let h = |i: usize, j: usize| coarse(ix + i, iz + j);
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
