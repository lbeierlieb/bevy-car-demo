//! Crops in the fields, moving in the wind. Only seen: cars drive through them as over the
//! field (`Surface::Field`), nothing is flattened, nothing goes to the server.
//!
//! - The canopy: per chunk, a surface at the crop's height over the cells of ripe grain
//!   (land class 2) and green crop (5), on the ground as its mesh draws it
//!   (`Terrain::drawn_land`), with a skirt down into the ground at every edge. The edges
//!   come from marching squares over the cells' middles (`Samples`, each point's crop
//!   smoothed over its neighbours), so they run smoothly instead of stepping along the
//!   cells, and keep `KEEP_OFF` from roads, tracks, paths and
//!   streams (`Terrain::road_clearance`), interpolated, so they follow a road's edge. Each
//!   crop is inset by `INSET`, so a ripe field and a green one side by side have their
//!   skirts apart (no z-fighting). Stubble, ploughed fields and everything else: none.
//!   Receives shadows, casts none.
//! - Near tufts (`TuftTiles`): within `TUFT_FADE` of the camera, tiles of `TILE` m with
//!   thin crossed blades sticking out of the canopy, as many as `TUFTS` per m², built as
//!   the camera moves; the shader folds them into the canopy towards the ring's edge, so
//!   nothing pops.
//! - `CropMaterial` (`shaders/crop.wesl`): gust waves rolling downwind (two wave trains,
//!   `WAVELENGTHS`, travelling `SPEED` m/s, faster and deeper in a gust; the phase is
//!   kept here, so the shader never sees a large time), the tops bending downwind up to
//!   `BEND`, the normal tipping with them and bent crop showing lighter (sheen). Skirt
//!   bottoms (and tufts' feet below the canopy) don't move. The wind is `wind::Wind`'s.
//!
//! The graphics setting "Crops" (`graphics::Crops`): off, the canopy, the canopy and the
//! tufts.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::platform::collections::HashMap;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Face, ShaderType};
use bevy::shader::ShaderRef;

use crate::graphics::{Crops, Graphics};
use crate::terrain::{Terrain, hash};
use crate::wind::Wind;

/// A kind of crop: the land class it grows on, its height (m), the colour of its top and
/// of its ears (the tufts), how far its tufts stick out of the canopy (m, least and most).
pub struct Crop {
    pub class: u8,
    pub height: f32,
    pub top: Vec3,
    pub ear: Vec3,
    pub lift: (f32, f32),
}

/// Ripe grain (golden, a little lighter than its field's ground) and green crop.
pub const CROPS: [Crop; 2] = [
    Crop {
        class: 2,
        height: 0.9,
        top: Vec3::new(0.80, 0.66, 0.37),
        ear: Vec3::new(0.86, 0.72, 0.42),
        lift: (0.1, 0.26),
    },
    Crop {
        class: 5,
        height: 0.6,
        top: Vec3::new(0.38, 0.56, 0.21),
        ear: Vec3::new(0.45, 0.62, 0.25),
        lift: (0.06, 0.18),
    },
];

/// How far crops keep from the edge of roads, tracks, paths and streams' beds (m).
pub const KEEP_OFF: f32 = 1.0;
/// How far each crop's edge is drawn in from where its cells end (m).
const INSET: f32 = 0.1;
/// The skirt reaches this far into the ground (m).
const SKIRT_BELOW: f32 = 0.15;
/// The skirt's colour at its foot and its top, of the crop's top.
const SKIRT_SHADE: (f32, f32) = (0.62, 0.9);
/// How far the colour of the canopy's squares varies (±).
const JITTER: f32 = 0.025;

/// How far the crop's tops bend downwind at most (m, in a full gust).
pub const BEND: f32 = 0.25;
/// The steady lean and the waves' depth, in a lull and a full gust (shares of `BEND`).
const LEAN: (f32, f32) = (0.08, 0.35);
const DEPTH: (f32, f32) = (0.25, 0.65);
/// How much lighter bent crop shows, in a lull and a full gust.
const SHEEN: (f32, f32) = (0.25, 0.5);
/// The two wave trains' lengths (m) and how fast they roll downwind (m/s, lull and gust).
pub const WAVELENGTHS: (f32, f32) = (12.0, 19.0);
pub const SPEED: (f32, f32) = (3.0, 5.0);

/// Tufts: the tiles' side (m), how many per m², and from where they fold into the canopy
/// to where they're gone (m from the camera).
pub const TILE: f32 = 16.0;
pub const TUFTS: f32 = 5.0;
pub const TUFT_FADE: (f32, f32) = (28.0, 40.0);
/// A tuft's blades start this far under the canopy's top (m) and are this wide (m).
const TUFT_FOOT: f32 = 0.12;
const BLADE_WIDTH: f32 = 0.09;
/// Tiles are built each frame until this much time has gone (s), at least one.
const TUFT_BUDGET: f32 = 0.002;

pub struct CropsPlugin;

impl Plugin for CropsPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/crop.wesl");
        app.add_plugins(MaterialPlugin::<CropMaterial>::default())
            .init_resource::<Waves>()
            .init_resource::<TuftTiles>()
            .add_systems(Startup, setup)
            .add_systems(Update, roll)
            .add_systems(PostUpdate, (blow, stream_tufts));
    }
}

pub type CropMaterial = ExtendedMaterial<StandardMaterial, CropLook>;

/// The one material of every chunk's canopy and the tufts.
#[derive(Resource)]
pub struct CropMaterialHandle(pub Handle<CropMaterial>);

/// What the shader is told (vectors of four: WebGL 2 wants 16 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct CropUniforms {
    /// Which way it blows (x, y: the map's x and z), the steady lean and the waves' depth
    /// (z, w: m at the top).
    pub wind: Vec4,
    /// The wave trains' phases (x, y: cycles), the sheen (z).
    pub waves: Vec4,
    /// The camera (x, y: the map's x and z), where tufts start folding and where they're
    /// gone (z, w: m).
    pub eye: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct CropLook {
    #[uniform(100)]
    #[reflect(ignore)]
    pub uniforms: CropUniforms,
}

impl MaterialExtension for CropLook {
    fn vertex_shader() -> ShaderRef {
        "embedded://car_sim/shaders/crop.wesl".into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        "embedded://car_sim/shaders/crop.wesl".into()
    }
}

fn setup(mut commands: Commands, mut materials: ResMut<Assets<CropMaterial>>) {
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial {
            perceptual_roughness: 0.9,
            // The blades are seen from both sides, lit by their (upward) normal either
            // way.
            cull_mode: None::<Face>,
            ..default()
        },
        extension: CropLook::default(),
    });
    commands.insert_resource(CropMaterialHandle(material));
}

/// Where the wave trains are (cycles, 0..1), rolled on with the wind.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct Waves {
    pub phase: Vec2,
}

impl Waves {
    /// Rolls the waves on by `dt` (s) at the gust's speed.
    pub fn roll(&mut self, gust: f32, dt: f32) {
        let speed = SPEED.0 + (SPEED.1 - SPEED.0) * gust.clamp(0.0, 1.0);
        let step = Vec2::new(speed / WAVELENGTHS.0, 0.9 * speed / WAVELENGTHS.1) * dt;
        self.phase = (self.phase + step).fract();
    }
}

fn roll(time: Res<Time>, wind: Res<Wind>, mut waves: ResMut<Waves>) {
    waves.roll(wind.gust, time.delta_secs());
}

impl CropUniforms {
    pub fn of(wind: &Wind, waves: &Waves, eye: Vec2) -> Self {
        let g = wind.gust.clamp(0.0, 1.0);
        let share = |(lull, gust): (f32, f32)| lull + (gust - lull) * g;
        let to = Wind::toward();
        Self {
            wind: Vec4::new(to.x, to.y, BEND * share(LEAN), BEND * share(DEPTH)),
            waves: Vec4::new(waves.phase.x, waves.phase.y, share(SHEEN), 0.0),
            eye: Vec4::new(eye.x, eye.y, TUFT_FADE.0, TUFT_FADE.1),
        }
    }
}

/// Tells the crops' material the wind and the camera now.
fn blow(
    wind: Res<Wind>,
    waves: Res<Waves>,
    camera: Query<&GlobalTransform, With<Camera3d>>,
    material: Option<Res<CropMaterialHandle>>,
    mut materials: ResMut<Assets<CropMaterial>>,
) {
    let Some(material) = material else {
        return;
    };
    let eye = camera
        .iter()
        .next()
        .map_or(Vec2::ZERO, |c| c.translation().xz());
    let uniforms = CropUniforms::of(&wind, &waves, eye);
    if materials
        .get(&material.0)
        .is_some_and(|m| m.extension.uniforms != uniforms)
        && let Some(mut m) = materials.get_mut(&material.0)
    {
        m.extension.uniforms = uniforms;
    }
}

/// Crop triangles, every one with its own vertices: per vertex its colour, how far it
/// bends (UV0: a share of the top's bend, which the shader squares; 0 at the skirt's
/// foot, 1 on the canopy, more up a tuft) and the crop's height, and how far a tuft's tip
/// folds down into the canopy towards the ring's edge (UV1, m; 0 elsewhere).
#[derive(Default)]
pub struct CropMesh {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    bend: Vec<[f32; 2]>,
    fold: Vec<[f32; 2]>,
}

/// One vertex for `CropMesh::triangle`.
#[derive(Clone, Copy)]
struct Corner {
    at: Vec3,
    color: Vec3,
    bend: f32,
    fold: f32,
}

impl CropMesh {
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    pub fn triangles(&self) -> usize {
        self.positions.len() / 3
    }

    /// A triangle wound to face `outward`, its normal `normal` (its own if `None`).
    fn triangle(
        &mut self,
        [a, mut b, mut c]: [Corner; 3],
        height: f32,
        outward: Vec3,
        normal: Option<Vec3>,
    ) {
        let mut own = (b.at - a.at).cross(c.at - a.at).normalize_or_zero();
        if own.dot(outward) < 0.0 {
            (b, c, own) = (c, b, -own);
        }
        let normal = normal.unwrap_or(own);
        for v in [a, b, c] {
            self.positions.push(v.at.to_array());
            self.normals.push(normal.to_array());
            self.colors.push(v.color.extend(1.0).to_array());
            self.bend.push([v.bend, height]);
            self.fold.push([v.fold, 0.0]);
        }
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
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.bend)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.fold)
        .with_inserted_indices(Indices::U32(indices))
    }
}

/// How far inside each crop's edge the points of a square grid at the full-detail cells'
/// middles are (m, about; negative outside): what the edges are marched over. A point's
/// crop is smoothed over its neighbours (1-2-1 each way), so an edge running across the
/// cells at a slant comes out as a smooth line instead of stairs cut at 45°, and it keeps
/// `KEEP_OFF` from roads, tracks, paths and streams.
struct Samples {
    first: Vec2,
    side: usize,
    cell: f32,
    /// Per crop (as `CROPS`), per point, row-major.
    values: [Vec<f32>; 2],
}

impl Samples {
    /// `side` × `side` points from `first` (a cell's middle) on; `None` if no crop grows
    /// near any.
    fn new(terrain: &Terrain, first: Vec2, side: usize) -> Option<Self> {
        let cell = terrain.cell_size();
        // The classes one point further round.
        let wide = side + 2;
        let classes: Vec<u8> = (0..wide * wide)
            .map(|k| {
                let p = first + (Vec2::new((k % wide) as f32, (k / wide) as f32) - 1.0) * cell;
                terrain.land_class(p.x, p.y)
            })
            .collect();
        if !classes.iter().any(|&c| crop_of(c).is_some()) {
            return None;
        }
        let mut values = [
            vec![-2.0 - INSET; side * side],
            vec![-2.0 - INSET; side * side],
        ];
        for k in 0..side * side {
            let (i, j) = (k % side + 1, k / side + 1);
            let mut near = [0.0f32; 2];
            for dj in 0..3 {
                for di in 0..3 {
                    let weight = [1.0, 2.0, 1.0][di] * [1.0, 2.0, 1.0][dj] / 16.0;
                    let class = classes[(j + dj - 1) * wide + i + di - 1];
                    for (n, crop) in CROPS.iter().enumerate() {
                        near[n] += weight * if class == crop.class { 1.0 } else { -1.0 };
                    }
                }
            }
            if near.iter().all(|&n| n <= -1.0) {
                continue;
            }
            let p = first + Vec2::new((k % side) as f32, (k / side) as f32) * cell;
            let clear = terrain.road_clearance(p, 2.0) - KEEP_OFF;
            for (values, near) in values.iter_mut().zip(near) {
                // Across an edge the smoothed share goes from 0.5 to −0.5 between two
                // points (2 m): doubled, it's about metres.
                values[k] = (2.0 * near).min(clear) - INSET;
            }
        }
        Some(Self {
            first,
            side,
            cell,
            values,
        })
    }

    fn point(&self, i: usize, j: usize) -> Vec2 {
        self.first + Vec2::new(i as f32, j as f32) * self.cell
    }

    /// How far inside crop `n`'s edge point (i, j) is.
    fn value(&self, n: usize, i: usize, j: usize) -> f32 {
        self.values[n][j * self.side + i]
    }

    /// `value` between the points (bilinear, as the marching squares' edges).
    fn value_at(&self, n: usize, p: Vec2) -> f32 {
        let g = (p - self.first) / self.cell;
        let max = (self.side - 2) as f32;
        let (i, j) = (g.x.floor().clamp(0.0, max), g.y.floor().clamp(0.0, max));
        let (fx, fy) = (g.x - i, g.y - j);
        let (i, j) = (i as usize, j as usize);
        let v = |di: usize, dj: usize| self.value(n, i + di, j + dj);
        let bottom = v(0, 0) + (v(1, 0) - v(0, 0)) * fx;
        let top = v(0, 1) + (v(1, 1) - v(0, 1)) * fx;
        bottom + (top - bottom) * fy
    }
}

/// The crop growing on land of `class`, if any.
pub fn crop_of(class: u8) -> Option<&'static Crop> {
    CROPS.iter().find(|c| c.class == class)
}

/// The canopy of chunk `index` (see the module's notes).
pub fn canopy(terrain: &Terrain, index: usize, mesh: &mut CropMesh) {
    let (lo, _) = terrain.chunk_bounds(index);
    let cells = terrain.chunk_cells();
    let cell = terrain.cell_size();
    // The cells' middles of this chunk and the first row and column of the next, so the
    // squares between them tile the map.
    let Some(samples) = Samples::new(terrain, lo + cell / 2.0, cells + 1) else {
        return;
    };
    let top =
        |crop: &Crop, p: Vec2| Vec3::new(p.x, terrain.drawn_land(p.x, p.y) + crop.height, p.y);
    let foot = |p: Vec2| Vec3::new(p.x, terrain.drawn_land(p.x, p.y) - SKIRT_BELOW, p.y);
    let base = terrain.half_size() / cell;
    for (n, crop) in CROPS.iter().enumerate() {
        if samples.values[n].iter().all(|&v| v <= 0.0) {
            continue;
        }
        for j in 0..cells {
            for i in 0..cells {
                let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
                let values = corners.map(|(i, j)| samples.value(n, i, j));
                if values.iter().all(|&v| v <= 0.0) {
                    continue;
                }
                let points = corners.map(|(i, j)| samples.point(i, j));
                let world = (lo / cell + base).as_uvec2() + UVec2::new(i as u32, j as u32);
                let jitter = (hash(world.x.wrapping_mul(7919) ^ world.y.wrapping_mul(104_729))
                    - 0.5)
                    * 2.0
                    * JITTER;
                let color = crop.top + Vec3::splat(jitter);
                for piece in march(values, points) {
                    // The canopy: a fan (from the middle where a saddle joins two corners).
                    let middle = piece.iter().map(|p| p.0).sum::<Vec2>() / piece.len() as f32;
                    let on_top = |p: Vec2| Corner {
                        at: top(crop, p),
                        color,
                        bend: 1.0,
                        fold: 0.0,
                    };
                    let n = piece.len();
                    if n > 5 {
                        for k in 0..n {
                            let tri = [middle, piece[k].0, piece[(k + 1) % n].0];
                            mesh.triangle(tri.map(on_top), crop.height, Vec3::Y, None);
                        }
                    } else {
                        for k in 1..n - 1 {
                            let tri = [piece[0].0, piece[k].0, piece[k + 1].0];
                            mesh.triangle(tri.map(on_top), crop.height, Vec3::Y, None);
                        }
                    }
                    // The skirt down every stretch of edge (two crossings in a row).
                    for k in 0..n {
                        let ((a, a_edge), (b, b_edge)) = (piece[k], piece[(k + 1) % n]);
                        if !(a_edge && b_edge) {
                            continue;
                        }
                        let mut out = (b - a).perp();
                        if out.dot((a + b) / 2.0 - middle) < 0.0 {
                            out = -out;
                        }
                        let outward = Vec3::new(out.x, 0.0, out.y);
                        let up = |p: Vec2| Corner {
                            at: top(crop, p),
                            color: color * SKIRT_SHADE.1,
                            bend: 1.0,
                            fold: 0.0,
                        };
                        let down = |p: Vec2| Corner {
                            at: foot(p),
                            color: color * SKIRT_SHADE.0,
                            bend: 0.0,
                            fold: 0.0,
                        };
                        // Lit as stalks are, much from above.
                        let normal = Some((outward.normalize() + Vec3::Y * 0.8).normalize());
                        mesh.triangle([up(a), up(b), down(b)], crop.height, outward, normal);
                        mesh.triangle([up(a), down(b), down(a)], crop.height, outward, normal);
                    }
                }
            }
        }
    }
}

/// Marching squares over one square: its corners' values (counter-clockwise) and points.
/// The pieces inside (value > 0), each a polygon of points, each marked if it lies on the
/// edge (where the value crosses 0 along a side). Two edge points in a row are a stretch
/// of edge. A saddle (two opposite corners inside) is one piece if the square's middle is
/// inside, else two corners.
fn march(values: [f32; 4], points: [Vec2; 4]) -> Vec<Vec<(Vec2, bool)>> {
    let mut walk = Vec::with_capacity(8);
    for k in 0..4 {
        let (a, b) = (k, (k + 1) % 4);
        if values[a] > 0.0 {
            walk.push((points[a], false));
        }
        if (values[a] > 0.0) != (values[b] > 0.0) {
            // Always from the inside out, so the squares either side of a side find the
            // same point to the bit (no cracks).
            let (i, o) = if values[a] > 0.0 { (a, b) } else { (b, a) };
            let t = values[i] / (values[i] - values[o]);
            walk.push((points[i].lerp(points[o], t), true));
        }
    }
    let inside = values.iter().filter(|&&v| v > 0.0).count();
    let saddle = inside == 2 && (values[0] > 0.0) == (values[2] > 0.0);
    if saddle && values.iter().sum::<f32>() <= 0.0 {
        // Each inside corner with the edge points either side of it.
        let n = walk.len();
        (0..n)
            .filter(|&m| !walk[m].1)
            .map(|m| vec![walk[(m + n - 1) % n], walk[m], walk[(m + 1) % n]])
            .collect()
    } else {
        vec![walk]
    }
}

/// The tufts of the tile whose lower corner is `lo` (on the cells' grid; see the module's
/// notes).
pub fn tufts(terrain: &Terrain, lo: Vec2, mesh: &mut CropMesh) {
    let cell = terrain.cell_size();
    let cells = (TILE / cell).round() as usize;
    // One more cell's middle round the tile, so every point in it is between four.
    let Some(samples) = Samples::new(terrain, lo - cell / 2.0, cells + 2) else {
        return;
    };
    let spacing = TUFTS.recip().sqrt();
    let per_side = (TILE / spacing).round() as i32;
    let first = ((lo + terrain.half_size()) / spacing).round().as_ivec2();
    for b in 0..per_side {
        for a in 0..per_side {
            let id = first + IVec2::new(a, b);
            let seed =
                (id.x as u32).wrapping_mul(0x9e37_79b1) ^ (id.y as u32).wrapping_mul(0x85eb_ca77);
            let roll = |salt: u32| hash(seed ^ salt);
            let p =
                lo + (Vec2::new(a as f32, b as f32) + Vec2::new(roll(0x1b), roll(0x2c))) * spacing;
            let Some(n) = (0..CROPS.len()).find(|&n| samples.value_at(n, p) > 0.25) else {
                continue;
            };
            let crop = &CROPS[n];
            let ground = terrain.drawn_land(p.x, p.y);
            let foot = Vec3::new(p.x, ground + crop.height - TUFT_FOOT, p.y);
            let lift = crop.lift.0 + (crop.lift.1 - crop.lift.0) * roll(0x3d);
            let tall = TUFT_FOOT + lift;
            let lean = Vec2::from_angle(roll(0x4e) * std::f32::consts::TAU) * 0.04;
            let tip = foot + Vec3::new(lean.x, tall, lean.y);
            let shade = 0.88 + 0.24 * roll(0x5f);
            let turn = roll(0x60) * std::f32::consts::PI;
            for k in 0..2 {
                let across = Vec2::from_angle(turn + k as f32 * std::f32::consts::FRAC_PI_2)
                    * (BLADE_WIDTH / 2.0);
                let side = Vec3::new(across.x, 0.0, across.y);
                let at_foot = |at: Vec3| Corner {
                    at,
                    color: crop.ear * shade * 0.7,
                    bend: 1.0,
                    fold: 0.0,
                };
                let blade = [
                    at_foot(foot - side),
                    at_foot(foot + side),
                    Corner {
                        at: tip,
                        color: crop.ear * shade * 1.08,
                        bend: 1.0 + tall / crop.height,
                        fold: tall,
                    },
                ];
                // Lit as the canopy is, mostly from above, from either side.
                let normal = Vec3::new(across.y, 0.0, -across.x).normalize() * 0.35 + Vec3::Y;
                mesh.triangle(blade, crop.height, Vec3::Y, Some(normal.normalize()));
            }
        }
    }
}

/// The tufts' tiles near the camera (an entity for every tile built, `None` if it has
/// no crop).
#[derive(Resource, Default)]
struct TuftTiles {
    tiles: HashMap<IVec2, Option<Entity>>,
}

/// The lower corner of tile `tile` (on the cells' grid, from the map's corner).
fn tile_corner(terrain: &Terrain, tile: IVec2) -> Vec2 {
    tile.as_vec2() * TILE - terrain.half_size()
}

/// Builds the tiles of tufts coming within `TUFT_FADE` of the camera, drops those well
/// beyond it, and all of them without the setting.
#[allow(clippy::too_many_arguments)]
fn stream_tufts(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut tiles: ResMut<TuftTiles>,
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Query<&GlobalTransform, With<Camera3d>>,
    graphics: Option<Res<Graphics>>,
    material: Option<Res<CropMaterialHandle>>,
    mut reloads: MessageReader<crate::scenery::Reload>,
) {
    let on = graphics.is_none_or(|g| g.crops == Crops::Tufts);
    let reloaded = reloads.read().count() > 0;
    let (Some(material), Ok(camera), true, false) = (material, camera.single(), on, reloaded)
    else {
        for (_, entity) in tiles.tiles.drain() {
            if let Some(entity) = entity {
                commands.entity(entity).despawn();
            }
        }
        return;
    };
    let eye = camera.translation().xz();
    let from_eye = |tile: IVec2| {
        let lo = tile_corner(&terrain, tile);
        eye.clamp(lo, lo + TILE).distance(eye)
    };
    tiles.tiles.retain(|&tile, entity| {
        let keep = from_eye(tile) < TUFT_FADE.1 + TILE;
        if !keep && let Some(entity) = entity {
            commands.entity(*entity).despawn();
        }
        keep
    });
    let at = ((eye + terrain.half_size()) / TILE).floor().as_ivec2();
    let reach = (TUFT_FADE.1 / TILE).ceil() as i32 + 1;
    let mut wanted: Vec<(IVec2, f32)> = (-reach..=reach)
        .flat_map(|b| (-reach..=reach).map(move |a| at + IVec2::new(a, b)))
        .filter(|tile| !tiles.tiles.contains_key(tile))
        .map(|tile| (tile, from_eye(tile)))
        .filter(|&(_, d)| d < TUFT_FADE.1)
        .collect();
    wanted.sort_by(|a, b| a.1.total_cmp(&b.1));
    let start = Instant::now();
    for (tile, _) in wanted {
        let mut mesh = CropMesh::default();
        tufts(&terrain, tile_corner(&terrain, tile), &mut mesh);
        let entity = (!mesh.is_empty()).then(|| {
            commands
                .spawn((
                    Mesh3d(meshes.add(mesh.build())),
                    MeshMaterial3d(material.0.clone()),
                    NotShadowCaster,
                ))
                .id()
        });
        tiles.tiles.insert(tile, entity);
        if start.elapsed().as_secs_f32() > TUFT_BUDGET {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap as Map;

    /// A point on the map to a millimetre, for matching edges.
    fn key(p: [f32; 3]) -> (i64, i64) {
        (
            (p[0] as f64 * 1000.0).round() as i64,
            (p[2] as f64 * 1000.0).round() as i64,
        )
    }

    /// The chunks of Gerach with the most crop cells (a block of `side` × `side` around
    /// the richest), and the canopy of each.
    fn richest_block(terrain: &Terrain, side: usize) -> Vec<(usize, CropMesh)> {
        let cells = |c: usize| {
            let (lo, hi) = terrain.chunk_bounds(c);
            let mut n = 0;
            let mut p = lo + 4.0;
            while p.y < hi.y {
                while p.x < hi.x {
                    n += usize::from(crop_of(terrain.land_class(p.x, p.y)).is_some());
                    p.x += 8.0;
                }
                p = Vec2::new(lo.x + 4.0, p.y + 8.0);
            }
            n
        };
        let per_side = ((terrain.half_size().x * 2.0)
            / (terrain.chunk_cells() as f32 * terrain.cell_size()))
        .round() as usize;
        let richest = (0..terrain.chunk_count())
            .max_by_key(|&c| cells(c))
            .unwrap();
        let (cx, cz) = (richest % per_side, richest / per_side);
        let rows = terrain.chunk_count() / per_side;
        let (x0, z0) = (
            cx.saturating_sub(side / 2).min(per_side - side),
            cz.saturating_sub(side / 2).min(rows - side),
        );
        (z0..z0 + side)
            .flat_map(|z| (x0..x0 + side).map(move |x| z * per_side + x))
            .map(|c| {
                let mut mesh = CropMesh::default();
                canopy(terrain, c, &mut mesh);
                (c, mesh)
            })
            .collect()
    }

    /// The canopy grows only on ripe grain and green crop (every triangle of its top is
    /// over or beside a cell of its class), never over a road, track, path or stream (every vertex
    /// of it keeps clear of their edges).
    #[test]
    fn crops_grow_on_grain_and_green_fields_only_and_off_the_roads() {
        let terrain = Terrain::baked();
        let block = richest_block(&terrain, 4);
        let (mut tops, mut nearest) = (0, f32::MAX);
        for (_, mesh) in &block {
            for t in 0..mesh.triangles() {
                let v = 3 * t..3 * t + 3;
                let height = mesh.bend[v.start][1];
                let crop = CROPS.iter().find(|c| c.height == height).unwrap();
                for k in v.clone() {
                    let p = mesh.positions[k];
                    let clear = terrain.road_clearance(Vec2::new(p[0], p[2]), 2.0);
                    nearest = nearest.min(clear);
                }
                if v.clone().all(|k| mesh.bend[k][0] == 1.0) {
                    tops += 1;
                    let middle = v.map(|k| Vec3::from_array(mesh.positions[k])).sum::<Vec3>() / 3.0;
                    // Smoothed edges may cut a little across the next cell.
                    let near = (0..9).any(|d| {
                        let off = Vec2::new((d % 3) as f32 - 1.0, (d / 3) as f32 - 1.0) * 1.2;
                        terrain.land_class(middle.x + off.x, middle.z + off.y) == crop.class
                    });
                    assert!(near, "{middle}");
                }
            }
        }
        println!("{tops} canopy triangles, nearest a road's edge {nearest:.2} m");
        assert!(tops > 1000);
        assert!(nearest > 0.7 * KEEP_OFF, "{nearest}");
        // Nothing elsewhere: a chunk of the village has no crop on its streets.
        let mut village = CropMesh::default();
        canopy(
            &terrain,
            terrain.chunk_at(Vec2::new(-2984.5, -2007.2)),
            &mut village,
        );
        for p in &village.positions {
            assert!(terrain.road_clearance(Vec2::new(p[0], p[2]), 2.0) > 0.7 * KEEP_OFF);
        }
    }

    /// The canopy's edges are closed: every edge of its top that isn't shared with
    /// another of its triangles (over chunks too) has the skirt under it, and the skirt
    /// hangs from nothing but those edges.
    #[test]
    fn the_canopy_has_a_skirt_round_every_edge() {
        let terrain = Terrain::baked();
        let block = richest_block(&terrain, 4);
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        // Per edge (its ends), how many canopy tops and skirts have it.
        type Edge = ((i64, i64), (i64, i64));
        let mut edges: Map<Edge, (u32, u32)> = Map::new();
        let pair = |a, b| if a < b { (a, b) } else { (b, a) };
        for (c, mesh) in &block {
            let (l, h) = terrain.chunk_bounds(*c);
            (lo, hi) = (lo.min(l), hi.max(h));
            for t in 0..mesh.triangles() {
                let v: Vec<usize> = (3 * t..3 * t + 3).collect();
                let top = v.iter().all(|&k| mesh.bend[k][0] == 1.0);
                let ups: Vec<usize> = v
                    .iter()
                    .copied()
                    .filter(|&k| mesh.bend[k][0] == 1.0)
                    .collect();
                // Each crop's own edges (its height tells them apart).
                let h = (mesh.bend[v[0]][1] * 10.0) as i64;
                let k = |i: usize| {
                    let (x, z) = key(mesh.positions[i]);
                    (x * 16 + h, z)
                };
                if top {
                    for e in 0..3 {
                        edges.entry(pair(k(v[e]), k(v[(e + 1) % 3]))).or_default().0 += 1;
                    }
                } else if ups.len() == 2 {
                    edges.entry(pair(k(ups[0]), k(ups[1]))).or_default().1 += 1;
                }
            }
        }
        let on_border = |p: (i64, i64)| {
            let (x, z) = ((p.0 / 16) as f32 / 1000.0, p.1 as f32 / 1000.0);
            x < lo.x + 1.01 || z < lo.y + 1.01 || x > hi.x + 0.99 || z > hi.y + 0.99
        };
        let (mut open, mut skirted) = (0, 0);
        for ((a, b), (tops, skirts)) in &edges {
            if on_border(*a) && on_border(*b) {
                continue;
            }
            match (tops, skirts) {
                (1, 1) => skirted += 1,
                (2, 0) => {}
                _ => {
                    open += 1;
                    println!("edge {a:?} {b:?}: {tops} tops, {skirts} skirts");
                }
            }
        }
        println!("{skirted} edges skirted");
        assert!(skirted > 100);
        assert_eq!(open, 0);
    }

    /// What the crops cost: the share of Gerach's grain and green fields in coarse chunks,
    /// the canopy's triangles (most in a chunk, in all) and how long a chunk takes, and a
    /// tile of tufts'. `cargo test --profile release-dev crop_costs -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore]
    fn crop_costs() {
        let terrain = Terrain::baked();
        let mut by_step: Map<usize, (f32, usize)> = Map::new();
        let (mut most, mut total, mut slowest) = (0, 0, 0f32);
        let mut with = 0;
        for c in 0..terrain.chunk_count() {
            let (lo, hi) = terrain.chunk_bounds(c);
            let mut crop = 0.0;
            let mut p = lo + 1.0;
            while p.y < hi.y {
                while p.x < hi.x {
                    if crop_of(terrain.land_class(p.x, p.y)).is_some() {
                        crop += 4.0;
                    }
                    p.x += 2.0;
                }
                p = Vec2::new(lo.x + 1.0, p.y + 2.0);
            }
            let entry = by_step.entry(terrain.chunk_step(c)).or_default();
            entry.0 += crop;
            entry.1 += 1;
            let start = Instant::now();
            let mut mesh = CropMesh::default();
            canopy(&terrain, c, &mut mesh);
            slowest = slowest.max(start.elapsed().as_secs_f32() * 1000.0);
            most = most.max(mesh.triangles());
            total += mesh.triangles();
            with += usize::from(!mesh.is_empty());
        }
        let all: f32 = by_step.values().map(|v| v.0).sum();
        let mut steps: Vec<_> = by_step.into_iter().collect();
        steps.sort_by_key(|s| s.0);
        for (step, (area, chunks)) in steps {
            println!(
                "step {step}: {chunks} chunks, {:.1} km² of crop ({:.0} %)",
                area / 1e6,
                100.0 * area / all
            );
        }
        println!(
            "canopy: {with} chunks, at most {most} triangles, {total} in all; slowest chunk \
             {slowest:.2} ms ({} m chunks)",
            terrain.chunk_cells() as f32 * terrain.cell_size()
        );
        // Roads with a crop on both sides, for shots.
        for crop in &CROPS {
            let mut spots = 0;
            for road in terrain.roads.iter().filter(|r| !r.path && !r.bridge) {
                for pair in road.points.windows(2).step_by(7) {
                    let (p, side) = (pair[0], (pair[1] - pair[0]).normalize_or_zero().perp());
                    let grows = |off: f32| {
                        let q = p + side * off;
                        terrain.land_class(q.x, q.y) == crop.class
                    };
                    if spots < 3 && [8.0, -8.0, 30.0, -30.0].into_iter().all(grows) {
                        println!(
                            "road through class {} at {:.0},{:.0} towards {:.0},{:.0}",
                            crop.class, p.x, p.y, pair[1].x, pair[1].y
                        );
                        spots += 1;
                    }
                }
            }
        }
        let block = richest_block(&terrain, 1);
        let (lo, _) = terrain.chunk_bounds(block[0].0);
        let start = Instant::now();
        let mut tile = CropMesh::default();
        tufts(&terrain, lo + Vec2::splat(4.0 * TILE), &mut tile);
        println!(
            "a tile of tufts: {} triangles in {:.2} ms",
            tile.triangles(),
            start.elapsed().as_secs_f32() * 1000.0
        );
    }
}
