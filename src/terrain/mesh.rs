//! What the ground is drawn with: `FlatMesh` (flat-shaded, vertex-coloured triangles), a
//! chunk's ground at its resolution (`Terrain::ground_mesh`), and the land use classes'
//! surfaces and colours.

use super::*;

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

impl Terrain {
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

/// Land use class of paved areas (see `tools/bake`).
pub(super) const PAVED: u8 = 10;
/// Land use classes of front gardens' lawns and farms' yards (see `tools/bake`).
const LAWN: u8 = 11;
const YARD: u8 = 12;
/// Grass (land use class).
pub(super) const MEADOW: u8 = 6;

/// What the ground of a land use class (see `tools/bake`) is.
pub(super) fn land_surface(class: u8) -> Surface {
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
pub(super) const STEEP: f32 = 0.85;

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
pub(super) fn land_color(class: u8, up: f32, variation: usize, crops: bool) -> [f32; 4] {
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
