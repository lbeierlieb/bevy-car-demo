//! Barriers across roads (a race's, closing the roads its route doesn't take; the view's
//! `ObjectKind::Barrier`): what they are, what cars hit (`barrier_obstacles`), and how
//! they look: a red and white striped road-works barrier across the side road, two boards
//! on A-frame feet, built in code. One mesh per barrier (its feet stand on the ground
//! where they are), one material for all.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::physics::collision::{Obstacles, Upright};
use crate::terrain::Terrain;

/// A barrier across a road a route doesn't take: where it stands on the road, the way
/// along the road away from the route (a unit vector), and its width (the road's and a
/// little more; m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Barrier {
    pub at: Vec2,
    pub out: Vec2,
    pub width: f32,
}

/// A barrier's top above the road, and its depth along the road (its feet; m): what's
/// drawn and what cars hit.
pub const BARRIER_HEIGHT: f32 = 1.1;
pub const BARRIER_DEPTH: f32 = 0.6;

/// A route's barriers as obstacles for its racers' cars (`sim::step_car_among`): each a
/// box across its road, from under the ground to `BARRIER_HEIGHT` above it.
pub fn barrier_obstacles(barriers: &[Barrier], terrain: &Terrain) -> Obstacles {
    let boxes = (barriers.iter())
        .map(|barrier| barrier.solid(terrain))
        .collect();
    Obstacles::new(boxes, BARRIER_CELL)
}

impl Barrier {
    /// What cars hit: a box across its road, from under the ground to `BARRIER_HEIGHT`
    /// above it.
    pub fn solid(&self, terrain: &Terrain) -> Upright {
        let ground = |p: Vec2| terrain.ground(p.x, p.y, f32::INFINITY).height;
        let across = self.out.perp();
        let side = across * self.width / 2.0;
        let heights = [self.at, self.at + side, self.at - side].map(ground);
        let low = heights.iter().copied().fold(f32::INFINITY, f32::min);
        let high = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        Upright {
            center: self.at,
            half: Vec2::new(self.width / 2.0, BARRIER_DEPTH / 2.0),
            bottom: low - 0.5,
            top: high + BARRIER_HEIGHT,
            angle: across.to_angle(),
        }
    }
}

/// The grid cell of a route's barriers as obstacles (m).
const BARRIER_CELL: f32 = 16.0;

/// The boards: how tall, how thick (m), and the top of the lower one under the top of the
/// barrier (m).
const BOARD: f32 = 0.28;
const BOARD_THICK: f32 = 0.04;
const LOWER: f32 = 0.5;
/// One red and one white stripe along a board (m; at 45°).
const STRIPES: f32 = 0.7;
/// The legs' and feet's section (m), the feet's height, and how far in from the ends the
/// outer feet stand (m).
const LEG: f32 = 0.05;
const FOOT: f32 = 0.06;
const FOOT_IN: f32 = 0.2;
/// At most this far between feet (m).
const FEET_APART: f32 = 2.2;
/// The stripes' colours, the legs'.
const RED: [u8; 3] = [205, 18, 18];
const WHITE: [u8; 3] = [245, 245, 240];
const STEEL: [u8; 3] = [70, 72, 76];
/// The texture: the stripes in its top half (`v` 0..0.5; repeating along `u`), the
/// white and the legs' colour each a solid block in the bottom half.
const TEXTURE: u32 = 64;
const UV_WHITE: [f32; 2] = [0.25, 0.75];
const UV_STEEL: [f32; 2] = [0.75, 0.75];
/// The boards glow this much (of their own colour): reflective sheeting, readable at
/// night.
const GLOW: f32 = 0.25;

/// What every barrier is made of.
pub struct BarrierParts {
    material: Handle<StandardMaterial>,
}

impl BarrierParts {
    pub fn new(images: &mut Assets<Image>, materials: &mut Assets<StandardMaterial>) -> Self {
        let image = images.add(texture());
        Self {
            material: materials.add(StandardMaterial {
                base_color_texture: Some(image.clone()),
                emissive: LinearRgba::rgb(GLOW, GLOW, GLOW),
                emissive_texture: Some(image),
                perceptual_roughness: 0.6,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
        }
    }
}

/// A barrier on the road as a race shows it. Its entity.
pub fn spawn_barrier(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    terrain: &Terrain,
    parts: &BarrierParts,
    barrier: &Barrier,
) -> Entity {
    let (origin, mesh) = barrier_mesh(terrain, barrier);
    commands
        .spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(parts.material.clone()),
            Transform::from_translation(origin),
        ))
        .id()
}

/// A barrier's mesh and where it's put (its middle on the ground): the boards across the
/// road from one end to the other, level with the ground under the ends (their top
/// `BARRIER_HEIGHT` over it), on feet every `FEET_APART` at most, each reaching the
/// ground where it stands.
pub fn barrier_mesh(terrain: &Terrain, barrier: &Barrier) -> (Vec3, Mesh) {
    let side = barrier.out.perp();
    let ground = |x: f32| {
        let p = barrier.at + side * x;
        terrain.ground(p.x, p.y, f32::INFINITY).height
    };
    let base = ground(0.0);
    let half = barrier.width / 2.0;
    let (left, right) = (ground(-half) - base, ground(half) - base);
    // The top of the barrier at `x` across (from its middle).
    let top = |x: f32| left + (right - left) * (x + half) / barrier.width + BARRIER_HEIGHT;
    // A point at `x` across, `y` up, `z` along `out` in the mesh.
    let at = |x: f32, y: f32, z: f32| {
        let p = side * x + barrier.out * z;
        Vec3::new(p.x, y, p.y)
    };
    let mut mesh = Builder::default();
    for board_top in [0.0, LOWER] {
        // The texture's stripes run at 45° (see `texture`).
        let v = |x: f32, down: f32| [(x + board_top) / STRIPES, 0.03 + 0.44 * down / BOARD];
        let corner = |x: f32, down: f32, z: f32| at(x, top(x) - board_top - down, z);
        let t = BOARD_THICK / 2.0;
        // Front and back: the stripes.
        for z in [-t, t] {
            let face = [
                corner(-half, BOARD, z),
                corner(half, BOARD, z),
                corner(half, 0.0, z),
                corner(-half, 0.0, z),
            ];
            let uv = [v(-half, BOARD), v(half, BOARD), v(half, 0.0), v(-half, 0.0)];
            mesh.quad(face, uv);
        }
        // Top, bottom and ends: white.
        let corners = [
            corner(-half, BOARD, -t),
            corner(half, BOARD, -t),
            corner(half, 0.0, -t),
            corner(-half, 0.0, -t),
            corner(-half, BOARD, t),
            corner(half, BOARD, t),
            corner(half, 0.0, t),
            corner(-half, 0.0, t),
        ];
        mesh.sides(corners, UV_WHITE);
    }
    let feet = ((barrier.width - 2.0 * FOOT_IN) / FEET_APART)
        .ceil()
        .max(1.0) as usize
        + 1;
    for i in 0..feet {
        let x = -half + FOOT_IN + (barrier.width - 2.0 * FOOT_IN) * i as f32 / (feet - 1) as f32;
        let floor = ground(x) - base;
        let apex = top(x) - 0.02;
        let d = BARRIER_DEPTH / 2.0;
        // The legs, from the feet's ends up behind the boards.
        for z in [-1.0, 1.0] {
            let gap = BOARD_THICK / 2.0 + LEG / 2.0;
            mesh.beam(
                at(x, floor + FOOT, z * (d - LEG)),
                at(x, apex, z * gap),
                side,
                LEG,
            );
        }
        // The foot: a bar along the road on the ground.
        let y = floor + FOOT / 2.0;
        mesh.beam(at(x, y, -d), at(x, y, d), side, FOOT);
    }
    (Vec3::new(barrier.at.x, base, barrier.at.y), mesh.build())
}

/// A mesh being put together from flat quads.
#[derive(Default)]
struct Builder {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Builder {
    /// A quad, its corners in order round it (either way: the material is drawn from both
    /// sides).
    fn quad(&mut self, corners: [Vec3; 4], uvs: [[f32; 2]; 4]) {
        let normal = (corners[1] - corners[0])
            .cross(corners[3] - corners[0])
            .normalize_or_zero();
        let n = self.positions.len() as u32;
        self.positions.extend(corners);
        self.normals.extend([normal; 4]);
        self.uvs.extend(uvs);
        self.indices.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
    }

    /// A box's top, bottom and ends in one colour: corners front (top left, top right,
    /// bottom right, bottom left), then the same behind.
    fn sides(&mut self, c: [Vec3; 8], uv: [f32; 2]) {
        let uv = [uv; 4];
        for face in [
            [c[0], c[4], c[5], c[1]],
            [c[3], c[2], c[6], c[7]],
            [c[0], c[3], c[7], c[4]],
            [c[1], c[5], c[6], c[2]],
        ] {
            self.quad(face, uv);
        }
    }

    /// A square beam `size` thick from `a` to `b`, one pair of its faces facing `across`
    /// (horizontal, square to the beam).
    fn beam(&mut self, a: Vec3, b: Vec3, across: Vec2, size: f32) {
        let x = Vec3::new(across.x, 0.0, across.y) * size / 2.0;
        let y = (b - a).cross(x).normalize_or_zero() * size / 2.0;
        let corners = |p: Vec3| [p + y - x, p + y + x, p - y + x, p - y - x];
        let (front, back) = (corners(a), corners(b));
        let c = [
            front[0], front[1], front[2], front[3], back[0], back[1], back[2], back[3],
        ];
        self.sides(c, UV_STEEL);
        self.quad(front, [UV_STEEL; 4]);
        self.quad(back, [UV_STEEL; 4]);
    }

    fn build(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// The stripes (top half, diagonal, repeating along `u`), white and steel (bottom half).
fn texture() -> Image {
    let size = TEXTURE;
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let [r, g, b] = if y < size / 2 {
                // `v` 0.03..0.47 is the board's height: down it is along it (45°).
                let down = (y as f32 + 0.5) / size as f32;
                let down = (down - 0.03) / 0.44 * BOARD / STRIPES;
                let u = (x as f32 + 0.5) / size as f32;
                if (u - down).rem_euclid(1.0) < 0.5 {
                    RED
                } else {
                    WHITE
                }
            } else if x < size / 2 {
                WHITE
            } else {
                STEEL
            };
            data.extend_from_slice(&[r, g, b, 255]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    /// On every barrier of the repo's routes, the feet stand on the ground at each end
    /// (also where the road slopes across), and the top is `BARRIER_HEIGHT` over it.
    #[test]
    fn a_barrier_stands_on_the_ground_at_both_ends() {
        let terrain = Terrain::baked();
        let mut events = super::super::parse(super::super::LIST).unwrap();
        super::super::resolve(&mut events, &terrain).unwrap();
        let mut sloped = 0;
        let barriers: Vec<_> = (events.iter().flat_map(|e| &e.routes))
            .flat_map(|r| &r.barriers)
            .collect();
        assert!(barriers.len() >= 3);
        for barrier in barriers {
            let (origin, mesh) = barrier_mesh(&terrain, barrier);
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("no positions");
            };
            let side = barrier.out.perp();
            let half = barrier.width / 2.0;
            let ground = |p: Vec2| terrain.ground(p.x, p.y, f32::INFINITY).height;
            let (left, right) = (
                ground(barrier.at - side * half),
                ground(barrier.at + side * half),
            );
            if (left - right).abs() > 0.05 {
                sloped += 1;
            }
            for end in [-1.0, 1.0] {
                // The points near this end, in the map.
                let near: Vec<Vec3> = (positions.iter())
                    .map(|&p| Vec3::from(p) + origin)
                    .filter(|p| {
                        let across = (p.xz() - barrier.at).dot(side) * end;
                        across > half - FOOT_IN - LEG
                    })
                    .collect();
                let lowest = near.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
                let highest = near.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
                let under = ground(barrier.at + side * (half - FOOT_IN) * end);
                assert!(
                    (lowest - under).abs() < 0.03,
                    "{barrier:?}: feet at {lowest}, ground {under}"
                );
                let end_ground = if end < 0.0 { left } else { right };
                assert!(
                    (highest - end_ground - BARRIER_HEIGHT).abs() < 0.05,
                    "{barrier:?}: top at {highest}, ground {end_ground}"
                );
            }
        }
        assert!(sloped > 0, "a barrier where the road slopes across");
    }
}
