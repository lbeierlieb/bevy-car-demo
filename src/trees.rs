//! Low-poly trees scattered over the forest areas (and bushes over scrub), and the plants
//! the bake placed (`Terrain::plants`: the survey's trees and bushes outside the forests,
//! front gardens' bushes, cemeteries' trees), each as tall and its crown as wide as the
//! bake says; trunks are obstacles (see `obstacles.rs`), bushes aren't.
//! Positions come from a jittered grid, kept clear of roads, streams, the placed things
//! (`Terrain::things`) and a corridor under the power lines (`CORRIDOR_HV`). Trees are meshed
//! per terrain chunk, so a whole forest costs a few draw calls: a mesh of their own
//! (`TreeMesh`), whose vertices say how they sway in the wind (`wind::SwayMaterial`).

use crate::maths;
use std::f32::consts::TAU;

use bevy::prelude::*;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;

use crate::terrain::format::class::{FOREST, SCRUB};
use crate::terrain::{FlatMesh, PlantKind, Terrain, hash};

pub mod made;
pub mod placed;

/// A placed plant's crown is drawn this much narrower or wider than its kind's at most.
const WIDE: (f32, f32) = (0.5, 2.0);
/// Grid spacing for tree candidates (m); each is jittered within its grid cell.
const SPACING: f32 = 7.0;
/// Space kept free beside road edges (m).
const CLEARANCE: f32 = 1.5;
/// Half the corridor cleared through the woods under a power line (m): high voltage,
/// minor lines.
const CORRIDOR_HV: f32 = 15.0;
const CORRIDOR_MINOR: f32 = 4.0;
/// Raster resolution of the road mask (m).
const MASK_CELL: f32 = 2.0;
/// Lattice points per row in a tree candidate's seed (`lattice_seed`): Gerach's rectangle's
/// width in lattice steps when the lattice still ran from its corner, so its forests kept
/// their trees when the map became chunks; any number would do for a new map.
const LATTICE_STRIDE: i32 = 1371;

/// The seed of the tree candidate at lattice point (gx, gz) from the chunk grid's origin:
/// row-major with `LATTICE_STRIDE` points a row, each band of that many columns (west of
/// the origin and past the stride east) told apart.
fn lattice_seed(gx: i32, gz: i32) -> u32 {
    let band = gx.div_euclid(LATTICE_STRIDE) as u32;
    (gz.wrapping_mul(LATTICE_STRIDE)
        .wrapping_add(gx.rem_euclid(LATTICE_STRIDE)) as u32)
        ^ band.wrapping_mul(0x9e37_79b9)
}

const TRUNK: [f32; 4] = [0.30, 0.22, 0.15, 1.0];
const NEEDLES: [[f32; 4]; 3] = [
    [0.10, 0.24, 0.13, 1.0],
    [0.12, 0.28, 0.14, 1.0],
    [0.09, 0.21, 0.12, 1.0],
];
const LEAVES: [[f32; 4]; 3] = [
    [0.22, 0.38, 0.14, 1.0],
    [0.27, 0.42, 0.16, 1.0],
    [0.20, 0.33, 0.12, 1.0],
];
/// Fruit trees: a lighter, yellower green.
const ORCHARD: [[f32; 4]; 3] = [
    [0.30, 0.44, 0.16, 1.0],
    [0.34, 0.47, 0.18, 1.0],
    [0.27, 0.40, 0.15, 1.0],
];
/// Alders and willows on the banks: darker, and greyer.
const BANK: [[f32; 4]; 3] = [
    [0.19, 0.32, 0.15, 1.0],
    [0.25, 0.36, 0.20, 1.0],
    [0.17, 0.28, 0.13, 1.0],
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Bush,
    Spruce,
    Broadleaf,
    /// Short trunk, low round crown (5 m at size 1).
    Fruit,
    /// A slim broadleaf for stream banks (8 m at size 1).
    Bank,
    /// A cemetery's narrow conifer column, a thuja or cypress (8 m at size 1).
    Column,
}

impl Kind {
    /// How far (m) the top of a tree of size 1 sways in a full gust (`wind::Sway`), and
    /// how quickly (Hz): spruces are stiffer than broadleaves, bushes move a little and
    /// quicker.
    pub(crate) fn sway(self) -> (f32, f32) {
        match self {
            Self::Bush => (0.05, 0.8),
            Self::Spruce => (0.15, 0.4),
            Self::Broadleaf => (0.2, 0.3),
            Self::Fruit => (0.11, 0.45),
            Self::Bank => (0.22, 0.35),
            Self::Column => (0.08, 0.5),
        }
    }

    /// The top of a tree of size 1 (m over its foot).
    pub(crate) fn top(self) -> f32 {
        match self {
            Self::Bush => 2.0,
            Self::Spruce => 15.0,
            Self::Broadleaf => 10.0,
            Self::Fruit => 5.0,
            Self::Bank => 8.0,
            Self::Column => 8.0,
        }
    }

    /// Its crown's radius at size 1 (m, the ring's).
    pub(crate) fn crown(self) -> f32 {
        match self {
            Self::Bush => 1.0,
            Self::Spruce => 2.4,
            Self::Broadleaf => 2.6,
            Self::Fruit => 2.4,
            Self::Bank => 1.9,
            Self::Column => 0.75,
        }
    }

    /// The bake's plant as one of these, and its height at size 1 (m).
    fn of_plant(kind: PlantKind) -> (Self, f32) {
        let kind = match kind {
            PlantKind::Bush => Self::Bush,
            PlantKind::GardenTree | PlantKind::Broadleaf => Self::Broadleaf,
            PlantKind::Fruit => Self::Fruit,
            PlantKind::Bank => Self::Bank,
            PlantKind::Column => Self::Column,
            PlantKind::Conifer => Self::Spruce,
        };
        (kind, kind.top())
    }
}

/// One tree or bush: where it stands and how it looks.
pub struct Tree {
    pub ground: Vec3,
    pub kind: Kind,
    /// Scale (about 1).
    pub size: f32,
    /// How much wider its crown is than its kind's at its size.
    wide: f32,
    /// Which colour, and how it's turned about its trunk.
    pick: usize,
    turn: f32,
    /// Its own, for all else about it, the same whenever it's asked for.
    seed: u32,
    /// Whether `wide` is a measured crown's.
    surveyed: bool,
}

/// How a tree sways (`wind::Sway`): its phase (0..1), how far its top does in a full gust
/// (m) and how quickly (Hz).
#[derive(Clone, Copy, Debug, Default)]
pub struct TreeSway {
    pub phase: f32,
    pub reach: f32,
    pub quick: f32,
}

impl Tree {
    /// A bush in a garden: its radius and height (m).
    pub fn bush(ground: Vec3, radius: f32, height: f32, seed: u32) -> Self {
        let kind = Kind::Bush;
        let size = height / kind.top();
        Self {
            ground,
            kind,
            size,
            wide: radius / (kind.crown() * size),
            pick: 0,
            turn: hash(seed ^ 0x7e3f) * TAU,
            seed,
            surveyed: true,
        }
    }

    pub fn sway(&self) -> TreeSway {
        let (reach, quick) = self.kind.sway();
        let seed = (self.ground.x * 7.31 + self.ground.z * 3.17).to_bits();
        TreeSway {
            phase: hash(seed ^ 0x51ed),
            reach: reach * self.size,
            quick: quick * (0.85 + 0.3 * hash(seed ^ 0x0b7a)),
        }
    }

    /// The trunk's radius and the tree's height (m); a bush has no trunk.
    pub fn trunk(&self) -> Option<(f32, f32)> {
        match self.kind {
            Kind::Bush => None,
            Kind::Spruce => Some((0.25 * self.size, 15.0 * self.size)),
            Kind::Broadleaf => Some((0.3 * self.size, 10.0 * self.size)),
            Kind::Fruit => Some((0.18 * self.size, 5.0 * self.size)),
            Kind::Bank => Some((0.2 * self.size, 8.0 * self.size)),
            Kind::Column => Some((0.15 * self.size, 8.0 * self.size)),
        }
    }
}

/// Tree positions: a jittered grid over forest and scrub, minus the roads; and the plants
/// the bake placed (`Terrain::plants`).
pub struct Forest {
    mask: RoadMask,
    /// The bake's plants by the chunk they stand in.
    plants: Vec<Vec<usize>>,
}

impl Forest {
    /// The trees of the chunks here (the mask's window round them: each tree where it
    /// stands with every chunk here).
    pub fn new(terrain: &Terrain) -> Self {
        let (mut lo, mut hi) = (0..terrain.chunk_count())
            .filter(|&i| terrain.chunk_resident(i))
            .map(|i| terrain.chunk_bounds(i))
            .fold((Vec2::MAX, Vec2::MIN), |(a, b), (l, h)| {
                (a.min(l), b.max(h))
            });
        if lo.x > hi.x {
            let (l, _) = terrain.bounds();
            (lo, hi) = (l, l);
        }
        Self::within(terrain, lo, hi)
    }

    /// The trees of the chunks between `lo` and `hi` only (a streamed map's group: the
    /// obstacles of its trees), each where the whole map's `new` has it.
    pub fn within(terrain: &Terrain, lo: Vec2, hi: Vec2) -> Self {
        let mut making = Self::making(terrain, lo, hi);
        while !making.more(terrain, f32::INFINITY) {}
        making.done()
    }

    /// `within`, made a piece at a time (`MakingForest::more`).
    pub fn making(terrain: &Terrain, lo: Vec2, hi: Vec2) -> MakingForest {
        // (A tree of a chunk may stand up to a lattice cell past its side.)
        MakingForest {
            mask: RoadMask::window(terrain, lo - SPACING, hi + SPACING),
            plants: None,
            road: 0,
        }
    }

    /// The trees and bushes of one chunk.
    pub fn trees(&self, terrain: &Terrain, index: usize) -> impl Iterator<Item = Tree> {
        // A plant is as tall as its size says (a forest's broadleaf of size 1 is 10 m).
        let gardens = self.plants[index].iter().map(|&k| {
            let plant = &terrain.plants[k];
            let p = plant.at;
            let seed = terrain.id(crate::terrain::List::Plants, k) as u32 ^ 0x9e37;
            let (kind, height) = Kind::of_plant(plant.kind);
            let size = plant.size / height;
            // (A pentagon as big as the crown's disc reaches out 1.15 times its radius.)
            let wide = if plant.crown > 0.0 {
                (1.15 * plant.crown / (kind.crown() * size)).clamp(WIDE.0, WIDE.1)
            } else {
                1.0
            };
            Tree {
                ground: Vec3::new(p.x, terrain.sample(p.x, p.y).0, p.y),
                kind,
                size,
                wide,
                pick: (hash(seed) * 3.0) as usize % 3,
                turn: hash(seed ^ 0x7e3f) * TAU,
                seed,
                surveyed: plant.crown > 0.0,
            }
        });
        let forest = self.positions(terrain, index).into_iter().map(|(p, i)| {
            let kind = match terrain.land_class(p.x, p.y) {
                SCRUB => Kind::Bush,
                _ if hash(i ^ 0x1f4a) < 0.6 => Kind::Spruce,
                _ => Kind::Broadleaf,
            };
            Tree {
                ground: Vec3::new(p.x, terrain.sample(p.x, p.y).0, p.y),
                kind,
                size: 0.7 + 0.6 * hash(i ^ 0x5bd1),
                wide: 1.0,
                pick: (hash(i ^ 0x2c1b) * 3.0) as usize % 3,
                turn: hash(i ^ 0x7e3f) * TAU,
                seed: i,
                surveyed: false,
            }
        });
        forest.chain(gardens.collect::<Vec<_>>())
    }

    /// The trees and bushes of one chunk as a mesh.
    pub fn mesh(&self, terrain: &Terrain, index: usize, out: &mut TreeMesh) {
        for tree in self.trees(terrain, index) {
            let Tree {
                ground,
                size,
                wide,
                pick,
                turn,
                ..
            } = tree;
            let r = size * wide * tree.kind.crown();
            let mesh = &mut out.mesh;
            let first = mesh.positions.len();
            match tree.kind {
                Kind::Bush => crown(mesh, ground, 0.0, r, 2.0 * size, LEAVES[pick], turn),
                Kind::Spruce => {
                    // Spruce: a short trunk and one long cone.
                    trunk(mesh, ground, 2.0 * size, 0.25 * size, turn);
                    cone(
                        mesh,
                        ground,
                        1.5 * size,
                        r,
                        15.0 * size,
                        NEEDLES[pick],
                        turn,
                    );
                }
                Kind::Broadleaf => {
                    // Broadleaf: a taller trunk and a rounded crown.
                    trunk(mesh, ground, 5.0 * size, 0.3 * size, turn);
                    crown(mesh, ground, 4.0 * size, r, 10.0 * size, LEAVES[pick], turn);
                }
                Kind::Fruit => {
                    // A fruit tree: a short trunk and a wide, low crown.
                    trunk(mesh, ground, 1.8 * size, 0.18 * size, turn);
                    round_crown(mesh, ground, 1.2 * size, r, 5.0 * size, ORCHARD[pick], turn);
                }
                Kind::Bank => {
                    // An alder or willow: a slim crown low down a tall trunk.
                    trunk(mesh, ground, 3.5 * size, 0.2 * size, turn);
                    round_crown(mesh, ground, 1.6 * size, r, 8.0 * size, BANK[pick], turn);
                }
                Kind::Column => {
                    // A thuja or cypress: a slim dark column from near the ground.
                    trunk(mesh, ground, 0.8 * size, 0.15 * size, turn);
                    round_crown(mesh, ground, 0.3 * size, r, 8.0 * size, NEEDLES[pick], turn);
                }
            }
            out.sway_from(first, &tree);
        }
    }

    /// Positions and seeds of the trees and bushes whose grid cell lies in a chunk.
    fn positions(&self, terrain: &Terrain, index: usize) -> Vec<(Vec2, u32)> {
        if !terrain.has_chunk(index) {
            return Vec::new();
        }
        // The lattice runs from the chunk grid's origin, fixed whichever chunks are on the
        // map, so the trees stay put when chunks are added or taken away.
        let origin = terrain.grid_origin();
        let (lo, hi) = terrain.chunk_bounds(index);
        // Grid cells whose corner lies in [lo, hi).
        let range = |lo: f32, hi: f32, origin: f32| {
            let first = ((lo - origin) / SPACING).ceil() as i32;
            let end = ((hi - origin) / SPACING).ceil() as i32;
            first..end
        };
        let mut out = Vec::new();
        for gz in range(lo.y, hi.y, origin.y) {
            for gx in range(lo.x, hi.x, origin.x) {
                let i = lattice_seed(gx, gz);
                let jitter = Vec2::new(hash(i ^ 0x3a7c), hash(i ^ 0x6d2e));
                let p = (Vec2::new(gx as f32, gz as f32) + jitter) * SPACING + origin;
                if !terrain.inside(p.x, p.y) || self.mask.blocked(p) {
                    continue;
                }
                // Bushes over scrub are sparser than trees in forest.
                let keep = match terrain.land_class(p.x, p.y) {
                    FOREST => true,
                    SCRUB => hash(i ^ 0x4b9d) < 0.35,
                    _ => false,
                };
                if keep {
                    out.push((p, i));
                }
            }
        }
        out
    }
}

/// The trees of a chunk: flat-shaded triangles, and for each vertex how it sways
/// (`wind::Sway`): its height on its tree (0 at the trunk's foot and below, 1 at the top)
/// and the tree's phase (0..1) in the first UV, how far the top sways in a full gust (m)
/// and how quickly (Hz) in the second.
#[derive(Default)]
pub struct TreeMesh {
    pub mesh: FlatMesh,
    pub sway: Vec<[f32; 2]>,
    pub reach: Vec<[f32; 2]>,
}

impl TreeMesh {
    pub fn is_empty(&self) -> bool {
        self.mesh.is_empty()
    }

    pub fn triangles(&self) -> usize {
        self.mesh.triangles()
    }

    /// The sway of the vertices from `first` on, all `tree`'s.
    fn sway_from(&mut self, first: usize, tree: &Tree) {
        let top = tree.kind.top() * tree.size;
        let TreeSway {
            phase,
            reach,
            quick,
        } = tree.sway();
        for p in &self.mesh.positions[first..] {
            let height = ((p[1] - tree.ground.y) / top).clamp(0.0, 1.0);
            self.sway.push([height, phase]);
            self.reach.push([reach, quick]);
        }
    }

    /// The mesh, without indices (as `FlatMesh::build`).
    pub fn build(self) -> Mesh {
        let FlatMesh {
            positions,
            normals,
            colors,
            ..
        } = self.mesh;
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.sway)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.reach)
    }
}

/// A `Forest` being made (`Forest::making`): the plants by chunk, then the mask a few
/// roads at a time, then the rest of it.
pub struct MakingForest {
    mask: RoadMask,
    plants: Option<Vec<Vec<usize>>>,
    /// The next road for the mask (past the last: the rest of it).
    road: usize,
}

impl MakingForest {
    /// Makes more of it until `slice` seconds have gone (at least a piece): whether it's
    /// all made (`done`).
    pub fn more(&mut self, terrain: &Terrain, slice: f32) -> bool {
        let start = bevy::platform::time::Instant::now();
        let gone = || start.elapsed().as_secs_f32() >= slice;
        if self.plants.is_none() {
            let mut plants = vec![Vec::new(); terrain.chunk_count()];
            for (k, plant) in terrain.plants.iter().enumerate() {
                let chunk = terrain.chunk_at(plant.at);
                if terrain.has_chunk(chunk) {
                    plants[chunk].push(k);
                }
            }
            self.plants = Some(plants);
            if gone() {
                return false;
            }
        }
        while self.road < terrain.roads.len() {
            // (The time looked at every so many roads: most pass by the window.)
            let to = (self.road + ROADS_A_PIECE).min(terrain.roads.len());
            for r in self.road..to {
                self.mask.road(terrain, r);
            }
            self.road = to;
            if gone() {
                return false;
            }
        }
        if self.road == terrain.roads.len() {
            self.mask.rest(terrain);
            self.road += 1;
        }
        true
    }

    /// The forest, once `more` said it's all made.
    pub fn done(self) -> Forest {
        Forest {
            mask: self.mask,
            plants: self.plants.expect("made"),
        }
    }
}

/// How many roads `MakingForest::more` puts into the mask between looks at the time.
const ROADS_A_PIECE: usize = 64;

/// Cells within `CLEARANCE` of a road or stream, a power line's corridor, a placed thing:
/// of a lattice over the map's rectangle, those of a window of it (all of them for the
/// whole map).
struct RoadMask {
    lo: Vec2,
    /// The whole lattice's cells along x and z, the window's first and how many.
    whole: UVec2,
    first: UVec2,
    size: UVec2,
    /// A bit per cell of the window, row-major in z: no tree there.
    bits: Vec<u64>,
}

impl RoadMask {
    /// The mask's window over the cells between `from` and `to` (and one more round),
    /// with nothing in it yet (`road` each road, then `rest`).
    fn window(terrain: &Terrain, from: Vec2, to: Vec2) -> Self {
        let (lo, hi) = terrain.bounds();
        let whole = ((hi - lo) / MASK_CELL).ceil().as_uvec2();
        let mut mask = Self {
            lo,
            whole,
            first: UVec2::ZERO,
            size: whole,
            bits: Vec::new(),
        };
        let (a, b) = (mask.cell(from), mask.cell(to));
        mask.first = a.saturating_sub(UVec2::ONE);
        mask.size = (b + UVec2::ONE).min(whole - 1) - mask.first + UVec2::ONE;
        mask.bits = vec![0; (mask.size.x * mask.size.y).div_ceil(64) as usize];
        mask
    }

    /// Cells of the window between whole-lattice cells `a` and `b`.
    fn cells(&self, a: UVec2, b: UVec2) -> impl Iterator<Item = UVec2> + use<> {
        let (first, last) = (self.first, self.first + self.size - UVec2::ONE);
        let (a, b) = (a.max(first), b.min(last));
        (a.y..=b.y).flat_map(move |z| (a.x..=b.x).map(move |x| UVec2::new(x, z)))
    }

    /// Cell `c`'s middle (always worked out on the whole lattice, so a window's are the
    /// whole mask's).
    fn middle(&self, c: UVec2) -> Vec2 {
        (c.as_vec2() + 0.5) * MASK_CELL + self.lo
    }

    /// Cell `c`'s place in the window's bits.
    fn index(&self, c: UVec2) -> usize {
        ((c.y - self.first.y) * self.size.x + c.x - self.first.x) as usize
    }

    /// Blocks the cells near road `r`.
    fn road(&mut self, terrain: &Terrain, r: usize) {
        let road = &terrain.roads[r];
        let (first, last) = (self.first, self.first + self.size - UVec2::ONE);
        let reach = road.widest() / 2.0 + CLEARANCE;
        // (A road whose points' box doesn't reach the window has no segment that does.)
        if let Some((lo, hi)) = terrain.road_bounds(r) {
            let (lo, hi) = (self.cell(lo - reach), self.cell(hi + reach));
            if hi.cmplt(first).any() || lo.cmpgt(last).any() {
                return;
            }
        }
        for pair in road.points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (lo, hi) = (self.cell(a.min(b) - reach), self.cell(a.max(b) + reach));
            for c in self.cells(lo, hi) {
                let p = self.middle(c);
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                // Cell centre test, widened by half a cell diagonal.
                if p.distance(a + (b - a) * t) < reach + MASK_CELL * 0.71 {
                    self.block(self.index(c));
                }
            }
        }
    }

    /// Blocks the power lines' corridors and the cells round the placed things.
    fn rest(&mut self, terrain: &Terrain) {
        // The power lines' corridors, cleared through the woods.
        for span in &terrain.power.spans {
            let lines = &terrain.power;
            let (a, b) = (
                lines.supports[span.a].thing.at,
                lines.supports[span.b].thing.at,
            );
            let reach = if span.hv { CORRIDOR_HV } else { CORRIDOR_MINOR };
            let (lo, hi) = (self.cell(a.min(b) - reach), self.cell(a.max(b) + reach));
            for c in self.cells(lo, hi) {
                let p = self.middle(c);
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                if p.distance(a + (b - a) * t) < reach {
                    self.block(self.index(c));
                }
            }
        }
        // The placed things (a hunting stand at a wood's edge, a shrine in it).
        for t in &terrain.things {
            let reach = crate::terrain::format::thing::REACH[t.kind as usize] as f32 + 1.0;
            let (lo, hi) = (self.cell(t.at - reach), self.cell(t.at + reach));
            for c in self.cells(lo, hi) {
                if self.middle(c).distance(t.at) < reach + MASK_CELL * 0.71 {
                    self.block(self.index(c));
                }
            }
        }
    }

    /// The whole lattice's cell `p` is in (clamped to it).
    fn cell(&self, p: Vec2) -> UVec2 {
        ((p - self.lo) / MASK_CELL)
            .max(Vec2::ZERO)
            .as_uvec2()
            .min(self.whole - 1)
    }

    fn block(&mut self, k: usize) {
        self.bits[k / 64] |= 1 << (k % 64);
    }

    /// Whether `p`'s cell is blocked (outside the window: not).
    fn blocked(&self, p: Vec2) -> bool {
        let c = self.cell(p);
        if c.cmplt(self.first).any() || c.cmpge(self.first + self.size).any() {
            return false;
        }
        let c = c - self.first;
        let k = (c.y * self.size.x + c.x) as usize;
        self.bits[k / 64] >> (k % 64) & 1 != 0
    }
}

/// Ring of `SIDES` points around `centre` at height `y` above it.
const SIDES: usize = 5;

fn ring(centre: Vec3, y: f32, radius: f32, turn: f32) -> [Vec3; SIDES] {
    std::array::from_fn(|k| {
        let a = turn + k as f32 * TAU / SIDES as f32;
        centre + Vec3::new(radius * maths::cos(a), y, radius * maths::sin(a))
    })
}

/// Three-sided trunk, sunk a little into the ground for slopes.
fn trunk(mesh: &mut FlatMesh, ground: Vec3, height: f32, radius: f32, turn: f32) {
    let corner = |k: usize, y: f32| {
        let a = turn + k as f32 * TAU / 3.0;
        ground + Vec3::new(radius * maths::cos(a), y, radius * maths::sin(a))
    };
    for k in 0..3 {
        let (b0, b1) = (corner(k, -0.5), corner(k + 1, -0.5));
        let (t0, t1) = (corner(k, height), corner(k + 1, height));
        let outward = (b0 + b1) / 2.0 - ground;
        mesh.facing([b0, b1, t1], TRUNK, outward);
        mesh.facing([b0, t1, t0], TRUNK, outward);
    }
}

/// Open cone from a ring at `base` height up to an apex at `top`.
fn cone(
    mesh: &mut FlatMesh,
    ground: Vec3,
    base: f32,
    radius: f32,
    top: f32,
    color: [f32; 4],
    turn: f32,
) {
    let rim = ring(ground, base, radius, turn);
    let apex = ground + Vec3::Y * top;
    for k in 0..SIDES {
        let (r0, r1) = (rim[k], rim[(k + 1) % SIDES]);
        let mid = (r0 + r1 + apex) / 3.0;
        mesh.facing([r0, r1, apex], color, mid - ground.with_y(mid.y));
    }
}

/// Rounded crown between `base` and `top`: two cones meeting at a ring at 40 % height.
fn crown(
    mesh: &mut FlatMesh,
    ground: Vec3,
    base: f32,
    radius: f32,
    top: f32,
    color: [f32; 4],
    turn: f32,
) {
    let waist = base + (top - base) * 0.4;
    let rim = ring(ground, waist, radius, turn);
    let (low, high) = (ground + Vec3::Y * base, ground + Vec3::Y * top);
    let centre = ground + Vec3::Y * waist;
    for k in 0..SIDES {
        let (r0, r1) = (rim[k], rim[(k + 1) % SIDES]);
        mesh.facing([r0, r1, high], color, (r0 + r1 + high) / 3.0 - centre);
        mesh.facing([r0, r1, low], color, (r0 + r1 + low) / 3.0 - centre);
    }
}

/// A rounder crown between `base` and `top`: a flat cone up to a ring at 30 % height, a
/// band up to a narrower one at 65 %, the second turned half a side, and a cone to the top.
fn round_crown(
    mesh: &mut FlatMesh,
    ground: Vec3,
    base: f32,
    radius: f32,
    top: f32,
    color: [f32; 4],
    turn: f32,
) {
    let h = top - base;
    let low = ring(ground, base + 0.3 * h, radius, turn);
    let high = ring(ground, base + 0.65 * h, 0.8 * radius, turn + TAU / 10.0);
    let (bottom, apex) = (ground + Vec3::Y * base, ground + Vec3::Y * top);
    let centre = ground + Vec3::Y * (base + 0.5 * h);
    let mut face =
        |tri: [Vec3; 3]| mesh.facing(tri, color, (tri[0] + tri[1] + tri[2]) / 3.0 - centre);
    for k in 0..SIDES {
        let next = (k + 1) % SIDES;
        face([low[k], low[next], bottom]);
        face([low[k], low[next], high[k]]);
        face([high[k], high[next], low[next]]);
        face([high[k], high[next], apex]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The survey's trees (the bake's `country.rs`) stand 2.5 m off every road for cars'
    /// edge, out of water, forest and houses, and their trunks are obstacles.
    #[test]
    fn the_open_countrys_trees_keep_out_and_are_obstacles() {
        let terrain = Terrain::baked();
        let country: Vec<Vec2> = (terrain.plants.iter())
            .filter(|p| {
                matches!(
                    p.kind,
                    PlantKind::Broadleaf | PlantKind::Fruit | PlantKind::Bank | PlantKind::Conifer
                )
            })
            .map(|p| p.at)
            .collect();
        println!("{} trees in the open country", country.len());
        assert!(country.len() > 5000);
        let square = |p: Vec2| (p / 32.0).floor().as_ivec2();
        let mut near: std::collections::HashMap<IVec2, Vec<(usize, usize)>> = Default::default();
        for (r, road) in terrain
            .roads
            .iter()
            .enumerate()
            .filter(|(_, r)| r.for_cars())
        {
            let reach = Vec2::splat(road.widest() / 2.0 + 3.0);
            for i in 0..road.points.len() - 1 {
                let (a, b) = (road.points[i], road.points[i + 1]);
                let (lo, hi) = (square(a.min(b) - reach), square(a.max(b) + reach));
                for x in lo.x..=hi.x {
                    for z in lo.y..=hi.y {
                        near.entry(IVec2::new(x, z)).or_default().push((r, i));
                    }
                }
            }
        }
        for &p in &country {
            assert!(
                !matches!(
                    terrain.land_class(p.x, p.y),
                    SCRUB | FOREST | crate::terrain::format::class::WATER
                ),
                "{p}"
            );
            assert!(
                terrain.water(p.x, p.y).is_none(),
                "a tree in the water at {p}"
            );
            for &(r, i) in near.get(&square(p)).into_iter().flatten() {
                let road = &terrain.roads[r];
                let (a, b) = (road.points[i], road.points[i + 1]);
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                let half = road
                    .width_at(road.along[i])
                    .max(road.width_at(road.along[i + 1]))
                    / 2.0;
                assert!(
                    p.distance(a + (b - a) * t) > half + 2.5 - 0.05,
                    "a tree at {p}"
                );
            }
        }
        for building in &terrain.buildings {
            let o = &building.outline;
            let (lo, hi) = o.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
                (lo.min(*p), hi.max(*p))
            });
            for &p in country
                .iter()
                .filter(|p| p.cmpge(lo - 2.0).all() && p.cmple(hi + 2.0).all())
            {
                // Even-odd: a tree inside the outline crosses an odd number of its edges
                // to its right.
                let crossings = (0..o.len())
                    .filter(|&i| {
                        let (a, b) = (o[i], o[(i + 1) % o.len()]);
                        (a.y > p.y) != (b.y > p.y)
                            && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
                    })
                    .count();
                assert!(crossings % 2 == 0, "a tree in a house at {p}");
            }
        }
        // Their trunks are in the obstacle grid.
        let obstacles = crate::obstacles::build(&terrain);
        let trunks: std::collections::HashSet<[i32; 2]> = (obstacles.keyed().into_iter())
            .map(|(_, b)| (b.center * 10.0).round().as_ivec2().to_array())
            .collect();
        for p in &country {
            assert!(
                trunks.contains(&(*p * 10.0).round().as_ivec2().to_array()),
                "{p}"
            );
        }
    }

    /// `Trees::Simple`'s are the trees the game always had, to the bit: a sum over all of
    /// Gerach's, recorded before there were others (a re-bake that moves trees or their
    /// ground needs it recorded again).
    #[test]
    fn the_simple_trees_are_as_ever() {
        let terrain = Terrain::baked();
        let forest = Forest::new(&terrain);
        let mut sum = 0xcbf2_9ce4_8422_2325u64;
        for index in 0..terrain.chunk_count() {
            let mut out = TreeMesh::default();
            forest.mesh(&terrain, index, &mut out);
            let FlatMesh {
                positions,
                normals,
                colors,
                ..
            } = &out.mesh;
            let places = positions.iter().chain(normals).flatten();
            let rest = out.sway.iter().chain(&out.reach).flatten();
            for v in places.chain(colors.iter().flatten()).chain(rest) {
                sum = (sum ^ u64::from(v.to_bits())).wrapping_mul(0x100_0000_01b3);
            }
        }
        assert_eq!(sum, 0xd992_0960_c65b_0bb4, "{sum:#x}");
    }

    /// Every tree and bush of a chunk is in its trees mesh, whole (triangles by kind), and
    /// its vertices sway by their height on it: nothing at the trunk's foot, all at the
    /// top, the same share for each tree's vertices that coincide.
    #[test]
    fn trees_sway_from_their_feet_to_their_tops() {
        let terrain = Terrain::baked();
        let forest = Forest::new(&terrain);
        let triangles = |kind: Kind| match kind {
            Kind::Bush => 2 * SIDES,
            Kind::Spruce => 6 + SIDES,
            Kind::Broadleaf => 6 + 2 * SIDES,
            Kind::Fruit | Kind::Bank | Kind::Column => 6 + 4 * SIDES,
        };
        let (mut trees, mut kinds) = (0, std::collections::BTreeMap::new());
        for index in 0..terrain.chunk_count() {
            let mut mesh = TreeMesh::default();
            forest.mesh(&terrain, index, &mut mesh);
            let n = mesh.mesh.positions.len();
            assert_eq!((mesh.sway.len(), mesh.reach.len()), (n, n));
            let mut first = 0;
            for tree in forest.trees(&terrain, index) {
                let count = 3 * triangles(tree.kind);
                let range = first..first + count;
                first += count;
                let heights: Vec<f32> = mesh.sway[range.clone()].iter().map(|s| s[0]).collect();
                let top = heights.iter().copied().fold(0.0, f32::max);
                assert!((top - 1.0).abs() < 1e-4, "{:?} tops at {top}", tree.kind);
                let (reach, _) = tree.kind.sway();
                for (p, (sway, far)) in (mesh.mesh.positions[range.clone()].iter())
                    .zip(mesh.sway[range.clone()].iter().zip(&mesh.reach[range]))
                {
                    // The trunk's foot (sunk into the ground) and a bush's bottom don't move.
                    if p[1] <= tree.ground.y + 1e-4 {
                        assert_eq!(sway[0], 0.0);
                    }
                    assert!((0.0..=1.0).contains(&sway[0]) && (0.0..1.0).contains(&sway[1]));
                    assert_eq!(far[0], reach * tree.size);
                }
                trees += 1;
                *kinds.entry(format!("{:?}", tree.kind)).or_insert(0) += 1;
            }
            assert_eq!(first, n, "chunk {index}: vertices not of a tree");
        }
        println!("{trees} trees and bushes: {kinds:?}");
        assert!(trees > 5000);
        // The tallest sway the most: at most ~0.3 m in a full gust (1.1 of the reach).
        let most = [
            Kind::Bush,
            Kind::Spruce,
            Kind::Broadleaf,
            Kind::Fruit,
            Kind::Bank,
            Kind::Column,
        ]
        .map(|k| k.sway().0 * 1.3 * 1.1)
        .into_iter()
        .fold(0.0, f32::max);
        assert!(most < 0.35, "{most}");
    }

    #[test]
    fn trees_grow_in_forest_and_keep_off_roads() {
        let terrain = Terrain::baked();
        let forest = Forest::new(&terrain);
        let trees: Vec<Vec2> = (0..terrain.chunk_count())
            .flat_map(|index| forest.positions(&terrain, index))
            .map(|(p, _)| p)
            .collect();
        println!("{} trees and bushes", trees.len());
        assert!(trees.len() > 1000);
        // The road segments by 32 m square (each in every square it comes near).
        let square = |p: Vec2| (p / 32.0).floor().as_ivec2();
        let mut near: std::collections::HashMap<IVec2, Vec<(Vec2, Vec2, f32)>> = Default::default();
        for road in &terrain.roads {
            let reach = Vec2::splat(road.widest() / 2.0 + CLEARANCE);
            for pair in road.points.windows(2) {
                let (lo, hi) = (
                    square(pair[0].min(pair[1]) - reach),
                    square(pair[0].max(pair[1]) + reach),
                );
                for x in lo.x..=hi.x {
                    for z in lo.y..=hi.y {
                        near.entry(IVec2::new(x, z)).or_default().push((
                            pair[0],
                            pair[1],
                            road.widest(),
                        ));
                    }
                }
            }
        }
        for p in trees {
            assert!(matches!(terrain.land_class(p.x, p.y), SCRUB | FOREST));
            for &(a, b, width) in near.get(&square(p)).into_iter().flatten() {
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                assert!(p.distance(a + (b - a) * t) > width / 2.0 + CLEARANCE);
            }
        }
    }
}
