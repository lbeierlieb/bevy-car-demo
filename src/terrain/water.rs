//! Water on the map: lakes' levels (baked per vertex, chunk by chunk) and waterways'
//! surfaces (baked per point; their beds are carved into the heights by the bake, as
//! wide as `reach` says), what lies under them (`Terrain::water`, for wading), and the
//! surface's mesh per chunk (drawn by `water.rs` with its own material).

use bevy::prelude::*;

use super::{RoadKind, Strip, Terrain, uncovered};

/// The deepest any water gets (m), as the bake makes it.
pub const MAX_DEPTH: f32 = 0.5;
/// A ditch's depth (m), the least a waterway has.
const LEAST_DEPTH: f32 = 0.25;
/// Banks rise this much per metre at most.
const BANK: f32 = 0.12;
/// Land use class of lakes (see `tools/bake`).
pub const WATER: u8 = 9;
/// How far a waterway's surface is drawn beyond its bed's reach, into the banks (m).
const INTO_BANKS: f32 = 0.4;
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
/// none) and how far it is from the shore (m).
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

    /// The lake's level at (x, z), if it's in a lake.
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
        let level = self.lake_level(x, z).or_else(|| {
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
        })?;
        (!self.under_road(p, 0.0)).then_some(Water { level })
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
                Vec3::new(
                    lo.x + i as f32 * self.cell,
                    level,
                    lo.y + j as f32 * self.cell,
                )
            };
            for j in 0..n {
                for i in 0..n {
                    let middle = lo + (Vec2::new(i as f32, j as f32) + 0.5) * self.cell;
                    if self.land_class(middle.x, middle.y) != WATER {
                        continue;
                    }
                    let (a, b) = (corner(i, j), corner(i + 1, j));
                    let (c, d) = (corner(i, j + 1), corner(i + 1, j + 1));
                    if [a, b, c, d].iter().any(|v| v.y.is_nan()) {
                        continue;
                    }
                    for tri in [[a, d, b], [a, c, d]] {
                        uncovered(tri, &covered, |tri| {
                            mesh.triangle(tri, |v| {
                                let shore =
                                    self.lake_value(v.x, v.z, |lake| &lake.shore).unwrap_or(0.0);
                                (shore, Vec2::ZERO)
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
            let across = 2 * (half / ACROSS).ceil().max(1.0) as usize;
            let flow = (q - p).normalize_or_zero() * FLOW;
            let row = |k: usize| -> Vec<Vec3> {
                let (point, level) = (road.points[i + k], road.heights[i + k]);
                // Square to the way here (mitred where it bends), at the drawn width.
                let side = strip.side(i + k).normalize_or_zero() * half;
                (0..=across)
                    .map(|j| {
                        let u = 2.0 * j as f32 / across as f32 - 1.0;
                        let at = point + side * u;
                        let land = self.land(at.x, at.y).0;
                        // Beyond the bed, never over the land (it may fall away).
                        let y = if u.abs() * half <= reach {
                            level
                        } else {
                            level.min(land - 0.03)
                        };
                        Vec3::new(at.x, y, at.y)
                    })
                    .collect()
            };
            let (near, far) = (row(0), row(1));
            let shore = |v: Vec3| {
                let (a, b) = (p, q);
                let length = a.distance(b).max(1e-6);
                let t = ((v.xz() - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
                (reach - a.lerp(b, t).distance(v.xz())).max(0.0)
            };
            for j in 0..across {
                let (a, b, c, d) = (near[j], near[j + 1], far[j], far[j + 1]);
                for tri in [[a, b, c], [b, d, c]] {
                    uncovered(tri, &covered, |tri| {
                        mesh.triangle(tri, |v| (shore(v), flow));
                    });
                }
            }
        }
        // How deep the water is at each vertex, for the shader (fading out at the shore).
        for k in mesh.depths_from..mesh.positions.len() {
            let [x, y, z] = mesh.positions[k];
            mesh.colors[k][3] = y - self.land(x, z).0;
        }
        mesh.depths_from = mesh.positions.len();
    }
}

/// The water's surface as triangles: per vertex its flow (m/s, x and z), how far from
/// the shore (m) and how deep (m), in the colour attribute.
#[derive(Default)]
pub struct WaterMesh {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    depths_from: usize,
}

impl WaterMesh {
    /// A triangle (wound to face up), `look` giving each corner's distance from the shore
    /// and flow.
    fn triangle(&mut self, [a, mut b, mut c]: [Vec3; 3], look: impl Fn(Vec3) -> (f32, Vec2)) {
        if (b - a).cross(c - a).y < 0.0 {
            (b, c) = (c, b);
        }
        for v in [a, b, c] {
            let (shore, flow) = look(v);
            self.positions.push(v.to_array());
            self.colors.push([flow.x, flow.y, shore, 0.0]);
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
        .with_inserted_indices(Indices::U32((0..count as u32).collect()))
    }
}
