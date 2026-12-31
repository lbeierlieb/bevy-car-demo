//! What the ground is drawn with: `FlatMesh` (flat-shaded, vertex-coloured triangles), a
//! chunk's ground at its resolution (`Terrain::ground_mesh`), and the land use classes'
//! surfaces and colours.

use super::format::class::*;
use super::*;
use crate::maths;

/// The alpha of the ground's triangles that are road surface (parking lots, the corners at
/// junctions): the scenery draws them in the roads' material (`FlatMesh::take_paved`).
pub(super) const ROADLIKE: f32 = 2.0;

/// What `FlatMesh::land` adds to the alpha of the land's triangles where they're to be drawn in
/// detail (`detail`).
pub(super) const LAND: f32 = 512.0;

/// Accumulates flat-shaded, vertex-coloured triangles.
#[derive(Default, Clone)]
pub struct FlatMesh {
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) normals: Vec<[f32; 3]>,
    pub(crate) colors: Vec<[f32; 4]>,
    /// Whether the land's triangles are marked (`land`), for `Terrain::detail_ground`.
    pub(crate) marks_land: bool,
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

    /// A triangle of land facing upward in its cell's colour (`Chunk::cell_color`), marked
    /// where the mesh is made for the detail (`marks_land`).
    pub(super) fn land(&mut self, tri: [Vec3; 3], [r, g, b, a]: [f32; 4]) {
        let a = if self.marks_land { a + LAND } else { a };
        self.triangle(tri, [r, g, b, a]);
    }

    /// The land's triangles without their marks (`land`), as a mesh that never had them.
    pub fn unmark_land(&mut self) {
        self.marks_land = false;
        for color in &mut self.colors {
            if color[3] >= LAND {
                color[3] -= LAND;
            }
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

    /// Moves the triangles marked `ROADLIKE` into `roads`.
    pub fn take_paved(&mut self, roads: &mut FlatMesh) {
        let mut kept = 0;
        for k in 0..self.triangles() {
            let vertices = 3 * k..3 * k + 3;
            if self.colors[vertices.start][3] == ROADLIKE {
                roads.positions.extend(&self.positions[vertices.clone()]);
                roads.normals.extend(&self.normals[vertices.clone()]);
                (roads.colors).extend(
                    self.colors[vertices]
                        .iter()
                        .map(|&[r, g, b, _]| [r, g, b, 1.0]),
                );
            } else {
                self.positions.copy_within(vertices.clone(), 3 * kept);
                self.normals.copy_within(vertices.clone(), 3 * kept);
                self.colors.copy_within(vertices, 3 * kept);
                kept += 1;
            }
        }
        self.positions.truncate(3 * kept);
        self.normals.truncate(3 * kept);
        self.colors.truncate(3 * kept);
    }

    /// The mesh, without indices: every triangle has vertices of its own, drawn as listed
    /// (no index buffer to make, send from the chunks' builder or upload).
    pub fn build(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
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
        let Some(chunk) = self.chunk_here(index) else {
            return;
        };
        let per_side = self.chunks_x();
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
                    let up = self.bank_up(tri, normal.y);
                    let color = chunk.cell_color(jz * m + jx, up, ix * 31 + iz * 17, crops);
                    mesh.land(tri, color);
                }
            }
        }
    }
}

impl Chunk {
    /// The ground's colour of its cell `c` (at its resolution) as drawn in 3D: its class's
    /// (`land_color`), tinted by the aerial photo (`tinted`) where it's drawn as its class;
    /// its alpha the villages' ground's most common class in it where that's paved, gravel
    /// or soil (`village_alpha`), drawn as that class's colour beyond the layer's detail
    /// (`shaders/ground.wesl`; near the eye the layer itself, its `NONE` as this colour).
    pub(super) fn cell_color(&self, c: usize, up: f32, variation: usize, crops: bool) -> [f32; 4] {
        let class = self.classes[c];
        let color = land_color(class, up, variation, crops);
        let mut color = match self.tint.get(c) {
            Some(&tint) if tint_shown() && land_color_class(class, crops) == class => {
                tinted(color, tint)
            }
            _ => color,
        };
        color[3] = village_alpha(self.village_summary(c, self.classes.len().isqrt()));
        color
    }
}

/// Whether the ground shows the aerial photo's tint: unless `CAR_SIM_TINT=off` (to compare,
/// natively).
pub fn tint_shown() -> bool {
    static SHOWN: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| !std::env::var("CAR_SIM_TINT").is_ok_and(|v| v == "off"));
    *SHOWN
}

/// How much of the photo's difference from its class's mean the ground shows: of its
/// brightness (in stops) and of its greenness; and the most either changes it (stops, and
/// greenness: (g − r) / (r + g + b)). Small, so the classes' colours and the flat style
/// stay (user's decision: facts and a subtle tint).
const TINT_LIGHT: f32 = 0.35;
const TINT_GREEN: f32 = 0.5;
const MOST_LIGHT: f32 = 0.3;
const MOST_GREEN: f32 = 0.05;

/// How the photo changes a class's colour: its brightness (stops) and greenness.
pub(super) fn tint([light, green]: [i8; 2]) -> [f32; 2] {
    [
        (f32::from(light) / super::format::tint::LIGHT as f32 * TINT_LIGHT)
            .clamp(-MOST_LIGHT, MOST_LIGHT),
        (f32::from(green) / super::format::tint::GREEN as f32 * TINT_GREEN)
            .clamp(-MOST_GREEN, MOST_GREEN),
    ]
}

/// A class's colour tinted by the photo (`format::tint`): brighter or darker, and shifted
/// between red and green keeping the sum (no other hue, so no stray colours).
pub(super) fn tinted(color: [f32; 4], photo: [i8; 2]) -> [f32; 4] {
    let [stops, shift] = tint(photo);
    let c = Vec3::from_slice(&color[..3]) * maths::exp2(stops);
    // (g − r) / sum grows by `shift` when g gains and r loses half of it times the sum.
    let half = shift * (c.x + c.y + c.z) / 2.0;
    let c = (c + Vec3::new(-half, half, 0.0)).clamp(Vec3::ZERO, Vec3::ONE);
    [c.x, c.y, c.z, color[3]]
}

/// What the ground of a land use class (`format::class`) is.
pub(super) fn land_surface(class: u8) -> Surface {
    match class {
        FARMLAND..=GREEN_CROP => Surface::Field,
        SCRUB | FOREST => Surface::Forest,
        WATER => Surface::Water,
        PAVED => Surface::Asphalt,
        YARD => Surface::Gravel,
        _ => Surface::Grass,
    }
}

/// A ground colour's alpha saying a 2 m cell's most common class of the villages' ground
/// (`format::village`), for `shaders/ground.wesl` (alpha · 255): paved, gravel or soil;
/// any other (lawn, none) is 1, the cell's own colour.
pub(crate) fn village_alpha(class: u8) -> f32 {
    use super::format::village;
    match class {
        village::ASPHALT | village::PAVERS | village::GRAVEL | village::SOIL => {
            f32::from(class) / 255.0
        }
        _ => 1.0,
    }
}

/// Natural ground facing up less than this (its normal's y) is bare earth.
pub(crate) const STEEP: f32 = 0.85;

/// Ground colour for a land use class (`format::class`), with steep natural slopes
/// showing bare earth.
pub fn ground_color(class: u8, up: f32, variation: usize) -> [f32; 4] {
    let jitter = (hash(variation as u32) - 0.5) * 0.04;
    let base = match class {
        RESIDENTIAL => Vec3::new(0.42, 0.56, 0.33), // gardens
        FARMLAND => Vec3::new(0.78, 0.68, 0.42),    // field: ripe grain
        STUBBLE => Vec3::new(0.70, 0.62, 0.42),     // field
        PLOUGHED => Vec3::new(0.52, 0.41, 0.30),    // field
        GREEN_CROP => Vec3::new(0.46, 0.60, 0.26),  // field
        MEADOW => Vec3::new(0.36, 0.58, 0.28),
        SCRUB => Vec3::new(0.32, 0.44, 0.24),
        FOREST => Vec3::new(0.17, 0.32, 0.15),
        WATER => Vec3::new(0.22, 0.42, 0.58),
        PAVED => Vec3::new(0.15, 0.15, 0.155),   // paved area
        LAWN => Vec3::new(0.30, 0.56, 0.22),     // a front garden's lawn
        YARD => Vec3::new(0.25, 0.237, 0.214),   // a farm's gravel yard
        CEMETERY => Vec3::new(0.37, 0.50, 0.29), // kept lawn between graves
        _ => Vec3::new(0.34, 0.53, 0.27),        // unmapped: grass
    };
    let natural = !matches!(class, FOREST..=PAVED | YARD);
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
    ground_color(land_color_class(class, crops), up, variation)
}

/// The class whose colour a cell of `class` is drawn in (`land_color`).
pub(super) fn land_color_class(class: u8, crops: bool) -> u8 {
    let grass = class == WATER || (crops && crate::crops::crop_of(class).is_some());
    if grass { 0 } else { class }
}

/// Integer hash to [0, 1).
pub fn hash(n: u32) -> f32 {
    let mut h = n.wrapping_mul(0x27d4_eb2d) ^ 0x1656_67b1;
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    (h & 0x00ff_ffff) as f32 / 16_777_216.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No tint keeps the class's colour; the strongest brighten, darken and shift it
    /// only so far, between red and green, never out of range.
    #[test]
    fn the_tint_is_subtle_and_bounded() {
        let color = ground_color(STUBBLE, 1.0, 0);
        assert_eq!(tinted(color, [0, 0]), color);
        let sum = |c: [f32; 4]| c[0] + c[1] + c[2];
        let greenness = |c: [f32; 4]| (c[1] - c[0]) / sum(c);
        for light in [-128i8, -40, 0, 40, 127] {
            for green in [-128i8, -10, 0, 10, 127] {
                let t = tinted(color, [light, green]);
                assert!(t.iter().all(|v| (0.0..=1.0).contains(v)), "{t:?}");
                assert!(maths::log2(t[2] / color[2]).abs() <= MOST_LIGHT + 1e-5);
                let shift = greenness(t) - greenness(color);
                assert!(shift.abs() <= MOST_GREEN + 1e-5, "{shift}");
                assert_eq!(shift > 1e-6, green > 0, "{light} {green}");
            }
        }
        // Brighter in the photo is brighter, a little.
        assert!(sum(tinted(color, [16, 0])) > sum(color));
        assert!(sum(tinted(color, [16, 0])) < 1.3 * sum(color));
    }
}
