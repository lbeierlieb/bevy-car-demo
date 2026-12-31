//! Water on the map: lakes' levels (baked per vertex, chunk by chunk) and waterways'
//! surfaces (baked per point; their beds are carved into the heights by the bake, as
//! wide as `reach` says), what lies under them (`Terrain::water`, for wading), and the
//! surface's mesh per chunk (drawn by `water.rs` with its own material).

use bevy::prelude::*;

use super::format::{self, class::WATER};
use super::mesh::LAND;
use super::{FlatMesh, RoadKind, Terrain, smoothstep, uncovered};

/// The deepest any water gets (m), as the bake makes it.
pub const MAX_DEPTH: f32 = format::water::MAX_DEPTH as f32;
/// A ditch's depth (m), the least a waterway has.
const LEAST_DEPTH: f32 = format::water::LEAST_DEPTH as f32;
/// Banks rise this much per metre at most.
const BANK: f32 = format::water::BANK as f32;
// The bake's numbers as `f32` are the numbers themselves.
const _: () = assert!(MAX_DEPTH == 0.5 && LEAST_DEPTH == 0.25 && BANK == 0.12);
/// How far the surface is drawn beyond the waterline, onto the banks (m): the wet band
/// (the shader fades it out by 0.35 m).
const INTO_BANKS: f32 = 0.4;
/// Over the water the surface is draped this far over the land where that's near or over
/// the level (m; a lake's beach, a waterway's banks), at most `DRAPE_TOP` over the level
/// (a waterway's inside its reach `STREAM_TOP`: a stream mapped through a hill stays
/// under it); on the banks (the wet band) it lies this far over the land. Every triangle
/// of the surface lies within one of the ground's (`FINE`), so it never dips under it.
const DRAPE: f32 = 0.06;
const DRAPE_TOP: f32 = 0.12;
const STREAM_TOP: f32 = 0.35;
/// A lake's cell is drawn where it's at most this far over the level (m; its wet band
/// fades out by 0.04 m).
const DRY: f32 = 0.06;
/// The bed's colour under the water (mud), from `BED_FROM` under the waterline (m; above
/// it the land keeps its own: the ground's triangles are 2 m, so mud at a vertex just
/// under it would smear up the bank) to fully at `BED_BELOW`.
pub(super) const BED: Vec3 = Vec3::new(0.30, 0.28, 0.19);
const BED_FROM: f32 = 0.05;
const BED_BELOW: f32 = 0.15;
/// Ground this far beyond a waterway's reach (m) is its bank: never bare earth, however
/// steep (`Terrain::bank_up`).
pub(super) const BANKS: f32 = 2.5;
/// How fast waterways flow (m/s), for the ripples; foaming water up to `FOAM_SPEED`
/// faster (the shader draws foam by the speed).
const FLOW: f32 = 0.35;
const FOAM_SPEED: f32 = 1.6;
/// Foam where the surface falls this much (m, from none to full) from `FOAM_SLOPE`
/// upstream to `FOAM_BELOW` downstream (m): on a weir's slope; at its foot, up to
/// `FOAM_ABOVE` below its top, `FOAM_FOOT` as much.
const FOAM_DROP: (f32, f32) = (0.3, 0.7);
const FOAM_SLOPE: f32 = 0.7;
const FOAM_ABOVE: f32 = 2.5;
const FOAM_BELOW: f32 = 0.5;
const FOAM_FOOT: f32 = 0.5;
/// Near waterways the surface's vertices are this many to a ground cell's side (so a
/// lake's or waterway's triangles each lie within one of the ground's, the smaller cells
/// split along the same diagonal as the ground cell they're in): 1 m apart.
const FINE: usize = 2;

/// A waterway's depth from its mapped width, and how far from its centre line its bed
/// reaches (m): the bake's sums (`format.rs`).
pub use format::water::bed_f32::{depth, reach};

/// A chunk's lake: per vertex (the chunk's full-detail grid, row-major) the level (NaN:
/// none; read for every vertex of a lake's chunk's ground, so as `f32`) and how far it is
/// from the shore (m; as the file has it). The vertices around a lake's cells (its ring) have its level too: its bed
/// follows the lake's mapped outline, which may lie beyond its cells (see the bake's
/// `water.rs`).
#[derive(Clone)]
pub struct LakeChunk {
    /// Metres above the map's base (NaN: none).
    pub(super) levels: Vec<f32>,
    /// Half metres.
    pub(super) shore: Vec<u8>,
}

impl LakeChunk {
    /// Vertex `v`'s level (m; NaN: none).
    pub fn level(&self, v: usize) -> f32 {
        self.levels[v]
    }

    /// How far vertex `v` is from the shore (m).
    pub fn shore(&self, v: usize) -> f32 {
        f32::from(self.shore[v]) / 2.0
    }
}

/// How much the ground at the height `y` is a water's bed (0 to 1) under its `level`.
pub(super) fn bed_under(level: f32, y: f32) -> f32 {
    ((level - y - BED_FROM) / (BED_BELOW - BED_FROM)).clamp(0.0, 1.0)
}

/// The water's surface somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    pub level: f32,
}

/// A segment of a waterway, as the water sees it.
#[derive(Clone, Copy)]
struct Way {
    a: Vec2,
    b: Vec2,
    /// The surface's height at `a` and `b`.
    levels: [f32; 2],
    reach: f32,
    depth: f32,
}

impl Way {
    /// How far inside the bed's reach `p` is (m; negative beyond it) and the surface's
    /// height there.
    fn at(&self, p: Vec2) -> (f32, f32) {
        let ab = self.b - self.a;
        let t = ((p - self.a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
        let shore = self.reach - self.a.lerp(self.b, t).distance(p);
        (
            shore,
            self.levels[0] + (self.levels[1] - self.levels[0]) * t,
        )
    }

    /// Downstream (heights never rise along a way).
    fn along(&self) -> Vec2 {
        (self.b - self.a).normalize_or_zero()
    }
}

impl Terrain {
    /// A lake chunk's value per vertex at (x, z) on the cell's triangle there (as `land`
    /// splits it), from `values`; `None` off the lakes.
    fn lake_value(&self, x: f32, z: f32, value: impl Fn(&LakeChunk, usize) -> f32) -> Option<f32> {
        let index = self.chunk_at(Vec2::new(x, z));
        let lake = self.lakes.get(index)?.as_deref()?;
        let (lo, _) = self.chunk_bounds(index);
        let n = self.chunk_cells;
        let gx = ((x - lo.x) / self.cell).clamp(0.0, n as f32 - 1e-3);
        let gz = ((z - lo.y) / self.cell).clamp(0.0, n as f32 - 1e-3);
        let (ix, iz) = (gx as usize, gz as usize);
        let (cx, cz) = (index % self.chunks_x(), index / self.chunks_x());
        let value = on_cell(
            |v| value(lake, v),
            n + 1,
            (ix, iz),
            self.splits_bc(cx * n + ix, cz * n + iz),
            Vec2::new(gx.fract(), gz.fract()),
        );
        (!value.is_nan()).then_some(value)
    }

    /// The lake's level at (x, z), if it's in a lake's cell.
    fn lake_level(&self, x: f32, z: f32) -> Option<f32> {
        if self.land_class(x, z) != WATER {
            return None;
        }
        self.lake_value(x, z, LakeChunk::level)
    }

    /// The waterway's segment `i` of road `r`, unless it's not a waterway or lies in a
    /// lake (both ends in its cells: there the lake is the water).
    fn way(&self, r: usize, i: usize) -> Option<Way> {
        let road = self.roads.get(r)?;
        if road.kind != RoadKind::Water {
            return None;
        }
        let (a, b) = (road.points[i], road.points[i + 1]);
        if self.lake_level(a.x, a.y).is_some() && self.lake_level(b.x, b.y).is_some() {
            return None;
        }
        Some(Way {
            a,
            b,
            levels: [road.heights[i], road.heights[i + 1]],
            reach: reach(road.width),
            depth: depth(road.width),
        })
    }

    /// The water over (x, z), if any: a lake's level, else the lowest surface of the
    /// waterways whose beds reach there; none on a road (a ford is dry: the road's on
    /// top).
    pub fn water(&self, x: f32, z: f32) -> Option<Water> {
        let p = Vec2::new(x, z);
        let level = self.level(p)?;
        (!self.under_road(p, 0.0)).then_some(Water { level })
    }

    /// The water's level at `p`, roads or not (see `water_here`).
    pub(super) fn level(&self, p: Vec2) -> Option<f32> {
        let ways = self.road_grid.near(p);
        let ways = ways.filter_map(|(r, i)| self.way(r as usize, i as usize));
        self.water_here(p, ways).level
    }

    /// The water at `p` from the lake there and the waterways `ways` (all those whose
    /// beds may reach there). Its level is a lake's in its cells, else the lowest of the
    /// waterways whose beds reach there, or a lake's around its cells (its ring) if that's
    /// higher; the mesh draws the same (`water_mesh`).
    fn water_here(&self, p: Vec2, ways: impl Iterator<Item = Way>) -> Here {
        let lake = self.lake_value(p.x, p.y, LakeChunk::level);
        let core = lake.is_some() && self.land_class(p.x, p.y) == WATER;
        let mut here = Here {
            level: None,
            lake,
            core,
            nearest: None,
        };
        if core {
            here.level = lake;
            return here;
        }
        let mut stream: Option<f32> = None;
        for way in ways {
            let (shore, level) = way.at(p);
            if shore > 0.0 {
                stream = Some(stream.map_or(level, |l| l.min(level)));
            }
            if here.nearest.is_none_or(|(best, _)| shore > best) {
                here.nearest = Some((shore, way));
            }
        }
        here.level = match (lake, stream) {
            (Some(lake), Some(stream)) => Some(lake.max(stream)),
            (lake, stream) => lake.or(stream),
        };
        here
    }

    /// A chunk's ground (`mesh`) under the water coloured as its bed (`BED`), per
    /// vertex, blending into the land's own colour at the waterline: grass right down to
    /// the water, mud only under it.
    pub fn wet_ground(&self, mesh: &mut FlatMesh) {
        for (position, color) in mesh.positions.iter().zip(&mut mesh.colors) {
            // (Land drawn in detail has its bed from `detail_ground`.)
            if color[3] >= LAND {
                continue;
            }
            if let Some(t) = self.bed(Vec3::from_array(*position)) {
                let mixed = Vec4::from_array(*color).lerp(BED.extend(1.0), t);
                // (Its own colour: no class of the villages' ground, `village_alpha`.)
                *color = mixed.truncate().extend(1.0).to_array();
            }
        }
    }

    /// How much the ground at `p` is a water's bed (over 0, to 1), if it lies under one.
    pub(super) fn bed(&self, p: Vec3) -> Option<f32> {
        let under = bed_under(self.level(p.xz())?, p.y);
        (under > 0.0).then_some(under)
    }

    /// How a ground triangle `tri` facing up by `up` (its normal's y) is coloured: as it
    /// is, but on a bank flat (grass), not steep (`land_color` gives steep natural slopes
    /// bare earth: where a waterway's carved bank meets steeper land, the ground's 2 m
    /// triangles would show as earth-coloured patches beside it). A bank is a lake's
    /// cells and their ring, and `BANKS` beyond a waterway's reach.
    pub(super) fn bank_up(&self, tri: [Vec3; 3], up: f32) -> f32 {
        if up >= super::STEEP {
            return up;
        }
        let p = (tri[0] + tri[1] + tri[2]).xz() / 3.0;
        let near = |p: Vec2| {
            self.lake_value(p.x, p.y, LakeChunk::level).is_some()
                || self
                    .road_grid
                    .near(p)
                    .filter_map(|(r, i)| self.way(r as usize, i as usize))
                    .any(|way| way.at(p).0 > -BANKS)
        };
        if tri.iter().any(|v| near(v.xz())) || near(p) {
            1.0
        } else {
            up
        }
    }

    /// How deep something on the ground at (x, z), at height `ground`, stands in water
    /// (m; 0 out of it).
    pub fn wading(&self, x: f32, z: f32, ground: f32) -> f32 {
        self.water(x, z).map_or(0.0, |water| {
            (water.level - ground).clamp(0.0, 2.0 * MAX_DEPTH)
        })
    }

    /// The water's surface in one chunk, not where a road covers it: per ground cell, a
    /// lake's cell (or one of its ring) at its levels as two triangles; near a waterway
    /// `FINE` × `FINE` smaller cells, each vertex at the water there (`water_here`, the
    /// same as the physics'), coloured by how far it is from the waterline of all the
    /// water around (`look`), so waterways meet each other and lakes without a seam and no
    /// spot is drawn twice.
    pub fn water_mesh(&self, index: usize, mesh: &mut WaterMesh) {
        let (lo, hi) = self.chunk_bounds(index);
        let covered = self.covered_in(lo - 8.0, hi + 8.0, |_| true);
        let lake = self.lakes[index].as_deref();
        let n = self.chunk_cells;
        // The waterways whose surface (or foam lookups) may reach into the chunk.
        let margin = Vec2::splat(self.cell + INTO_BANKS + FOAM_ABOVE);
        let ways: Vec<Way> = {
            let mut found: Vec<(u32, u32)> =
                self.road_grid.in_box(lo - margin, hi + margin).collect();
            found.sort_unstable();
            found.dedup();
            (found.into_iter())
                .filter_map(|(r, i)| self.way(r as usize, i as usize))
                .filter(|way| {
                    let (a, b) = (way.a.min(way.b), way.a.max(way.b));
                    let reach = Vec2::splat(way.reach) + margin;
                    a.x - reach.x < hi.x
                        && a.y - reach.y < hi.y
                        && b.x + reach.x > lo.x
                        && b.y + reach.y > lo.y
                })
                .collect()
        };
        let (cx, cz) = (index % self.chunks_x(), index / self.chunks_x());
        for j in 0..n {
            for i in 0..n {
                let corner = lo + Vec2::new(i as f32, j as f32) * self.cell;
                let middle = corner + self.cell / 2.0;
                let bc = self.splits_bc(cx * n + i, cz * n + j);
                // The waterways near enough for this cell (and its foam).
                let near: Vec<Way> = (ways.iter())
                    .filter(|way| way.at(middle).0 > -(INTO_BANKS + self.cell * 0.71 + FOAM_ABOVE))
                    .copied()
                    .collect();
                let levels = lake.and_then(|lake| {
                    let v = |di: usize, dj: usize| lake.level((j + dj) * (n + 1) + i + di);
                    let levels = [v(0, 0), v(1, 0), v(0, 1), v(1, 1)];
                    levels.iter().all(|l| !l.is_nan()).then_some(levels)
                });
                let core = levels.is_some() && self.land_class(middle.x, middle.y) == WATER;
                let reached = near
                    .iter()
                    .any(|way| way.at(middle).0 > -(INTO_BANKS + self.cell * 0.71));
                if core || !reached {
                    if let (Some(levels), Some(lake)) = (levels, lake) {
                        self.lake_cell(lake, (i, j, bc), corner, levels, &covered, mesh);
                    }
                    continue;
                }
                // Finer, each vertex at the water there; foam only where the levels
                // around differ enough.
                let (low, high) = (near.iter().flat_map(|way| way.levels))
                    .chain(levels.into_iter().flatten())
                    .fold((f32::MAX, f32::MIN), |(lo, hi), l| (lo.min(l), hi.max(l)));
                let falls = high - low > FOAM_DROP.0;
                let step = self.cell / FINE as f32;
                let side = FINE + 1;
                let looks: Vec<Option<Vertex>> = (0..side * side)
                    .map(|k| {
                        let p = corner + Vec2::new((k % side) as f32, (k / side) as f32) * step;
                        self.look(p, &near, falls)
                    })
                    .collect();
                for fj in 0..FINE {
                    for fi in 0..FINE {
                        let v = |di: usize, dj: usize| looks[(fj + dj) * side + fi + di];
                        let (Some(a), Some(b), Some(c), Some(d)) =
                            (v(0, 0), v(1, 0), v(0, 1), v(1, 1))
                        else {
                            continue;
                        };
                        if [a, b, c, d].iter().all(|v| v.color[2] < -INTO_BANKS) {
                            continue;
                        }
                        mesh.quad([a, b, c, d], bc, &covered);
                    }
                }
            }
        }
    }

    /// A cell of a lake (or its ring, away from waterways) at its corners' levels: two
    /// triangles split as the ground cell (along b–c if `bc`), if it's wet or nearly.
    fn lake_cell(
        &self,
        lake: &LakeChunk,
        (i, j, bc): (usize, usize, bool),
        corner: Vec2,
        levels: [f32; 4],
        covered: &[Vec<Vec2>],
        mesh: &mut WaterMesh,
    ) {
        let n = self.chunk_cells;
        let shore = |di: usize, dj: usize| lake.shore((j + dj) * (n + 1) + i + di);
        let offsets = [(0, 0), (1, 0), (0, 1), (1, 1)];
        let vertices = offsets.map(|(di, dj)| {
            let p = corner + Vec2::new(di as f32, dj as f32) * self.cell;
            let level = levels[dj * 2 + di];
            let land = self.land(p.x, p.y).0;
            let depth = level - land;
            Vertex {
                position: Vec3::new(p.x, draped(level, land, DRAPE_TOP), p.y),
                color: [0.0, 0.0, depth / BANK, depth],
                uv: [0.0; 2],
                uv_b: [shore(di, dj), 0.0],
            }
        });
        if vertices.iter().all(|v| v.color[3] < -DRY) {
            return;
        }
        mesh.quad(vertices, bc, covered);
    }

    /// The surface's vertex at `p` near the waterways `near` (see `water_here`; none if
    /// no water is there or near), with foam if the water `falls` around there.
    fn look(&self, p: Vec2, near: &[Way], falls: bool) -> Option<Vertex> {
        let here = self.water_here(p, near.iter().copied());
        let nearest = here.nearest.filter(|_| !here.core);
        // Beyond every reach: the nearest waterway's level, for the wet band.
        let level = here.level.or(nearest.map(|(_, way)| way.at(p).1))?;
        let land = self.land(p.x, p.y).0;
        let depth = level - land;
        // How far from the waterline (m; negative on the bank): a waterway's from its
        // reach, a lake's from its depth; the wetter of the two.
        let lake_edge = here.lake.map(|_| depth / BANK);
        let stream_edge = nearest.map(|(shore, _)| shore);
        let edge = match (lake_edge, stream_edge) {
            (Some(a), Some(b)) => a.max(b),
            (a, b) => a.or(b)?,
        };
        // How much it's a waterway (clear, flowing) rather than a lake: fading out into a
        // lake as it gets deeper.
        let stream = match (nearest, here.lake) {
            (None, _) => 0.0,
            (Some(_), None) => 1.0,
            (Some((shore, _)), Some(_)) => {
                smoothstep((shore + 0.5) / 1.0) * (1.0 - smoothstep(depth / 0.2))
            }
        };
        let y = if edge < 0.0 {
            land + DRAPE
        } else {
            let top = if stream_edge.is_some_and(|s| s >= 0.0) {
                STREAM_TOP
            } else {
                DRAPE_TOP
            };
            draped(level, land, top)
        };
        let shore = here
            .lake
            .and_then(|_| self.lake_value(p.x, p.y, LakeChunk::shore));
        let (flow, way) = match nearest {
            Some((_, way)) => {
                // Foam where the surface falls steeply along any waterway here: on the
                // slope and at its foot (where a ditch falls into a river, in the river).
                let at = |q: Vec2| self.water_here(q, near.iter().copied()).level;
                let foam = (near.iter())
                    .filter(|other| falls && other.at(p).0 > -INTO_BANKS)
                    .map(|other| {
                        let along = other.along();
                        let Some(below) = at(p + along * FOAM_BELOW) else {
                            return 0.0;
                        };
                        let foam = |above: Option<f32>| {
                            above.map_or(0.0, |above| {
                                let drop = above - below - FOAM_DROP.0;
                                smoothstep(drop / (FOAM_DROP.1 - FOAM_DROP.0))
                            })
                        };
                        let slope = foam(at(p - along * FOAM_SLOPE));
                        slope.max(FOAM_FOOT * foam(at(p - along * FOAM_ABOVE)))
                    })
                    .fold(0.0, f32::max);
                let flow = way.along() * (FLOW + FOAM_SPEED * foam) * stream;
                (flow, [way.reach, way.depth])
            }
            None => (Vec2::ZERO, [0.0; 2]),
        };
        Some(Vertex {
            position: Vec3::new(p.x, y, p.y),
            color: [flow.x, flow.y, edge, depth],
            uv: way,
            uv_b: [shore.unwrap_or(0.0), stream],
        })
    }
}

/// The water at a point (`Terrain::water_here`).
struct Here {
    level: Option<f32>,
    /// A lake's level there (its cells or its ring), and whether it's one of its cells.
    lake: Option<f32>,
    core: bool,
    /// The waterway reaching farthest past the point (how far, negative if none reaches).
    nearest: Option<(f32, Way)>,
}

/// A value per vertex of a grid `stride` vertices across, on the cell (`i`, `j`)'s
/// triangle at `t` (0..1 across the cell; split along its b–c diagonal if `bc`, else a–d,
/// as the ground's: `Terrain::splits_bc`).
fn on_cell(
    values: impl Fn(usize) -> f32,
    stride: usize,
    (i, j): (usize, usize),
    bc: bool,
    t: Vec2,
) -> f32 {
    let v = |i: usize, j: usize| values(j * stride + i);
    let corners = [v(i, j), v(i + 1, j), v(i, j + 1), v(i + 1, j + 1)];
    super::on_cell_triangles(corners, bc, t.x, t.y)
}

/// A vertex of the water's surface over land at `land`: at the water's `level`, or draped
/// over the land near or over it, at most `top` over the level (see `DRAPE`).
fn draped(level: f32, land: f32, top: f32) -> f32 {
    (land + DRAPE).min(level + top).max(level)
}

/// A vertex of the water's surface (see `WaterMesh`).
#[derive(Clone, Copy)]
struct Vertex {
    position: Vec3,
    color: [f32; 4],
    uv: [f32; 2],
    uv_b: [f32; 2],
}

/// The water's surface as triangles. Per vertex: in the colour attribute its flow (m/s,
/// x and z; faster where it foams), how far from the waterline (m, negative on the bank)
/// and how deep (m; negative over a bank); in the first UV the nearest waterway's reach
/// and its bed's depth (m; 0 on lakes: the shader ripples narrow water finer and tints a
/// waterway by its bed's shape, smoother than the ground's 2 m triangles); in the second
/// a lake's distance from its shore (m) and how much it's a waterway (1) rather than a
/// lake (0).
#[derive(Default)]
pub struct WaterMesh {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    uvs: Vec<[f32; 2]>,
    uvs_b: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl WaterMesh {
    fn push(&mut self, v: Vertex) -> u32 {
        self.positions.push(v.position.to_array());
        self.colors.push(v.color);
        self.uvs.push(v.uv);
        self.uvs_b.push(v.uv_b);
        self.positions.len() as u32 - 1
    }

    /// A cell from its corners (low x low z, high x low z, low x high z, high x high z) as
    /// two triangles split as the ground's (along b–c if `bc`), facing up, but for what
    /// roads cover.
    fn quad(&mut self, [a, b, c, d]: [Vertex; 4], bc: bool, covered: &[Vec<Vec2>]) {
        let flat = [a, b, c, d].map(|v| v.position.xz());
        let (lo, hi) = (flat[0].min(flat[3]), flat[0].max(flat[3]));
        let touched = covered.iter().any(|q| {
            let (qa, qb) = super::bounds(q);
            qa.x < hi.x && qa.y < hi.y && qb.x > lo.x && qb.y > lo.y
        });
        if !touched {
            let k = [a, b, c, d].map(|v| self.push(v));
            self.indices
                .extend(super::cell_triangles(k, bc).into_iter().flatten());
            return;
        }
        for tri in super::cell_triangles([a, b, c, d], bc) {
            let positions = tri.map(|v| v.position);
            uncovered(positions, covered, |[p, mut q, mut r]| {
                if (q - p).cross(r - p).y < 0.0 {
                    (q, r) = (r, q);
                }
                let k = [p, q, r].map(|p| self.push(interpolated(&tri, p)));
                self.indices.extend(k);
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn vertices(&self) -> usize {
        self.positions.len()
    }

    /// Its triangles, each corner with how far inside the waterline it is (m, negative on
    /// the bank).
    pub(super) fn wets(&self) -> impl Iterator<Item = [(Vec2, f32); 3]> {
        (self.indices.as_chunks::<3>().0.iter()).map(|tri| {
            tri.map(|v| {
                let v = v as usize;
                (Vec3::from_array(self.positions[v]).xz(), self.colors[v][2])
            })
        })
    }

    /// The mesh with its vertices relative to `origin` (for an entity placed there).
    pub fn build_around(mut self, origin: Vec3) -> Mesh {
        use bevy::asset::RenderAssetUsages;
        use bevy::mesh::{Indices, PrimitiveTopology};
        for p in &mut self.positions {
            *p = (Vec3::from_array(*p) - origin).to_array();
        }
        let count = self.positions.len();
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; count])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.uvs_b)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// The vertex at `p` (on the triangle's plane) with the triangle's attributes there.
fn interpolated(tri: &[Vertex; 3], p: Vec3) -> Vertex {
    let [a, b, c] = tri.map(|v| v.position.xz());
    let det = (b - a).perp_dot(c - a);
    let q = p.xz() - a;
    let (u, v) = if det.abs() < 1e-12 {
        (0.0, 0.0)
    } else {
        (q.perp_dot(c - a) / det, (b - a).perp_dot(q) / det)
    };
    let mut out = tri[0];
    let mix = |x: f32, y: f32, z: f32| x + (y - x) * u + (z - x) * v;
    out.position = p;
    for k in 0..4 {
        out.color[k] = mix(tri[0].color[k], tri[1].color[k], tri[2].color[k]);
    }
    for k in 0..2 {
        out.uv[k] = mix(tri[0].uv[k], tri[1].uv[k], tri[2].uv[k]);
        out.uv_b[k] = mix(tri[0].uv_b[k], tri[1].uv_b[k], tri[2].uv_b[k]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_waterways_meet_each_spot_is_drawn_once_at_the_waters_level() {
        // Two streams meeting in a village of Gerach.
        let terrain = Terrain::baked();
        let junction = Vec2::new(2687.0, -4055.0);
        let mut chunks: Vec<usize> = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
            .map(|(x, z)| terrain.chunk_at(junction + Vec2::new(x, z) * 10.0))
            .to_vec();
        chunks.sort_unstable();
        chunks.dedup();
        let mut triangles: Vec<[Vec3; 3]> = Vec::new();
        for index in chunks {
            let mut mesh = WaterMesh::default();
            terrain.water_mesh(index, &mut mesh);
            triangles.extend(
                (mesh.indices.chunks(3))
                    .map(|k| [0, 1, 2].map(|n| Vec3::from_array(mesh.positions[k[n] as usize]))),
            );
        }
        let mut wet = 0;
        for j in 0..80 {
            for i in 0..80 {
                // Off the cells' lines and diagonals.
                let off = Vec2::new(0.0123, 0.0571);
                let p = junction + Vec2::new(i as f32, j as f32) * 0.25 - 10.0 + off;
                let over: Vec<&[Vec3; 3]> = (triangles.iter())
                    .filter(|[a, b, c]| {
                        let side = |u: Vec3, v: Vec3| (v.xz() - u.xz()).perp_dot(p - u.xz());
                        let s = [side(*a, *b), side(*b, *c), side(*c, *a)];
                        s.iter().all(|&s| s > 0.0) || s.iter().all(|&s| s < 0.0)
                    })
                    .collect();
                assert!(over.len() <= 1, "{p} is drawn {} times", over.len());
                // In the water (not at its edge, nor by a road: a ford's is cut along the
                // road's drawn outline), the surface is at the physics' level.
                let Some(water) = terrain.water(p.x, p.y) else {
                    continue;
                };
                if water.level - terrain.land(p.x, p.y).0 < 0.2 || terrain.under_road(p, -1.0) {
                    continue;
                }
                let [a, b, c] = **over.first().expect("water drawn");
                let (e1, e2, q) = (b.xz() - a.xz(), c.xz() - a.xz(), p - a.xz());
                let det = e1.perp_dot(e2);
                let (u, v) = (q.perp_dot(e2) / det, e1.perp_dot(q) / det);
                let y = a.y + (b.y - a.y) * u + (c.y - a.y) * v;
                assert!((y - water.level).abs() < DRAPE, "{p}: {y} {}", water.level);
                wet += 1;
            }
        }
        assert!(wet > 200, "{wet}");
    }
}
