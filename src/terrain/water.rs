//! Water on the map: lakes' levels (baked per vertex, chunk by chunk) and waterways'
//! surfaces (baked per point; their beds are carved into the heights by the bake, as
//! wide as `reach` says), what lies under them (`Terrain::water`, for wading), and the
//! surface's mesh per chunk (drawn by `water.rs` with its own material).

use bevy::prelude::*;

use super::{FlatMesh, RoadKind, Strip, Terrain, uncovered};

/// The deepest any water gets (m), as the bake makes it.
pub const MAX_DEPTH: f32 = 0.5;
/// A ditch's depth (m), the least a waterway has.
const LEAST_DEPTH: f32 = 0.25;
/// Banks rise this much per metre at most.
const BANK: f32 = 0.12;
/// Land use class of lakes (see `tools/bake`).
pub const WATER: u8 = 9;
/// How far a waterway's surface is drawn beyond its bed's reach, into the banks (m): the
/// wet band on the bank (see `DRAPE`).
const INTO_BANKS: f32 = 0.4;
/// Where the land is near or over the water's level (a waterway's banks, a lake's beach),
/// the surface is draped this far over the land (m), at most `DRAPE_TOP` over the level:
/// the shader draws the wet band there, and the ground's 2 m triangles, which the
/// surface's own don't follow, don't poke through at the waterline (beyond, under the
/// land, it's hidden).
const DRAPE: f32 = 0.06;
const DRAPE_TOP: f32 = 0.12;
/// A lake's cell is drawn where it's at most this far over the level (m; its wet band
/// fades out by 0.04 m).
const DRY: f32 = 0.06;
/// The bed's colour under the water (mud), from `BED_FROM` under the waterline (m; above
/// it the land keeps its own: the ground's triangles are 2 m, so mud at a vertex just
/// under it would smear up the bank) to fully at `BED_BELOW`.
const BED: Vec3 = Vec3::new(0.30, 0.28, 0.19);
const BED_FROM: f32 = 0.05;
const BED_BELOW: f32 = 0.15;
/// How fast waterways flow (m/s), for the ripples.
const FLOW: f32 = 0.35;
/// Waterways' surfaces are drawn with vertices about this far apart across (m).
const ACROSS: f32 = 1.0;

/// A waterway's depth from its mapped width (as the bake's `water::depth`).
pub fn depth(width: f32) -> f32 {
    (LEAST_DEPTH + (width - 0.8) / (6.0 - 0.8) * (MAX_DEPTH - LEAST_DEPTH))
        .clamp(LEAST_DEPTH, MAX_DEPTH)
}

/// Half the width of a waterway's flat bottom (m; as the bake's `water::bottom`).
fn bottom(width: f32) -> f32 {
    (width / 2.0).max(0.5)
}

/// How far from its centre line a waterway's bed reaches (m; as the bake's
/// `water::reach`).
pub fn reach(width: f32) -> f32 {
    bottom(width) + depth(width) / BANK
}

/// A chunk's lake: per vertex (the chunk's full-detail grid, row-major) the level (NaN:
/// none) and how far it is from the shore (m). The vertices around a lake's cells (its
/// ring) have its level too: its bed follows the lake's mapped outline, which may lie
/// beyond its cells (see the bake's `water.rs`).
#[derive(Clone)]
pub struct LakeChunk {
    pub levels: Vec<f32>,
    pub shore: Vec<f32>,
}

/// The water's surface somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    pub level: f32,
}

impl Terrain {
    /// A lake chunk's value per vertex at (x, z) on the cell's triangle there (as `land`
    /// splits it), from `values`; `None` off the lakes.
    fn lake_value(&self, x: f32, z: f32, values: impl Fn(&LakeChunk) -> &[f32]) -> Option<f32> {
        let index = self.chunk_at(Vec2::new(x, z));
        let lake = self.lakes.get(index)?.as_deref()?;
        let (lo, _) = self.chunk_bounds(index);
        let n = self.chunk_cells;
        let gx = ((x - lo.x) / self.cell).clamp(0.0, n as f32 - 1e-3);
        let gz = ((z - lo.y) / self.cell).clamp(0.0, n as f32 - 1e-3);
        let (ix, iz) = (gx as usize, gz as usize);
        let (tx, tz) = (gx.fract(), gz.fract());
        let values = values(lake);
        let v = |i: usize, j: usize| values[j * (n + 1) + i];
        let (a, d) = (v(ix, iz), v(ix + 1, iz + 1));
        let value = if tx > tz {
            a + (v(ix + 1, iz) - a) * (tx - tz) + (d - v(ix + 1, iz)) * tz
        } else {
            a + (v(ix, iz + 1) - a) * (tz - tx) + (d - v(ix, iz + 1)) * tx
        };
        (!value.is_nan()).then_some(value)
    }

    /// The lake's level at (x, z), if it's in a lake's cell.
    fn lake_level(&self, x: f32, z: f32) -> Option<f32> {
        if self.land_class(x, z) != WATER {
            return None;
        }
        self.lake_value(x, z, |lake| &lake.levels)
    }

    /// The water over (x, z), if any: a lake's level, else the lowest surface of the
    /// waterways whose beds reach there; none on a road (a ford is dry: the road's on
    /// top).
    pub fn water(&self, x: f32, z: f32) -> Option<Water> {
        let p = Vec2::new(x, z);
        let level = self.level(p)?;
        (!self.under_road(p, 0.0)).then_some(Water { level })
    }

    /// The water's level at `p`, roads or not: a lake's in its cells, else the lowest of
    /// the waterways whose beds reach there, or a lake's around its cells (its ring) if
    /// that's higher.
    fn level(&self, p: Vec2) -> Option<f32> {
        let lake = self.lake_value(p.x, p.y, |lake| &lake.levels);
        if lake.is_some() && self.land_class(p.x, p.y) == WATER {
            return lake;
        }
        let stream = {
            let mut level: Option<f32> = None;
            for &(r, i) in self.road_grid.near(p) {
                let Some(road) = self.roads.get(r as usize) else {
                    continue;
                };
                if road.kind != RoadKind::Water {
                    continue;
                }
                let i = i as usize;
                let (a, b) = (road.points[i], road.points[i + 1]);
                let length = a.distance(b).max(1e-6);
                let t = ((p - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
                if a.lerp(b, t).distance(p) < reach(road.width) {
                    let here = road.heights[i] + (road.heights[i + 1] - road.heights[i]) * t;
                    level = Some(level.map_or(here, |l: f32| l.min(here)));
                }
            }
            level
        };
        match (lake, stream) {
            (Some(lake), Some(stream)) => Some(lake.max(stream)),
            (lake, stream) => lake.or(stream),
        }
    }

    /// A chunk's ground (`mesh`) under the water coloured as its bed (`BED`), per
    /// vertex, blending into the land's own colour at the waterline: grass right down to
    /// the water, mud only under it.
    pub fn wet_ground(&self, mesh: &mut FlatMesh) {
        for (position, color) in mesh.positions.iter().zip(&mut mesh.colors) {
            let [x, y, z] = *position;
            let Some(level) = self.level(Vec2::new(x, z)) else {
                continue;
            };
            let under = (level - y - BED_FROM) / (BED_BELOW - BED_FROM);
            if under > 0.0 {
                let t = under.min(1.0);
                let mixed = Vec4::from_array(*color).lerp(BED.extend(1.0), t);
                *color = mixed.to_array();
            }
        }
    }

    /// How deep something on the ground at (x, z), at height `ground`, stands in water
    /// (m; 0 out of it).
    pub fn wading(&self, x: f32, z: f32, ground: f32) -> f32 {
        self.water(x, z).map_or(0.0, |water| {
            (water.level - ground).clamp(0.0, 2.0 * MAX_DEPTH)
        })
    }

    /// The water's surface in one chunk: its lakes' cells at their levels, and the
    /// waterways whose segments start in it (`segments`, as `RoadRibbons` has them),
    /// reaching a little into their banks; not where a road covers it.
    pub fn water_mesh(&self, index: usize, segments: &[(usize, usize)], mesh: &mut WaterMesh) {
        let (lo, hi) = self.chunk_bounds(index);
        let covered = self.covered_in(lo - 8.0, hi + 8.0, |_| true);
        if let Some(lake) = self.lakes[index].as_deref() {
            let n = self.chunk_cells;
            let corner = |i: usize, j: usize| {
                let level = lake.levels[j * (n + 1) + i];
                let (x, z) = (lo.x + i as f32 * self.cell, lo.y + j as f32 * self.cell);
                let land = self.land(x, z).0;
                Vec3::new(x, draped(level, land), z)
            };
            let depth = |i: usize, j: usize| {
                let (x, z) = (lo.x + i as f32 * self.cell, lo.y + j as f32 * self.cell);
                lake.levels[j * (n + 1) + i] - self.land(x, z).0
            };
            for j in 0..n {
                for i in 0..n {
                    let (a, b) = (corner(i, j), corner(i + 1, j));
                    let (c, d) = (corner(i, j + 1), corner(i + 1, j + 1));
                    // The lake's cells and its ring, where it's wet or nearly (the wet band).
                    let corners = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)];
                    let wet = corners.iter().any(|&(i, j)| depth(i, j) > -DRY);
                    if [a, b, c, d].iter().any(|v| v.y.is_nan()) || !wet {
                        continue;
                    }
                    // The level and shore within this cell (its corners' values on its
                    // triangles, as `lake_value`).
                    let at = |values: &[f32], v: Vec3| {
                        let t = ((v.xz() - a.xz()) / self.cell).clamp(Vec2::ZERO, Vec2::ONE);
                        let value = |di: usize, dj: usize| values[(j + dj) * (n + 1) + i + di];
                        let (va, vd) = (value(0, 0), value(1, 1));
                        if t.x > t.y {
                            va + (value(1, 0) - va) * (t.x - t.y) + (vd - value(1, 0)) * t.y
                        } else {
                            va + (value(0, 1) - va) * (t.y - t.x) + (vd - value(0, 1)) * t.x
                        }
                    };
                    for tri in [[a, d, b], [a, c, d]] {
                        uncovered(tri, &covered, |tri| {
                            mesh.triangle(tri, [0.0; 2], |v| {
                                let (level, shore) = (at(&lake.levels, v), at(&lake.shore, v));
                                (shore, Vec2::ZERO, level - self.land(v.x, v.z).0)
                            });
                        });
                    }
                }
            }
        }
        for &(r, i) in segments {
            let road = &self.roads[r];
            if road.kind != RoadKind::Water {
                continue;
            }
            let (p, q) = (road.points[i], road.points[i + 1]);
            if self.lake_level(p.x, p.y).is_some() && self.lake_level(q.x, q.y).is_some() {
                continue;
            }
            let reach = reach(road.width);
            let half = reach + INTO_BANKS;
            let strip = Strip::new(self, r, i);
            // Across: the bed in even steps, then the waterline (`reach`) and the wet band.
            let inside = 2 * (reach / ACROSS).ceil().max(1.0) as usize;
            let offsets: Vec<f32> = std::iter::once(-half)
                .chain((0..=inside).map(|j| (2.0 * j as f32 / inside as f32 - 1.0) * reach))
                .chain(std::iter::once(half))
                .collect();
            let across = offsets.len() - 1;
            let flow = (q - p).normalize_or_zero() * FLOW;
            let row = |k: usize| -> Vec<Vec3> {
                let (point, level) = (road.points[i + k], road.heights[i + k]);
                // Square to the way here (mitred where it bends).
                let side = strip.side(i + k).normalize_or_zero();
                (offsets.iter())
                    .map(|&off| {
                        let at = point + side * off;
                        let land = self.land(at.x, at.y).0;
                        // Draped over the land where it's over the water (the ground's
                        // coarse triangles poke through near the waterline), under it
                        // where it falls away beyond the bed.
                        let y = if off.abs() < reach - 1e-3 || land > level - 0.01 {
                            draped(level, land)
                        } else {
                            land - 0.03
                        };
                        Vec3::new(at.x, y, at.y)
                    })
                    .collect()
            };
            let (near, far) = (row(0), row(1));
            // Signed distance from the waterline (negative on the bank) and depth.
            let look = |v: Vec3| {
                let (a, b) = (p, q);
                let length = a.distance(b).max(1e-6);
                let t = ((v.xz() - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
                let level = road.heights[i] + (road.heights[i + 1] - road.heights[i]) * t;
                let shore = reach - a.lerp(b, t).distance(v.xz());
                (shore, flow, level - self.land(v.x, v.z).0)
            };
            for j in 0..across {
                let (a, b, c, d) = (near[j], near[j + 1], far[j], far[j + 1]);
                for tri in [[a, b, c], [b, d, c]] {
                    uncovered(tri, &covered, |tri| {
                        mesh.triangle(tri, [reach, depth(road.width)], look);
                    });
                }
            }
        }
    }
}

/// A vertex of the water's surface over land at `land`: at the water's `level`, or draped
/// over the land near or over it (see `DRAPE`).
fn draped(level: f32, land: f32) -> f32 {
    (land + DRAPE).min(level + DRAPE_TOP).max(level)
}

/// The water's surface as triangles: per vertex its flow (m/s, x and z), how far from
/// the shore (m; a waterway's signed, negative on its banks) and how deep (m; negative
/// over a bank) in the colour attribute, and a waterway's reach and its bed's depth (m; 0
/// on lakes) in the first UV (the shader ripples narrow water finer and tints a waterway
/// by its bed's shape, smoother than the ground's 2 m triangles).
#[derive(Default)]
pub struct WaterMesh {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    uvs: Vec<[f32; 2]>,
}

impl WaterMesh {
    /// A triangle (wound to face up) of a waterway of that reach and bed depth (zero: a
    /// lake), `look` giving each corner's distance from the shore, flow and depth.
    fn triangle(
        &mut self,
        [a, mut b, mut c]: [Vec3; 3],
        way: [f32; 2],
        look: impl Fn(Vec3) -> (f32, Vec2, f32),
    ) {
        if (b - a).cross(c - a).y < 0.0 {
            (b, c) = (c, b);
        }
        for v in [a, b, c] {
            let (shore, flow, depth) = look(v);
            self.positions.push(v.to_array());
            self.colors.push([flow.x, flow.y, shore, depth]);
            self.uvs.push(way);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    pub fn triangles(&self) -> usize {
        self.positions.len() / 3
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
        .with_inserted_indices(Indices::U32((0..count as u32).collect()))
    }
}
