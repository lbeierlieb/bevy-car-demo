//! Patches of ground of their own (the bake's `sport.rs` and `cemetery.rs`): sport
//! pitches, running tracks and cemeteries' gravel paths. Like the parking lots they lie on
//! the terrain's own triangles, cut cleanly along their outlines and drawn in their
//! surface's colour (`cut`), and drive as their surface (`Terrain::ground`); their land
//! use stays the cell's. Their markings are paint (`things::sport`), their goals, nets and
//! hoops things.

use super::format::pitch::{sport, surface};
use super::*;

/// A patch: what it's for (`format::pitch::sport`), its surface (`format::pitch::surface`),
/// its fitted rectangle (middle, the way its length runs, half its length and width), a
/// running track's line and lanes, and its outline.
#[derive(Clone)]
pub struct Patch {
    pub sport: u8,
    pub surface: u8,
    pub centre: Vec2,
    /// Radians from +x towards +z.
    pub angle: f32,
    pub half: Vec2,
    /// A running track's inner edge (closed: its first point again at its end), else
    /// empty.
    pub line: Vec<Vec2>,
    pub lanes: u8,
    /// Its outline (as a parking lot's: rings, filled even-odd).
    pub area: Lot,
}

impl Patch {
    /// Along its length (unit).
    pub fn axis(&self) -> Vec2 {
        Vec2::from_angle(self.angle)
    }

    /// A point of its rectangle's frame: `along` its length and `across` it from its
    /// middle.
    pub fn at(&self, along: f32, across: f32) -> Vec2 {
        let axis = self.axis();
        self.centre + axis * along + axis.perp() * across
    }

    /// What it drives as: grass as grass, artificial turf a little worse, clay and
    /// cinders, gravel as gravel, sand and dirt as dirt, tartan and asphalt paved.
    pub fn drives_as(&self) -> Surface {
        match self.surface {
            surface::GRASS => Surface::Grass,
            surface::ARTIFICIAL_TURF => Surface::Turf,
            surface::CLAY | surface::GRAVEL => Surface::Gravel,
            surface::SAND | surface::DIRT => Surface::Dirt,
            surface::PAVING => Surface::Cobbles,
            _ => Surface::Asphalt,
        }
    }

    /// Its ground's colour (a little jitter by `n`).
    pub fn color(&self, n: u32) -> [f32; 4] {
        let base = match (self.surface, self.sport) {
            (surface::GRASS, _) => Vec3::new(0.27, 0.55, 0.20),
            (surface::ARTIFICIAL_TURF, _) => Vec3::new(0.20, 0.52, 0.24),
            (surface::CLAY, sport::TENNIS) => Vec3::new(0.64, 0.31, 0.19),
            (surface::CLAY, _) => Vec3::new(0.55, 0.34, 0.25),
            (surface::TARTAN, _) => Vec3::new(0.62, 0.26, 0.19),
            (surface::ASPHALT, sport::TENNIS | sport::BASKETBALL) => Vec3::new(0.24, 0.42, 0.36),
            (surface::ASPHALT, _) => Vec3::new(0.33, 0.33, 0.34),
            (surface::SAND, _) => Vec3::new(0.86, 0.79, 0.62),
            (surface::DIRT, _) => Vec3::new(0.47, 0.38, 0.29),
            (surface::GRAVEL, _) => Vec3::new(0.66, 0.62, 0.54),
            _ => Vec3::new(0.55, 0.52, 0.48),
        };
        let jitter = (hash(n) - 0.5) * 0.025;
        (base + Vec3::splat(jitter)).extend(1.0).to_array()
    }
}

impl Terrain {
    /// The patch `p` is on, if any (the first listed where they overlap, as drawn).
    pub fn patch_at(&self, p: Vec2) -> Option<&Patch> {
        if self.patches.is_empty() {
            return None;
        }
        (self.patch_grid.in_chunk(self.chunk_at(p)))
            .map(|k| &self.patches[k])
            .find(|patch| patch.area.contains(p))
    }

    /// The patches reaching into chunk `index` (by their place in `patches`).
    pub fn patches_in_chunk(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        self.patch_grid.in_chunk(index)
    }

    /// Lays the convex polygon `poly` (in the xz plane, either way round) on the ground's
    /// triangles as drawn, `lift` over them: paint on the ground (a pitch's lines).
    pub fn drape(&self, poly: &[Vec2], lift: f32, color: [f32; 4], mesh: &mut FlatMesh) {
        if poly.len() < 3 {
            return;
        }
        let (lo, hi) = poly.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
            (lo.min(*p), hi.max(*p))
        });
        let cell = |v: f32, o: f32, count: usize| {
            (((v - o) / self.cell).floor().max(0.0) as usize).min(count.saturating_sub(1))
        };
        let origin = self.layout.lo;
        let (x0, x1) = (
            cell(lo.x, origin.x, self.cells_x),
            cell(hi.x, origin.x, self.cells_x),
        );
        let (z0, z1) = (
            cell(lo.y, origin.y, self.cells_z),
            cell(hi.y, origin.y, self.cells_z),
        );
        // Counter-clockwise (from above, x right and z down: positive cross).
        let area: f32 = (0..poly.len())
            .map(|i| poly[i].perp_dot(poly[(i + 1) % poly.len()]))
            .sum();
        let mut shape: Vec<Vec2> = poly.to_vec();
        if area < 0.0 {
            shape.reverse();
        }
        for iz in z0..=z1 {
            for ix in x0..=x1 {
                if !self.has_chunk(self.chunk_at(Vec2::new(
                    origin.x + (ix as f32 + 0.5) * self.cell,
                    origin.y + (iz as f32 + 0.5) * self.cell,
                ))) {
                    continue;
                }
                let (a, b) = (self.vertex(ix, iz), self.vertex(ix + 1, iz));
                let (c, d) = (self.vertex(ix, iz + 1), self.vertex(ix + 1, iz + 1));
                for tri in cell_triangles([a, b, c, d], self.splits_bc(ix, iz)) {
                    let flat = tri.map(|v| v.xz());
                    let mut piece = shape.clone();
                    // Clipped by each of the triangle's edges, inside on the side of its
                    // third corner.
                    for k in 0..3 {
                        let (e0, e1, other) = (flat[k], flat[(k + 1) % 3], flat[(k + 2) % 3]);
                        let side = (e1 - e0).perp_dot(other - e0).signum();
                        let inside = |p: Vec2| (e1 - e0).perp_dot(p - e0) * side >= 0.0;
                        piece = clip(&piece, inside, |p, q| {
                            let (dp, dq) = ((e1 - e0).perp_dot(p - e0), (e1 - e0).perp_dot(q - e0));
                            p + (q - p) * (dp / (dp - dq))
                        });
                        if piece.len() < 3 {
                            break;
                        }
                    }
                    if piece.len() < 3 {
                        continue;
                    }
                    let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
                    if normal.y.abs() < 1e-6 {
                        continue;
                    }
                    let height = |p: Vec2| {
                        tri[0].y
                            - (normal.x * (p.x - tri[0].x) + normal.z * (p.y - tri[0].z)) / normal.y
                            + lift
                    };
                    let up = |p: Vec2| Vec3::new(p.x, height(p), p.y);
                    for i in 1..piece.len() - 1 {
                        mesh.triangle([up(piece[0]), up(piece[i]), up(piece[i + 1])], color);
                    }
                }
            }
        }
    }
}

/// `poly` clipped to the half-plane `inside` says (`cross`: where an edge crosses its
/// border).
fn clip(
    poly: &[Vec2],
    inside: impl Fn(Vec2) -> bool,
    cross: impl Fn(Vec2, Vec2) -> Vec2,
) -> Vec<Vec2> {
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        match (inside(p), inside(q)) {
            (true, true) => out.push(q),
            (true, false) => out.push(cross(p, q)),
            (false, true) => {
                out.push(cross(p, q));
                out.push(q);
            }
            (false, false) => {}
        }
    }
    out
}
