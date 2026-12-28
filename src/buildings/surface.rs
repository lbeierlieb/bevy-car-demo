//! What a house's walls and roofs are made of, for its material (`HouseMaterial`,
//! `shaders/house.wesl`): each vertex says its surface (`Skin`, in its colour's alpha) and
//! where on the wall or roof it is (`place_wall`, `place_roof`, in the two UVs), from which
//! the shader works out the base strip, the darkening at the foot and under the eaves, and
//! the tiles. And the roofs' overhang (`Eaves`): a roof face's free edges moved out in its
//! own plane, so the roof as drawn takes no more triangles, with a board and a soffit under
//! them near the eye.

use std::ops::{Deref, DerefMut};

use bevy::mesh::{MeshVertexAttribute, VertexAttributeValues, VertexFormat};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use crate::terrain::FlatMesh;

/// The houses' material: the standard one with their surfaces drawn on it.
pub type HouseMaterial = ExtendedMaterial<StandardMaterial, HouseLook>;

/// The houses' extension: what their surfaces are is in the vertices; told is only how wet the
/// weather has them (`weather::wet`: written when that's told anew, as the roads').
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct HouseLook {
    #[uniform(100)]
    #[reflect(ignore)]
    pub surface: crate::weather::wet::Surface,
}

impl MaterialExtension for HouseLook {
    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/house.wesl".into()
    }
}

/// What a wall or roof is made of (as `shaders/house.wesl` has them); what has none (the
/// details) keeps its colour's alpha of 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Skin {
    /// Plaster over a base strip: of the wall's own tone, of grey render, of sandstone.
    Painted = 1,
    Rendered = 2,
    Stone = 3,
    /// Upright boards on a sandstone base.
    Boards = 4,
    Brick = 5,
    /// Big waved tiles; small flat ones (an old core's, steep roofs'); sheet metal in
    /// seams; a flat roof.
    Pantiles = 6,
    PlainTiles = 7,
    Sheet = 8,
    Flat = 9,
    /// A wall of sandstone blocks all the way up; one of ribbed sheet metal.
    Ashlar = 10,
    Siding = 11,
    /// A new house's smooth render over a low dark strip.
    Smooth = 12,
}

/// The UVs' range (m either way; as the shader's): 16 bits, so steps of 4 mm.
const REACH: f32 = 128.0;
/// "Far off": no eaves near, no ground.
pub(super) const FAR: f32 = REACH;

/// The UVs as a house's mesh has them: bevy's own (the shaders read them as floats), each
/// two signed 16-bit shares of `REACH` (WebGL 2 has the format too).
pub(crate) const PACKED_UV_0: MeshVertexAttribute =
    MeshVertexAttribute::new(Mesh::ATTRIBUTE_UV_0.name, 2, VertexFormat::Snorm16x2);
pub(crate) const PACKED_UV_1: MeshVertexAttribute =
    MeshVertexAttribute::new(Mesh::ATTRIBUTE_UV_1.name, 3, VertexFormat::Snorm16x2);

/// A mesh of houses: the triangles, and each vertex's place on its wall or roof (none for
/// what's drawn through the `FlatMesh`: the details).
#[derive(Default)]
pub struct HouseMesh {
    flat: FlatMesh,
    /// Per vertex, as far as faces with a surface were added.
    places: Vec<Vec4>,
}

impl Deref for HouseMesh {
    type Target = FlatMesh;

    fn deref(&self) -> &FlatMesh {
        &self.flat
    }
}

impl DerefMut for HouseMesh {
    fn deref_mut(&mut self) -> &mut FlatMesh {
        &mut self.flat
    }
}

impl HouseMesh {
    /// A triangle of a wall or roof (`FlatMesh::facing`) made of `skin`, its corners at
    /// `places` on it.
    pub(super) fn surface(
        &mut self,
        tri: [Vec3; 3],
        places: [Vec4; 3],
        color: [f32; 4],
        skin: Skin,
        outward: Vec3,
    ) {
        self.places.resize(self.flat.positions.len(), Vec4::ZERO);
        let [r, g, b, _] = color;
        let alpha = f32::from(skin as u8) / 255.0;
        self.flat.facing(tri, [r, g, b, alpha], outward);
        // (Wound the other way where it faced inwards.)
        let turned = self.flat.positions[self.places.len() + 1] != tri[1].to_array();
        let [a, b, c] = places;
        (self.places).extend(if turned { [a, c, b] } else { [a, b, c] });
    }

    /// A wall's triangle made of one thing up to `y` and another over it (each its colour
    /// and skin).
    pub(super) fn surface_in_two(
        &mut self,
        tri: [Vec3; 3],
        places: [Vec4; 3],
        y: f32,
        [below, above]: [([f32; 4], Skin); 2],
        outward: Vec3,
    ) {
        for ((colour, skin), sign) in [(below, 1.0), (above, -1.0)] {
            // The triangle cut at `y`: at most four corners.
            let mut cut: Vec<(Vec3, Vec4)> = Vec::with_capacity(4);
            for i in 0..3 {
                let j = (i + 1) % 3;
                let (a, b) = ((y - tri[i].y) * sign, (y - tri[j].y) * sign);
                if a >= 0.0 {
                    cut.push((tri[i], places[i]));
                }
                if (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0) {
                    let t = a / (a - b);
                    cut.push((tri[i].lerp(tri[j], t), places[i].lerp(places[j], t)));
                }
            }
            for i in 1..cut.len().max(2) - 1 {
                let c = [cut[0], cut[i], cut[i + 1]];
                self.surface(c.map(|c| c.0), c.map(|c| c.1), colour, skin, outward);
            }
        }
    }

    /// The mesh with its places, its vertices relative to `origin`.
    pub fn build_surfaces(mut self, origin: Vec3) -> Mesh {
        self.places.resize(self.flat.positions.len(), Vec4::ZERO);
        let snorm = |v: f32| ((v / REACH).clamp(-1.0, 1.0) * 32767.0).round() as i16;
        let pair = |x: f32, y: f32| [snorm(x), snorm(y)];
        let first = self.places.iter().map(|p| pair(p.x, p.y)).collect();
        let second = self.places.iter().map(|p| pair(p.z, p.w)).collect();
        (self.flat.build_around(origin))
            .with_inserted_attribute(PACKED_UV_0, VertexAttributeValues::Snorm16x2(first))
            .with_inserted_attribute(PACKED_UV_1, VertexAttributeValues::Snorm16x2(second))
    }

    /// Only the triangles (what casts the shadows).
    pub fn into_flat(self) -> FlatMesh {
        self.flat
    }
}

/// Where a wall's point is: over the base strip's top (`floor`), over the `ground` there,
/// and how far under the roof's two edges over it (`FAR`: none).
pub(super) fn place_wall(y: f32, floor: f32, ground: f32, under: [f32; 2]) -> Vec4 {
    Vec4::new(y - floor, y - ground, under[0], under[1])
}

/// A roof's edge at an eave goes no deeper below the wall's top than this (m).
const DROP: f32 = 0.34;
/// A neighbour's roof this far under an edge, or this far over it, is in no edge's way (m).
const BELOW: f32 = 0.4;
const ABOVE: f32 = 0.6;
/// How thick a roof's edge is (m).
const THICK: f32 = 0.16;
/// Faces smaller than this (m²; dormers' and porches') keep their edges.
const SMALL: f32 = 3.0;

/// A roof face as drawn: out over the walls where nothing stands against it.
pub(super) struct Eaves {
    /// Its points, those of the free edges moved out, and where they were.
    pub points: Vec<Vec3>,
    was: Vec<Vec3>,
    /// Whether the edge from each point to the next hangs over, and is an eave (level).
    over: Vec<(bool, bool)>,
    /// Per point, along the eave and up the slope from its lowest (m).
    pub places: Vec<Vec4>,
}

impl Eaves {
    /// A sloped face's (its outer `points` round, its upward `normal`), given what stands
    /// on the ground plan (`built`: how high the roof there is, if any; this house's own
    /// footprint stands in the way at any height, `f32::INFINITY`, so that only an edge
    /// over an outer wall is free). A roof well below doesn't hinder an edge, and one well
    /// above hides it. `reach`: how far it hangs over a wall across the slope's foot (level,
    /// m) and over a gable (`style::Style::reach`).
    pub(super) fn of(
        points: &[Vec3],
        normal: Vec3,
        reach: [f32; 2],
        built: &dyn Fn(Vec2) -> Option<f32>,
    ) -> Self {
        let n = points.len();
        let out = normal.xz().normalize_or(Vec2::X);
        let axis = Vec3::new(-out.y, 0.0, out.x);
        let mut up = normal.cross(axis);
        if up.y < 0.0 {
            up = -up;
        }
        // In the face's plane: along the eave, up the slope.
        let flat: Vec<Vec2> = (points.iter())
            .map(|&p| {
                let d = p - points[0];
                Vec2::new(d.dot(axis), d.dot(up))
            })
            .collect();
        let area = (0..n)
            .map(|i| flat[i].perp_dot(flat[(i + 1) % n]))
            .sum::<f32>()
            / 2.0;
        // Per edge: which way is out of the face, and how far it hangs over.
        let sloped = (0.2..0.97).contains(&normal.y) && area.abs() > SMALL;
        let mut edges: Vec<(Vec2, f32, bool)> = (0..n)
            .map(|i| {
                let j = (i + 1) % n;
                let e = flat[j] - flat[i];
                let o = (-e.perp() * area.signum()).normalize_or_zero();
                let level = o.y < -0.8;
                let reach = if level {
                    // (Level metres, along the slope.)
                    (reach[0] / normal.y).min(DROP / up.y)
                } else {
                    reach[1]
                };
                let away = (axis * o.x + up * o.y).xz().normalize_or_zero();
                let free = sloped
                    && away != Vec2::ZERO
                    && [0.1, 0.5, 0.9].iter().all(|&t| {
                        let edge = points[i].lerp(points[j], t);
                        built(edge.xz() + away * 0.45).is_none_or(|top| {
                            top < edge.y - BELOW || (top > edge.y + ABOVE && top.is_finite())
                        })
                    });
                (o, if free { reach } else { 0.0 }, level)
            })
            .collect();
        // Edges in one line hang over all as far, or none (else the roof's edge would run
        // askew), and none too short a line.
        let turn = |a: Vec2, b: Vec2| a.perp_dot(b).abs() >= 0.2 || a.dot(b) < 0.0;
        if let Some(first) = (0..n).find(|&i| turn(edges[(i + n - 1) % n].0, edges[i].0)) {
            let mut start = 0;
            while start < n {
                let at = |k: usize| (first + k) % n;
                let mut end = start + 1;
                while end < n && !turn(edges[at(end - 1)].0, edges[at(end)].0) {
                    end += 1;
                }
                let run = start..end;
                let length: f32 = (run.clone())
                    .map(|k| flat[at(k)].distance(flat[at(k + 1)]))
                    .sum();
                let reach = (run.clone())
                    .map(|k| edges[at(k)].1)
                    .fold(f32::MAX, f32::min);
                let level = (run.clone()).all(|k| edges[at(k)].2);
                for k in run {
                    edges[at(k)].1 = if length > 0.8 { reach } else { 0.0 };
                    edges[at(k)].2 = level;
                }
                start = end;
            }
        }
        // Each point to where its two edges' moved lines meet.
        let moved = |i: usize| -> Vec2 {
            let ((o0, w0, _), (o1, w1, _)) = (edges[(i + n - 1) % n], edges[i]);
            let across = o0.perp_dot(o1);
            if w0 == 0.0 && w1 == 0.0 {
                return Vec2::ZERO;
            }
            if across.abs() < 0.2 {
                // (Edges in one line: as far as both go.)
                return o1 * w0.min(w1);
            }
            let d = Vec2::new(w0 * o1.y - w1 * o0.y, w1 * o0.x - w0 * o1.x) / across;
            d.clamp_length_max(1.2)
        };
        let drawn: Vec<Vec2> = (0..n).map(|i| flat[i] + moved(i)).collect();
        let low = drawn.iter().map(|q| q.y).fold(f32::MAX, f32::min);
        let high = drawn.iter().map(|q| q.y).fold(f32::MIN, f32::max);
        let left = drawn.iter().map(|q| q.x).fold(f32::MAX, f32::min);
        Self {
            points: (drawn.iter())
                .map(|q| points[0] + axis * q.x + up * q.y)
                .collect(),
            was: points.to_vec(),
            over: edges
                .iter()
                .map(|&(_, w, level)| (w > 0.0, level))
                .collect(),
            places: (drawn.iter())
                .map(|q| Vec4::new(q.x - left, q.y - low, high - q.y, 0.0))
                .collect(),
        }
    }

    /// The edges' boards and the soffits behind them, seen from below, in `color`.
    pub(super) fn edges(&self, mesh: &mut FlatMesh, normal: Vec3, color: [f32; 4]) {
        let n = self.points.len();
        let down = Vec3::Y * -THICK;
        for i in (0..n).filter(|&i| self.over[i].0) {
            let j = (i + 1) % n;
            let (a, b) = (self.points[i], self.points[j]);
            let (c, d) = (self.was[j], self.was[i]);
            let out = ((a + b) - (c + d)).with_y(0.0);
            super::quad(mesh, [a, b, b + down, a + down], color, out);
            super::quad(
                mesh,
                [a + down, b + down, c + down, d + down],
                color,
                -normal,
            );
        }
    }

    /// The eaves' edges (level, hanging over), for the gutters: from and to.
    pub(super) fn eaves(&self) -> impl Iterator<Item = (Vec3, Vec3)> + '_ {
        let n = self.points.len();
        (0..n)
            .filter(|&i| self.over[i] == (true, true))
            .map(move |i| (self.points[i], self.points[(i + 1) % n]))
    }
}
