//! Crops in the fields, moving in the wind. Only seen: cars drive through them as over the
//! field (`Surface::Field`), nothing is flattened, nothing goes to the server.
//!
//! - The canopy: per chunk, a surface at the crop's height over the cells of ripe grain
//!   (land class 2) and green crop (5), on the ground as its mesh draws it
//!   (`Terrain::drawn_land`), sloping down at every edge over `SLOPE` (a rounded shoulder,
//!   `SHOULDER`) to a foot in the ground, darkening to the stems' colour, with a fringe of
//!   stems standing along it (`fringe`; in the canopy, so at all distances). The edges
//!   come from marching squares over the cells' middles (`Samples`, each point's crop
//!   smoothed over its neighbours), straightened into runs of lines (`Outline`), and
//!   where a field reaches within `BRIDGE` of a road, track, path or stream they run
//!   along it at `VERGE` (`Terrain::road_edge`), never nearer than `KEEP_OFF`. Each
//!   crop is inset by `INSET`, so a ripe field and a green one side by side have their
//!   edges apart (no z-fighting). Stubble, ploughed fields and everything else: none.
//!   Receives shadows, casts none.
//! - The ground under and round it (`soil`): where crops are drawn their fields' ground
//!   is grass, and soil (the stems' colour) inside each crop's foot, cut along it.
//! - Near tufts (`TuftTiles`): within `TUFT_FADE` of the camera, tiles of `TILE` m with
//!   thin crossed blades sticking out of the canopy, as many as `TUFTS` per m², made by
//!   the chunks' builder (`TuftBuilder`) as the camera moves; the ring shrinks with the
//!   camera's speed, to none at speed (`TuftRing`); the shader folds them into the canopy
//!   towards the ring's edge, so nothing pops.
//! - `CropMaterial` (`shaders/crop.wesl`): gust waves rolling downwind (two wave trains,
//!   `WAVELENGTHS`, travelling `SPEED` m/s, faster and deeper in a gust), the tops bending
//!   downwind up to `BEND`, the normal tipping with them and bent crop showing lighter
//!   (sheen). The edge's foot and the stems' roots (and tufts' feet below the canopy)
//!   don't move. The wind is `wind::Wind`'s, the gust as told (`wind::Told`); the shader
//!   rolls the waves on from their phases at the gust's start (`Rolling`, kept here, so it
//!   never sees a large phase) by bevy's time, and takes the camera from the view: the
//!   material is written only when the gust is told anew.
//!
//! The graphics setting "Crops" (`graphics::Crops`): off, the canopy, the canopy and the
//! tufts.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::PrimitiveTopology;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::platform::collections::HashMap;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Face, ShaderType};
use bevy::shader::ShaderRef;

use crate::graphics::{Crops, Graphics};
use crate::scenery::worker::{Builders, Reply, ToWorker};
use crate::terrain::stream::Following;
use crate::terrain::{FlatMesh, Terrain, hash};
use crate::wind::{Eased, Told, Wind};
use std::sync::Arc;

/// A kind of crop: the land class it grows on, its height (m), the colour of its top, of
/// its ears (the tufts, the fringe's tips) and of its stems low down at the edge (the
/// soil and shade between them), how far its tufts stick out of the canopy (m, least and
/// most).
pub struct Crop {
    pub class: u8,
    pub height: f32,
    pub top: Vec3,
    pub ear: Vec3,
    pub stem: Vec3,
    pub lift: (f32, f32),
}

/// Ripe grain (golden, a little lighter than its field's ground) and green crop.
pub const CROPS: [Crop; 2] = [
    Crop {
        class: 2,
        height: 0.9,
        top: Vec3::new(0.80, 0.66, 0.37),
        ear: Vec3::new(0.86, 0.72, 0.42),
        stem: Vec3::new(0.30, 0.23, 0.12),
        lift: (0.1, 0.26),
    },
    Crop {
        class: 5,
        height: 0.6,
        top: Vec3::new(0.38, 0.56, 0.21),
        ear: Vec3::new(0.45, 0.62, 0.25),
        stem: Vec3::new(0.13, 0.19, 0.07),
        lift: (0.06, 0.18),
    },
];

/// How far crops keep from the edge of roads, tracks, paths and streams' beds (m) at
/// least, and where a field reaches up to one (within `BRIDGE` of its edge), how far out
/// it ends, along it (m, the edge's foot).
pub const KEEP_OFF: f32 = 1.0;
pub const VERGE: f32 = 1.5;
pub const BRIDGE: f32 = 5.0;
/// Elsewhere edges run straight where the cells' stay within this of a line (m; in full
/// and coarse chunks).
pub const STRAIGHT: (f32, f32) = (1.5, 3.0);
/// In coarse chunks (whose classes come in blocks of 8 m) a point's crop is the share of
/// it in the square of points this far round (a box as wide as two blocks), so the
/// blocks' stairs come out as a line.
const COARSE_SMOOTHING: usize = 4;
/// How far each crop's edge is drawn in from where its cells end (m).
const INSET: f32 = 0.1;
/// The edge slopes down over this far (m, out from the canopy's edge to its foot). With
/// `INSET` not a multiple of 0.25 m: the smoothed shares are, and a point's value next to
/// 0 would give slivers.
pub const SLOPE: f32 = 0.45;
/// The edge's rings from the canopy's edge out (shares of `SLOPE` out, of the crop's
/// height up; a rounded shoulder), then the foot `FOOT_BELOW` m in the ground, at `SLOPE`.
const SHOULDER: [(f32, f32); 2] = [(0.0, 1.0), (0.3, 0.85)];
const FOOT_BELOW: f32 = 0.1;
/// Per ring and the foot: how far its colour goes from the crop's top to its stems'
/// (fake occlusion), and how far its normal tips outward (lit as stalks, much from above).
const EDGE_SHADE: [f32; 3] = [0.0, 0.3, 1.0];
const EDGE_TILT: [f32; 3] = [0.0, 0.5, 1.4];
/// The fringe of stems along every edge: one every `FRINGE_SPACING` m (on average, by
/// hash), rooted `FRINGE_ROOT` of the way down the slope, as tall as `FRINGE_HEIGHT`
/// (shares of the crop's height), up to `FRINGE_WIDTH` m wide at the top, leaning out up
/// to `FRINGE_LEAN` m and along the edge up to half that.
const FRINGE_SPACING: f32 = 0.3;
const FRINGE_ROOT: f32 = 0.7;
const FRINGE_HEIGHT: (f32, f32) = (0.85, 1.3);
const FRINGE_WIDTH: f32 = 0.07;
const FRINGE_LEAN: f32 = 0.3;
/// A stem's root is this far in the ground (m).
const FRINGE_BELOW: f32 = 0.05;
/// How far a tuft's blades' normals lean from the canopy's.
const TUFT_TILT: f32 = 0.08;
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
/// to where they're gone (m from the camera), when slow (`TuftRing`).
pub const TILE: f32 = 16.0;
pub const TUFTS: f32 = 5.0;
pub const TUFT_FADE: (f32, f32) = (28.0, 40.0);
/// A tuft's blades start this far under the canopy's top (m) and are this wide (m).
const TUFT_FOOT: f32 = 0.12;
const BLADE_WIDTH: f32 = 0.09;
/// Tufts stand at least this far inside the canopy's edge (m).
const TUFT_IN: f32 = 0.25;
/// Tiles the builder made are spawned each frame until this much time has gone (s), at
/// least one.
const TUFT_BUDGET: f32 = 0.001;

pub struct CropsPlugin;

impl Plugin for CropsPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/crop.wesl");
        app.add_plugins(MaterialPlugin::<CropMaterial>::default())
            .init_resource::<Rolling>()
            .init_resource::<TuftTiles>()
            .init_resource::<TuftRing>()
            .add_systems(Startup, setup)
            .add_systems(
                PostUpdate,
                (follow_camera, blow.after(crate::wind::tell), stream_tufts).chain(),
            );
    }
}

pub type CropMaterial = ExtendedMaterial<StandardMaterial, CropLook>;

/// The one material of every chunk's canopy and the tufts.
#[derive(Resource)]
pub struct CropMaterialHandle(pub Handle<CropMaterial>);

/// What the shader is told (vectors of four: WebGL 2 wants 16 bytes): written only when
/// the gust is told anew (`wind::Told`); the camera is the view's.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct CropUniforms {
    /// Which way it blows (x, y: the map's x and z), the steady lean in a lull and in a
    /// full gust (z, w: m at the top).
    pub wind: Vec4,
    /// The waves' depth in a lull and in a full gust (x, y: m at the top), the sheen
    /// likewise (z, w).
    pub depth: Vec4,
    /// The gust (0..1) as told (`wind::Eased::to_vec4`).
    pub gust: Vec4,
    /// The wave trains' phases at the gust's start (x, y: cycles), how fast they roll in
    /// a lull and in a full gust (z, w: m/s).
    pub waves: Vec4,
    /// The tufts' ring's share eased over the gust's times (x, y: from, to), where tufts
    /// start folding and where they're gone at a share of 1 (z, w: m from the camera).
    pub tufts: Vec4,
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

/// What the crops' material was last told: the gust as told (`wind::Told`), where the
/// wave trains were at its start (cycles, 0..1) and the tufts' ring's share
/// (`TuftRing::share`) eased over the same times. The shader rolls the waves on from
/// there as the gust eases, so the phase it sees stays small.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct Rolling {
    pub gust: Eased,
    pub phase: Vec2,
    pub share: Eased,
    told: bool,
}

impl Rolling {
    /// How far the waves rolled from `gust`'s start to `now` (m), the speed following the
    /// gust as it eases (as the shader works it out).
    pub fn rolled(gust: &Eased, now: f32) -> f32 {
        let span = gust.end - gust.start;
        let t = (now - gust.start).max(0.0);
        let eased = t.min(span);
        let gusts = gust.from * eased
            + (gust.to - gust.from) * eased * eased / (2.0 * span)
            + gust.to * (t - eased);
        SPEED.0 * t + (SPEED.1 - SPEED.0) * gusts
    }

    /// Where the wave trains are at `now` (cycles, 0..1).
    pub fn phase_at(&self, now: f32) -> Vec2 {
        let rolled = Self::rolled(&self.gust, now);
        (self.phase + rolled * Vec2::new(1.0 / WAVELENGTHS.0, 0.9 / WAVELENGTHS.1)).fract()
    }

    /// Told `gust` anew, the ring's share now `share`: the waves on to its start, the
    /// share eased from what was shown towards it.
    pub fn tell(&mut self, gust: Eased, share: f32) {
        let now = gust.start;
        if self.told {
            self.phase = self.phase_at(now);
            self.share = self.share.towards(now, share);
        } else {
            self.share = Eased::held(share, now);
        }
        (self.share.start, self.share.end) = (gust.start, gust.end);
        self.gust = gust;
        self.told = true;
    }
}

impl CropUniforms {
    pub fn of(rolling: &Rolling) -> Self {
        let to = Wind::toward();
        Self {
            wind: Vec4::new(to.x, to.y, BEND * LEAN.0, BEND * LEAN.1),
            depth: Vec4::new(BEND * DEPTH.0, BEND * DEPTH.1, SHEEN.0, SHEEN.1),
            gust: rolling.gust.to_vec4(),
            waves: Vec4::new(rolling.phase.x, rolling.phase.y, SPEED.0, SPEED.1),
            tufts: Vec4::new(
                rolling.share.from,
                rolling.share.to,
                TUFT_FADE.0,
                TUFT_FADE.1,
            ),
        }
    }
}

/// Tells the crops' material the gust and the ring when the gust is told anew (written
/// only then), and the ring the share the shader shows now.
fn blow(
    time: Res<Time>,
    told: Res<Told>,
    mut rolling: ResMut<Rolling>,
    mut ring: ResMut<TuftRing>,
    material: Option<Res<CropMaterialHandle>>,
    mut materials: ResMut<Assets<CropMaterial>>,
) {
    let Some(gust) = told.0 else {
        return;
    };
    if !rolling.told || rolling.gust != gust {
        let share = ring.share();
        rolling.tell(gust, share);
    }
    ring.shown = rolling.share.at(time.elapsed_secs_wrapped());
    let Some(material) = material else {
        return;
    };
    let uniforms = CropUniforms::of(&rolling);
    if materials
        .get(&material.0)
        .is_some_and(|m| m.extension.uniforms != uniforms)
        && let Some(mut m) = materials.get_mut(&material.0)
    {
        m.extension.uniforms = uniforms;
    }
}

/// Crop triangles, every one with its own vertices: per vertex its colour, how far it
/// bends (UV0: a share of the top's bend, which the shader squares; 0 at the edge's
/// foot and a stem's root, 1 on the canopy, more up a tuft) and the crop's height, and
/// how far a tuft's tip folds down into the canopy towards the ring's edge (UV1, m; 0
/// elsewhere).
#[derive(Default)]
pub struct CropMesh {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    bend: Vec<[f32; 2]>,
    fold: Vec<[f32; 2]>,
    /// What each triangle is (not drawn; for the tests and counts).
    parts: Vec<Part>,
}

/// What a crop triangle is part of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Top,
    Edge,
    Fringe,
    Tuft,
}

/// One vertex for `CropMesh::triangle`, its normal its own (`Vec3::ZERO`: the triangle's).
#[derive(Clone, Copy)]
struct Corner {
    at: Vec3,
    color: Vec3,
    bend: f32,
    fold: f32,
    normal: Vec3,
}

impl CropMesh {
    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    pub fn triangles(&self) -> usize {
        self.positions.len() / 3
    }

    /// How many triangles are `part`.
    pub fn count(&self, part: Part) -> usize {
        self.parts.iter().filter(|&&p| p == part).count()
    }

    /// A triangle of `part` wound to face `outward`, its normal `normal` (its own if
    /// `None`) where a corner has none of its own.
    fn triangle(
        &mut self,
        part: Part,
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
        self.parts.push(part);
        for v in [a, b, c] {
            self.positions.push(v.at.to_array());
            let n = if v.normal == Vec3::ZERO {
                normal
            } else {
                v.normal
            };
            self.normals.push(n.to_array());
            self.colors.push(v.color.extend(1.0).to_array());
            self.bend.push([v.bend, height]);
            self.fold.push([v.fold, 0.0]);
        }
    }

    /// The mesh, without indices (as `FlatMesh::build`).
    pub fn build(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.bend)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.fold)
    }
}

/// How far inside each crop's canopy the points of a square grid at the full-detail cells'
/// middles are (m, about; negative outside): what the edges are marched over. A point's
/// crop is smoothed over its neighbours (1-2-1 each way), so an edge running across the
/// cells at a slant comes out as a smoother line instead of stairs cut at 45°. Near a road,
/// track, path or stream (within `BRIDGE` of its edge) a point takes the crop growing
/// `BRIDGE` out from it if it has none of its own, and the value is at most how far it is
/// beyond the `VERGE` (`Terrain::road_edge`): a field reaching up to the road ends along
/// it at a steady verge, wherever its cells end. The canopy's edge is `SLOPE` inside where
/// the crop ends: its edge slopes down out to there.
struct Samples {
    first: Vec2,
    side: usize,
    cell: f32,
    /// Per crop (as `CROPS`), per point, row-major.
    values: [Vec<f32>; 2],
    /// Per crop, per point: whether its value is the verge's (the road's, not the cells').
    by_road: [Vec<bool>; 2],
    /// Per point, how far the canopy's edge may come towards a road (m beyond `KEEP_OFF`
    /// and the slope; negative: too near).
    guard: Vec<f32>,
}

impl Samples {
    /// `side` × `side` points from `first` (a cell's middle) on; `None` if no crop grows
    /// near any.
    fn new(terrain: &Terrain, first: Vec2, side: usize) -> Option<Self> {
        let cell = terrain.cell_size();
        // Is any crop near enough to count (as far round as the smoothing goes, and as far
        // as a point near a road looks out)?
        let m = COARSE_SMOOTHING;
        let reach = m + (BRIDGE / cell).ceil() as usize;
        let far = side + 2 * reach;
        let any = (0..far * far).any(|k| {
            let p = first + (Vec2::new((k % far) as f32, (k / far) as f32) - reach as f32) * cell;
            crop_of(terrain.land_class(p.x, p.y)).is_some()
        });
        if !any {
            return None;
        }
        // The classes as far round as the smoothing goes, near roads the crop from
        // `BRIDGE` out, and how far each point is from a road's edge.
        let wide = side + 2 * m;
        let (classes, clear): (Vec<u8>, Vec<f32>) = (0..wide * wide)
            .map(|k| {
                let p = first + (Vec2::new((k % wide) as f32, (k / wide) as f32) - m as f32) * cell;
                let own = terrain.land_class(p.x, p.y);
                let (clear, away) = terrain.road_edge(p, BRIDGE + 1.0);
                if clear < BRIDGE && crop_of(own).is_none() {
                    let q = p + away * (BRIDGE - clear);
                    (terrain.land_class(q.x, q.y), clear)
                } else {
                    (own, clear)
                }
            })
            .unzip();
        // Per crop, the sums of its share (1 in it, −1 not) over the classes up to and
        // excluding each point (summed-area tables, one row and column more).
        let sums: [Vec<i32>; 2] = std::array::from_fn(|n| {
            let mut sums = vec![0i32; (wide + 1) * (wide + 1)];
            for j in 0..wide {
                for i in 0..wide {
                    let share = if classes[j * wide + i] == CROPS[n].class {
                        1
                    } else {
                        -1
                    };
                    sums[(j + 1) * (wide + 1) + i + 1] =
                        share + sums[j * (wide + 1) + i + 1] + sums[(j + 1) * (wide + 1) + i]
                            - sums[j * (wide + 1) + i];
                }
            }
            sums
        });
        // The sum over the square of classes from (i0, j0) to (i1, j1), excluded.
        let boxed = |n: usize, (i0, j0): (usize, usize), (i1, j1): (usize, usize)| {
            let s = &sums[n];
            s[j1 * (wide + 1) + i1] - s[j0 * (wide + 1) + i1] - s[j1 * (wide + 1) + i0]
                + s[j0 * (wide + 1) + i0]
        };
        let outside = -2.0 - INSET - SLOPE;
        let mut values = [vec![outside; side * side], vec![outside; side * side]];
        let mut by_road = [vec![false; side * side], vec![false; side * side]];
        let mut guard = vec![-1.0; side * side];
        for k in 0..side * side {
            let (i, j) = (k % side + m, k / side + m);
            let clear = clear[j * wide + i];
            guard[k] = clear - KEEP_OFF - INSET - SLOPE;
            let p = first + Vec2::new((k % side) as f32, (k / side) as f32) * cell;
            // Across an edge the smoothed share goes from 1 to −1 over the smoothing's
            // width: times half that width (m), it's about metres.
            let (near, scale) = if terrain.chunk_step(terrain.chunk_at(p)) > 1 {
                let width = 2 * m + 1;
                let sum = |n| boxed(n, (i - m, j - m), (i + m + 1, j + m + 1));
                let near = [0, 1].map(|n| sum(n) as f32 / (width * width) as f32);
                (near, width as f32 * cell / 2.0)
            } else {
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
                // (1-2-1: from 0.5 to −0.5 between two points, 2 m.)
                (near, 2.0)
            };
            if near.iter().all(|&n| n <= -1.0) {
                continue;
            }
            let road = clear - VERGE - SLOPE;
            for n in 0..CROPS.len() {
                // All round in the crop near a road, the road alone says where it ends.
                let cells = if near[n] >= 1.0 && clear < BRIDGE {
                    f32::INFINITY
                } else {
                    scale * near[n] - INSET - SLOPE
                };
                values[n][k] = cells.min(road);
                by_road[n][k] = road < cells;
            }
        }
        Some(Self {
            first,
            side,
            cell,
            values,
            by_road,
            guard,
        })
    }

    fn point(&self, i: usize, j: usize) -> Vec2 {
        self.first + Vec2::new(i as f32, j as f32) * self.cell
    }

    /// How far inside crop `n`'s edge point (i, j) is.
    fn value(&self, n: usize, i: usize, j: usize) -> f32 {
        self.values[n][j * self.side + i]
    }

    /// Which way crop `n` ends at point (i, j), not on the grid's rim: down its values'
    /// slope (central differences; not normalised).
    fn out(&self, n: usize, i: usize, j: usize) -> Vec2 {
        let v = |i: usize, j: usize| self.value(n, i, j);
        Vec2::new(v(i - 1, j) - v(i + 1, j), v(i, j - 1) - v(i, j + 1))
    }
}

/// The crop growing on land of `class`, if any.
pub fn crop_of(class: u8) -> Option<&'static Crop> {
    CROPS.iter().find(|c| c.class == class)
}

/// A chunk's crop edges: the values over its squares (the cells' middles from its first
/// to the next chunk's) and where each crossing (a point of an edge on a square's side)
/// ends up once straightened (`straighten`).
pub struct Outline {
    samples: Samples,
    cells: usize,
    /// Per crop, per side (`side_key`) with a crossing: its point and which way the crop
    /// ends there (normalised).
    crossings: [HashMap<u32, (Vec2, Vec2)>; 2],
    /// Every stretch of edge in the chunk with its foot (made when first asked for).
    feet: std::sync::OnceLock<Vec<Foot>>,
}

/// A stretch of a crop's edge as the ground sees it: the canopy's edge and the foot of its
/// slope `SLOPE` out (as `edge` draws it); the band between them is under the slope.
#[derive(Clone, Copy)]
struct Foot {
    n: usize,
    edge: [Vec2; 2],
    foot: [Vec2; 2],
}

impl Foot {
    /// Whether `p` is in the band under the slope.
    fn covers(&self, p: Vec2) -> bool {
        contains(&[self.edge[0], self.edge[1], self.foot[1], self.foot[0]], p)
    }
}

/// Whether polygon `polygon` has `p` in it (even–odd).
fn contains(polygon: &[Vec2], p: Vec2) -> bool {
    let mut odd = false;
    for k in 0..polygon.len() {
        let (a, b) = (polygon[k], polygon[(k + 1) % polygon.len()]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            odd = !odd;
        }
    }
    odd
}

impl Outline {
    /// Chunk `index`'s, `None` if no crop grows near it.
    pub fn new(terrain: &Terrain, index: usize) -> Option<Self> {
        let (lo, _) = terrain.chunk_bounds(index);
        let cells = terrain.chunk_cells();
        let cell = terrain.cell_size();
        // The cells' middles of this chunk and the first row and column of the next, so the
        // squares between them tile the map, and one more round them for the edges' ways
        // out.
        let samples = Samples::new(terrain, lo - cell / 2.0, cells + 3)?;
        let tolerance = if terrain.chunk_step(index) > 1 {
            STRAIGHT.1
        } else {
            STRAIGHT.0
        };
        let mut outline = Self {
            samples,
            cells,
            crossings: [HashMap::default(), HashMap::default()],
            feet: Default::default(),
        };
        for n in 0..CROPS.len() {
            if outline.samples.values[n].iter().any(|&v| v > 0.0) {
                outline.crossings[n] = outline.straighten(n, tolerance);
            }
        }
        Some(outline)
    }

    /// Square (i, j)'s corners on the samples' grid (counter-clockwise).
    fn corners(i: usize, j: usize) -> [(usize, usize); 4] {
        [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(i, j)| (i + 1, j + 1))
    }

    /// The side between two neighbouring points of the samples' grid.
    fn side_key(&self, a: (usize, usize), b: (usize, usize)) -> u32 {
        let (i, j) = (a.0.min(b.0), a.1.min(b.1));
        ((j * self.samples.side + i) * 2 + usize::from(a.1 == b.1)) as u32
    }

    /// Where crop `n`'s edge crosses the side from point `a` (inside) to `b` (outside) on
    /// the cells' values, and which way the crop ends there.
    fn crossing(&self, n: usize, a: (usize, usize), b: (usize, usize)) -> (Vec2, Vec2) {
        let s = &self.samples;
        let (va, vb) = (s.value(n, a.0, a.1), s.value(n, b.0, b.1));
        let t = va / (va - vb);
        let out = s.out(n, a.0, a.1).lerp(s.out(n, b.0, b.1), t);
        (
            s.point(a.0, a.1).lerp(s.point(b.0, b.1), t),
            out.normalize_or_zero(),
        )
    }

    /// Crop `n`'s pieces in square (i, j) of the chunk (as `march`'s), with the
    /// straightened crossings: each a polygon of points, those on the edge with which way
    /// the crop ends there.
    #[allow(clippy::type_complexity)]
    fn pieces(&self, n: usize, i: usize, j: usize) -> Vec<Vec<(Vec2, Option<Vec2>)>> {
        let corners = Self::corners(i, j);
        let values = corners.map(|(i, j)| self.samples.value(n, i, j));
        if values.iter().all(|&v| v <= 0.0) {
            return Vec::new();
        }
        march(values)
            .into_iter()
            .map(|piece| {
                piece
                    .into_iter()
                    .map(|node| match node {
                        Node::Corner(k) => (self.samples.point(corners[k].0, corners[k].1), None),
                        Node::Cross(a, b) => {
                            let (a, b) = (corners[a], corners[b]);
                            let (at, out) = self.crossings[n]
                                .get(&self.side_key(a, b))
                                .copied()
                                .unwrap_or_else(|| self.crossing(n, a, b));
                            (at, Some(out))
                        }
                    })
                    .collect()
            })
            .collect()
    }

    /// Whether `p` (in this chunk's squares) is inside crop `n`'s canopy; `None` if it
    /// isn't in them.
    fn inside(&self, n: usize, p: Vec2) -> Option<bool> {
        let g = ((p - self.samples.first) / self.samples.cell).floor() - 1.0;
        if g.min_element() < 0.0 || g.max_element() >= self.cells as f32 {
            return None;
        }
        let pieces = self.pieces(n, g.x as usize, g.y as usize);
        Some(pieces.iter().any(|piece| {
            let points: Vec<Vec2> = piece.iter().map(|p| p.0).collect();
            contains(&points, p)
        }))
    }

    /// Every stretch of edge in the chunk (two crossings in a row of a piece, as the
    /// canopy draws them) with its foot.
    fn feet(&self) -> &[Foot] {
        self.feet.get_or_init(|| {
            let mut feet = Vec::new();
            for n in 0..CROPS.len() {
                if self.samples.values[n].iter().all(|&v| v <= 0.0) {
                    continue;
                }
                for j in 0..self.cells {
                    for i in 0..self.cells {
                        for piece in self.pieces(n, i, j) {
                            for k in 0..piece.len() {
                                let ((a, a_out), (b, b_out)) =
                                    (piece[k], piece[(k + 1) % piece.len()]);
                                if let (Some(a_out), Some(b_out)) = (a_out, b_out) {
                                    feet.push(Foot {
                                        n,
                                        edge: [a, b],
                                        foot: [a + a_out * SLOPE, b + b_out * SLOPE],
                                    });
                                }
                            }
                        }
                    }
                }
            }
            feet
        })
    }

    /// Crop `n`'s crossings, straightened: its edges are chained through the chunk's
    /// squares, cut at the points that must stay where the values put them (on the chunk's
    /// border, so neighbouring chunks agree; where the edge follows a road's verge, which is
    /// already a smooth line), and each run between them simplified (Douglas–Peucker,
    /// `tolerance`); the crossings between two points kept slide along their sides onto
    /// the line between them (not past their sides' ends, nor nearer a road than
    /// `KEEP_OFF`), and the crop ends square to it.
    fn straighten(&self, n: usize, tolerance: f32) -> HashMap<u32, (Vec2, Vec2)> {
        struct Cross {
            at: Vec2,
            out: Vec2,
            inner: Vec2,
            outer: Vec2,
            /// How far along from `inner` to `outer` it may go (share).
            reach: f32,
            fixed: bool,
            links: [u32; 2],
        }
        const NONE: u32 = u32::MAX;
        let s = &self.samples;
        let last = self.cells + 1;
        let mut crosses: HashMap<u32, Cross> = HashMap::default();
        for j in 0..self.cells {
            for i in 0..self.cells {
                let corners = Self::corners(i, j);
                let values = corners.map(|(i, j)| s.value(n, i, j));
                if values.iter().all(|&v| v <= 0.0) || values.iter().all(|&v| v > 0.0) {
                    continue;
                }
                for piece in march(values) {
                    let mut keys = Vec::with_capacity(piece.len());
                    for node in &piece {
                        let Node::Cross(a, b) = *node else {
                            keys.push(NONE);
                            continue;
                        };
                        let (a, b) = (corners[a], corners[b]);
                        let key = self.side_key(a, b);
                        keys.push(key);
                        crosses.entry(key).or_insert_with(|| {
                            let (at, out) = self.crossing(n, a, b);
                            let index = |p: (usize, usize)| p.1 * s.side + p.0;
                            let border = if a.0 == b.0 {
                                a.0 == 1 || a.0 == last
                            } else {
                                a.1 == 1 || a.1 == last
                            };
                            let (ga, gb) = (s.guard[index(a)], s.guard[index(b)]);
                            let reach = if gb < 0.0 { ga / (ga - gb) } else { 1.0 };
                            Cross {
                                at,
                                out,
                                inner: s.point(a.0, a.1),
                                outer: s.point(b.0, b.1),
                                reach: reach.min(0.98),
                                fixed: border || (s.by_road[n][index(a)] && s.by_road[n][index(b)]),
                                links: [NONE; 2],
                            }
                        });
                    }
                    // Two crossings in a row are a stretch of edge.
                    for k in 0..keys.len() {
                        let (a, b) = (keys[k], keys[(k + 1) % keys.len()]);
                        if a == NONE || b == NONE {
                            continue;
                        }
                        for (from, to) in [(a, b), (b, a)] {
                            let links = &mut crosses.get_mut(&from).unwrap().links;
                            let free = if links[0] == NONE { 0 } else { 1 };
                            links[free] = to;
                        }
                    }
                }
            }
        }
        // The chains: from each end on the chunk's border, then the loops.
        let mut keys: Vec<u32> = crosses.keys().copied().collect();
        keys.sort_unstable();
        let mut seen: HashMap<u32, ()> = HashMap::default();
        let mut chains: Vec<(Vec<u32>, bool)> = Vec::new();
        for open in [true, false] {
            for &start in &keys {
                if seen.contains_key(&start) || (open && crosses[&start].links[1] != NONE) {
                    continue;
                }
                let (mut chain, mut prev, mut at) = (vec![], NONE, start);
                let closed = loop {
                    chain.push(at);
                    seen.insert(at, ());
                    let links = crosses[&at].links;
                    let next = if links[0] == prev { links[1] } else { links[0] };
                    if next == NONE {
                        break false;
                    }
                    if next == start {
                        break true;
                    }
                    (prev, at) = (at, next);
                };
                chains.push((chain, closed));
            }
        }
        let mut done: HashMap<u32, (Vec2, Vec2)> =
            crosses.iter().map(|(&k, c)| (k, (c.at, c.out))).collect();
        for (mut chain, closed) in chains {
            let mut anchors: Vec<usize> = (0..chain.len())
                .filter(|&k| crosses[&chain[k]].fixed)
                .collect();
            if closed {
                // Start at an anchor (the first point and the farthest from it if there's
                // none) and come back to it.
                let first = anchors.first().copied().unwrap_or(0);
                chain.rotate_left(first);
                chain.push(chain[0]);
                anchors = (0..chain.len())
                    .filter(|&k| crosses[&chain[k]].fixed)
                    .collect();
                if anchors.is_empty() {
                    let at = |k: usize| crosses[&chain[k]].at;
                    let far = (1..chain.len() - 1)
                        .max_by(|&a, &b| at(a).distance(at(0)).total_cmp(&at(b).distance(at(0))))
                        .unwrap_or(0);
                    anchors = vec![0, far, chain.len() - 1];
                }
            } else {
                anchors.extend([0, chain.len() - 1]);
                anchors.sort_unstable();
                anchors.dedup();
            }
            let points: Vec<Vec2> = chain.iter().map(|k| crosses[k].at).collect();
            let mut keep = vec![false; chain.len()];
            for pair in anchors.windows(2) {
                simplify(&points, pair[0], pair[1], tolerance, &mut keep);
            }
            // Which way the crop ends square to the line from `a` to `b`, for crossing `k`.
            let square = |a: Vec2, b: Vec2, k: u32| {
                let c = &crosses[&k];
                let normal = (b - a).perp().normalize_or_zero();
                if normal.dot(c.outer - c.inner) < 0.0 {
                    -normal
                } else {
                    normal
                }
            };
            let kept: Vec<usize> = (0..chain.len()).filter(|&k| keep[k]).collect();
            for pair in kept.windows(2) {
                let (a, b) = (points[pair[0]], points[pair[1]]);
                for k in pair[0] + 1..pair[1] {
                    let c = &crosses[&chain[k]];
                    let (d, e) = (b - a, c.outer - c.inner);
                    let across = e.perp_dot(d);
                    if across.abs() < 1e-6 {
                        continue;
                    }
                    let t = ((a - c.inner).perp_dot(d) / across).clamp(0.02, c.reach.max(0.02));
                    done.insert(chain[k], (c.inner + e * t, square(a, b, chain[k])));
                }
            }
            // A corner kept (not anchored): the crop ends between its lines' ways.
            for w in kept.windows(3) {
                let k = chain[w[1]];
                if !crosses[&k].fixed {
                    let (a, m, b) = (points[w[0]], points[w[1]], points[w[2]]);
                    let out = (square(a, m, k) + square(m, b, k)).normalize_or_zero();
                    done.insert(k, (m, out));
                }
            }
        }
        done
    }
}

/// Douglas–Peucker between `points[lo]` and `points[hi]`: marks in `keep` those to keep
/// (the ends and every point further than `tolerance` from the line between those kept).
fn simplify(points: &[Vec2], lo: usize, hi: usize, tolerance: f32, keep: &mut [bool]) {
    keep[lo] = true;
    keep[hi] = true;
    if hi <= lo + 1 {
        return;
    }
    let (a, b) = (points[lo], points[hi]);
    let off = |p: Vec2| {
        let d = b - a;
        let t = ((p - a).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0);
        p.distance(a + d * t)
    };
    let (far, worst) = (lo + 1..hi)
        .map(|k| (k, off(points[k])))
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .unwrap();
    if worst > tolerance {
        simplify(points, lo, far, tolerance, keep);
        simplify(points, far, hi, tolerance, keep);
    }
}

/// The canopy of chunk `index` (see the module's notes).
pub fn canopy(terrain: &Terrain, index: usize, mesh: &mut CropMesh) {
    let Some(outline) = Outline::new(terrain, index) else {
        return;
    };
    canopy_of(terrain, index, &outline, mesh);
}

/// The canopy of chunk `index`, its outline from (or kept in) `outlines`.
pub fn canopy_kept(terrain: &Terrain, index: usize, outlines: &mut Outlines, mesh: &mut CropMesh) {
    if let Some(outline) = outlines.get(terrain, index) {
        canopy_of(terrain, index, outline, mesh);
    }
}

/// Chunk `index` and the chunks round it (on the rectangle).
fn around(terrain: &Terrain, index: usize) -> Vec<usize> {
    let per_side = terrain.chunks_x();
    let rows = terrain.chunk_count() / per_side;
    let (cx, cz) = (index % per_side, index / per_side);
    (cz.saturating_sub(1)..=(cz + 1).min(rows - 1))
        .flat_map(|z| {
            (cx.saturating_sub(1)..=(cx + 1).min(per_side - 1)).map(move |x| z * per_side + x)
        })
        .collect()
}

/// The soil under the crops in chunk `index`'s ground (`mesh`, drawn with their fields as
/// grass, `Terrain::ground_mesh`): every ground triangle the crops' outline crosses is
/// cut along it, and what's inside a crop's foot (its canopy and the band under its edge's
/// slope) takes the crop's `stem` colour (as the edge's foot: dark soil and shade), what's
/// outside stays as it was (grass, or whatever else the land is). The outlines are the
/// canopy's own (from or kept in `outlines`, this chunk's and its neighbours').
pub fn soil(terrain: &Terrain, index: usize, outlines: &mut Outlines, mesh: &mut FlatMesh) {
    let around = around(terrain, index);
    let mut any = false;
    for &c in &around {
        any |= outlines.get(terrain, c).is_some();
    }
    if !any {
        return;
    }
    let outlines = &*outlines;
    let outline = |c: usize| outlines.by_chunk.get(&c).and_then(Option::as_deref);
    // The feet reaching into the chunk (a cell round it), per cell their boxes touch.
    let cell = terrain.cell_size();
    let (lo, hi) = terrain.chunk_bounds(index);
    let lo = lo - cell;
    let side = ((hi - lo).x / cell).ceil() as usize + 1;
    let at = |p: Vec2| ((p - lo) / cell).floor().as_ivec2();
    let mut buckets: Vec<Vec<Foot>> = vec![Vec::new(); side * side];
    for &c in &around {
        for foot in outline(c).map_or(&[][..], Outline::feet) {
            let points = [foot.edge[0], foot.edge[1], foot.foot[0], foot.foot[1]];
            let (a, b) = points.iter().fold((IVec2::MAX, IVec2::MIN), |(a, b), &p| {
                (a.min(at(p)), b.max(at(p)))
            });
            let (a, b) = (a.max(IVec2::ZERO), b.min(IVec2::splat(side as i32 - 1)));
            for y in a.y..=b.y {
                for x in a.x..=b.x {
                    buckets[y as usize * side + x as usize].push(*foot);
                }
            }
        }
    }
    let near = |a: Vec2, b: Vec2| {
        let (from, to) = (
            at(a.min(b)).max(IVec2::ZERO),
            at(a.max(b)).min(IVec2::splat(side as i32 - 1)),
        );
        (from.y..=to.y)
            .flat_map(move |y| (from.x..=to.x).map(move |x| (x, y)))
            .flat_map(|(x, y)| &buckets[y as usize * side + x as usize])
    };
    // Which crop's foot a point is inside, if any (kept per vertex).
    let mut kept: HashMap<(u32, u32), Option<usize>> = HashMap::default();
    let mut crop_at = |p: Vec2| {
        *kept
            .entry((p.x.to_bits(), p.y.to_bits()))
            .or_insert_with(|| {
                let chunk = terrain.chunk_at(p - cell / 2.0);
                let canopy = outline(chunk)
                    .and_then(|o| (0..CROPS.len()).find(|&n| o.inside(n, p) == Some(true)));
                canopy.or_else(|| near(p, p).find(|f| f.covers(p)).map(|f| f.n))
            })
    };
    // Where the way from `a` (inside a foot) to `b` (outside) leaves the last foot it
    // crosses (share of the way; halfway if it crosses none).
    let leaves = |a: Vec2, b: Vec2| {
        let d = b - a;
        near(a, b)
            .filter_map(|f| {
                let e = f.foot[1] - f.foot[0];
                let across = d.perp_dot(e);
                if across.abs() < 1e-9 {
                    return None;
                }
                let w = f.foot[0] - a;
                let (t, u) = (w.perp_dot(e) / across, w.perp_dot(d) / across);
                ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
            })
            .fold(None, |best: Option<f32>, t| {
                Some(best.map_or(t, |b| b.max(t)))
            })
            .unwrap_or(0.5)
    };
    let soil = |n: usize| CROPS[n].stem.extend(1.0).to_array();
    let old = std::mem::take(mesh);
    for t in 0..old.positions.len() / 3 {
        let v = [0, 1, 2].map(|k| Vec3::from_array(old.positions[3 * t + k]));
        let colors = [0, 1, 2].map(|k| Vec4::from_array(old.colors[3 * t + k]));
        let normal = old.normals[3 * t];
        let crops = v.map(|v| crop_at(v.xz()));
        let mut push = |polygon: &[(Vec3, [f32; 4])]| {
            for k in 1..polygon.len() - 1 {
                for (p, color) in [polygon[0], polygon[k], polygon[k + 1]] {
                    mesh.positions.push(p.to_array());
                    mesh.normals.push(normal);
                    mesh.colors.push(color);
                }
            }
        };
        if crops.iter().all(Option::is_none) {
            push(&[0, 1, 2].map(|k| (v[k], colors[k].to_array())));
            continue;
        }
        // Cut along the foot: the soil inside, the rest as it was.
        let (mut inside, mut outside) = (Vec::with_capacity(4), Vec::with_capacity(4));
        for k in 0..3 {
            let l = (k + 1) % 3;
            match crops[k] {
                Some(n) => inside.push((v[k], soil(n))),
                None => outside.push((v[k], colors[k].to_array())),
            }
            if crops[k].is_some() != crops[l].is_some() {
                let (a, b) = if crops[k].is_some() { (k, l) } else { (l, k) };
                let s = leaves(v[a].xz(), v[b].xz());
                let p = v[a].lerp(v[b], s);
                inside.push((p, soil(crops[a].unwrap())));
                outside.push((p, colors[a].lerp(colors[b], s).to_array()));
            }
        }
        for polygon in [inside, outside] {
            if polygon.len() >= 3 {
                push(&polygon);
            }
        }
    }
}

/// The canopy of chunk `index` from its outline.
fn canopy_of(terrain: &Terrain, index: usize, outline: &Outline, mesh: &mut CropMesh) {
    let (lo, _) = terrain.chunk_bounds(index);
    let cells = outline.cells;
    let cell = terrain.cell_size();
    let top =
        |crop: &Crop, p: Vec2| Vec3::new(p.x, terrain.drawn_land(p.x, p.y) + crop.height, p.y);
    // Cells counted from the chunk grid's origin (fixed whichever chunks are on the map).
    let base = (-terrain.grid_origin()) / cell;
    for (n, crop) in CROPS.iter().enumerate() {
        if outline.samples.values[n].iter().all(|&v| v <= 0.0) {
            continue;
        }
        for j in 0..cells {
            for i in 0..cells {
                let pieces = outline.pieces(n, i, j);
                if pieces.is_empty() {
                    continue;
                }
                let world =
                    ((lo / cell + base).as_ivec2() + IVec2::new(i as i32, j as i32)).as_uvec2();
                let jitter = (hash(world.x.wrapping_mul(7919) ^ world.y.wrapping_mul(104_729))
                    - 0.5)
                    * 2.0
                    * JITTER;
                let color = crop.top + Vec3::splat(jitter);
                for piece in pieces {
                    // The canopy: a fan (from the middle where a saddle joins two corners).
                    let middle = piece.iter().map(|p| p.0).sum::<Vec2>() / piece.len() as f32;
                    let on_top = |p: Vec2| Corner {
                        at: top(crop, p),
                        color,
                        bend: 1.0,
                        fold: 0.0,
                        normal: Vec3::ZERO,
                    };
                    let n = piece.len();
                    if n > 5 {
                        for k in 0..n {
                            let tri = [middle, piece[k].0, piece[(k + 1) % n].0];
                            mesh.triangle(Part::Top, tri.map(on_top), crop.height, Vec3::Y, None);
                        }
                    } else {
                        for k in 1..n - 1 {
                            let tri = [piece[0].0, piece[k].0, piece[k + 1].0];
                            mesh.triangle(Part::Top, tri.map(on_top), crop.height, Vec3::Y, None);
                        }
                    }
                    // The edge and its fringe along every stretch of edge (two crossings
                    // in a row).
                    for k in 0..n {
                        let ((a, a_out), (b, b_out)) = (piece[k], piece[(k + 1) % n]);
                        let (Some(a_out), Some(b_out)) = (a_out, b_out) else {
                            continue;
                        };
                        let mut out = (b - a).perp();
                        if out.dot((a + b) / 2.0 - middle) < 0.0 {
                            out = -out;
                        }
                        let stretch = Stretch {
                            ends: [a, b],
                            outs: [a_out, b_out],
                            outward: Vec3::new(out.x, 0.0, out.y).normalize_or_zero(),
                        };
                        edge(terrain, crop, color, &stretch, mesh);
                        fringe(terrain, crop, &stretch, mesh);
                    }
                }
            }
        }
    }
}

/// A stretch of a canopy's edge: its ends, which way the crop ends at each (normalised or
/// zero) and the way out of the canopy across it.
struct Stretch {
    ends: [Vec2; 2],
    outs: [Vec2; 2],
    outward: Vec3,
}

/// The edge under a stretch: from the canopy's edge (bend 1) over the shoulder's rings
/// down to its foot in the ground `SLOPE` out (bend 0), from the crop's colour to its
/// stems'.
fn edge(terrain: &Terrain, crop: &Crop, color: Vec3, stretch: &Stretch, mesh: &mut CropMesh) {
    let ring = |r: usize, end: usize| {
        let (p, o) = (stretch.ends[end], stretch.outs[end]);
        let (out, up) = SHOULDER.get(r).copied().unwrap_or((1.0, 0.0));
        let q = p + o * (SLOPE * out);
        let ground = terrain.drawn_land(q.x, q.y);
        let y = if r < SHOULDER.len() {
            ground + crop.height * up
        } else {
            ground - FOOT_BELOW
        };
        Corner {
            at: Vec3::new(q.x, y, q.y),
            color: color.lerp(crop.stem, EDGE_SHADE[r]),
            bend: up,
            fold: 0.0,
            normal: if r == 0 {
                Vec3::ZERO
            } else {
                (Vec3::new(o.x, 0.0, o.y) * EDGE_TILT[r] + Vec3::Y).normalize()
            },
        }
    };
    let facing = stretch.outward + Vec3::Y;
    for r in 0..SHOULDER.len() {
        let (a, b, c, d) = (ring(r, 0), ring(r, 1), ring(r + 1, 1), ring(r + 1, 0));
        // The top ring faces up (the other rings have their own).
        let up = Some(Vec3::Y);
        mesh.triangle(Part::Edge, [a, b, c], crop.height, facing, up);
        mesh.triangle(Part::Edge, [a, c, d], crop.height, facing, up);
    }
}

/// The fringe of stems along a stretch: thin triangles standing on their point from the
/// slope's lower part, widening to an ear at the top, ragged in height, spacing and lean
/// (hashed from the stretch's ends), swaying with the crop (bend 0 at the root).
fn fringe(terrain: &Terrain, crop: &Crop, stretch: &Stretch, mesh: &mut CropMesh) {
    let [a, b] = stretch.ends;
    let length = a.distance(b);
    if length < 1e-4 {
        return;
    }
    let along = (b - a) / length;
    let mm = |p: Vec2| (p * 1000.0).round().as_ivec2();
    let (ka, kb) = (mm(a), mm(b));
    let seed = (ka.x as u32).wrapping_mul(0x9e37_79b1)
        ^ (ka.y as u32).wrapping_mul(0x85eb_ca77)
        ^ (kb.x as u32).wrapping_mul(0xc2b2_ae3d)
        ^ (kb.y as u32).wrapping_mul(0x27d4_eb2f);
    let count = (length / FRINGE_SPACING + hash(seed)) as u32;
    for s in 0..count {
        let roll = |salt: u32| hash(seed ^ (s.wrapping_mul(0x1656_67b1)) ^ salt);
        let t = (s as f32 + 0.15 + 0.7 * roll(0x11)) / count as f32;
        let o = stretch.outs[0].lerp(stretch.outs[1], t).normalize_or_zero();
        let p = a.lerp(b, t) + o * (SLOPE * FRINGE_ROOT);
        let root = Vec3::new(p.x, terrain.drawn_land(p.x, p.y) - FRINGE_BELOW, p.y);
        let share = FRINGE_HEIGHT.0 + (FRINGE_HEIGHT.1 - FRINGE_HEIGHT.0) * roll(0x22);
        let tall = crop.height * share;
        let lean =
            o * (FRINGE_LEAN * roll(0x33)) + along * (FRINGE_LEAN * 0.5 * (2.0 * roll(0x44) - 1.0));
        let tip = root + Vec3::new(lean.x, tall, lean.y);
        let side = along * (FRINGE_WIDTH * (0.3 + 0.4 * roll(0x55)));
        let side = Vec3::new(side.x, 0.0, side.y);
        let shade = 0.85 + 0.25 * roll(0x66);
        let normal = (Vec3::new(o.x, 0.0, o.y) * 0.6 + Vec3::Y).normalize();
        let at_top = |at: Vec3| Corner {
            at,
            color: crop.ear * shade,
            bend: share,
            fold: 0.0,
            normal,
        };
        let stem = [
            Corner {
                at: root,
                color: crop.stem,
                bend: 0.0,
                fold: 0.0,
                normal,
            },
            at_top(tip - side),
            at_top(tip + side),
        ];
        mesh.triangle(Part::Fringe, stem, crop.height, stretch.outward, None);
    }
}

/// A point of a piece of canopy in a square: a corner (0..4, counter-clockwise) or where
/// the edge crosses the side from corner a (inside) to b (outside).
#[derive(Clone, Copy)]
enum Node {
    Corner(usize),
    Cross(usize, usize),
}

/// Marching squares over one square, its corners' values counter-clockwise: the pieces
/// inside (value > 0), each a polygon. Two crossings in a row are a stretch of edge. A
/// crossing is always named from the inside corner out, so the squares either side of a
/// side find the same point (and way out) to the bit (no cracks). A saddle (two opposite
/// corners inside) is one piece if the square's middle is inside, else two corners.
fn march(values: [f32; 4]) -> Vec<Vec<Node>> {
    let mut walk = Vec::with_capacity(8);
    for k in 0..4 {
        let (a, b) = (k, (k + 1) % 4);
        if values[a] > 0.0 {
            walk.push(Node::Corner(a));
        }
        if (values[a] > 0.0) != (values[b] > 0.0) {
            let (i, o) = if values[a] > 0.0 { (a, b) } else { (b, a) };
            walk.push(Node::Cross(i, o));
        }
    }
    let inside = values.iter().filter(|&&v| v > 0.0).count();
    let saddle = inside == 2 && (values[0] > 0.0) == (values[2] > 0.0);
    if saddle && values.iter().sum::<f32>() <= 0.0 {
        // Each inside corner with the edge points either side of it.
        let n = walk.len();
        (0..n)
            .filter(|&m| matches!(walk[m], Node::Corner(_)))
            .map(|m| vec![walk[(m + n - 1) % n], walk[m], walk[(m + 1) % n]])
            .collect()
    } else {
        vec![walk]
    }
}

/// The tufts of the tile whose lower corner is `lo` (on the cells' grid; see the module's
/// notes).
pub fn tufts(terrain: &Terrain, lo: Vec2, outlines: &mut Outlines, mesh: &mut CropMesh) {
    let spacing = TUFTS.recip().sqrt();
    let per_side = (TILE / spacing).round() as i32;
    let first = ((lo - terrain.grid_origin()) / spacing).round().as_ivec2();
    for b in 0..per_side {
        for a in 0..per_side {
            let id = first + IVec2::new(a, b);
            let seed =
                (id.x as u32).wrapping_mul(0x9e37_79b1) ^ (id.y as u32).wrapping_mul(0x85eb_ca77);
            let roll = |salt: u32| hash(seed ^ salt);
            let p =
                lo + (Vec2::new(a as f32, b as f32) + Vec2::new(roll(0x1b), roll(0x2c))) * spacing;
            let Some(n) = (0..CROPS.len()).find(|&n| {
                [Vec2::ZERO, Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y]
                    .into_iter()
                    .all(|d| outlines.inside(terrain, n, p + d * TUFT_IN))
            }) else {
                continue;
            };
            let crop = &CROPS[n];
            let ground = terrain.drawn_land(p.x, p.y);
            // The canopy's slope there.
            let slope = [Vec2::X, Vec2::Y].map(|d| {
                let rise = terrain.drawn_land(p.x + d.x, p.y + d.y) - ground;
                rise.clamp(-1.0, 1.0)
            });
            let up = Vec3::new(-slope[0], 1.0, -slope[1]).normalize();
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
                    normal: Vec3::ZERO,
                };
                let blade = [
                    at_foot(foot - side),
                    at_foot(foot + side),
                    Corner {
                        at: tip,
                        color: crop.ear * shade * 1.08,
                        bend: 1.0 + tall / crop.height,
                        fold: tall,
                        normal: Vec3::ZERO,
                    },
                ];
                // Lit as the canopy round it is, or a low sun makes specks of them all.
                let normal = Vec3::new(across.y, 0.0, -across.x).normalize() * TUFT_TILT + up;
                mesh.triangle(
                    Part::Tuft,
                    blade,
                    crop.height,
                    Vec3::Y,
                    Some(normal.normalize()),
                );
            }
        }
    }
}

/// Chunks' outlines (`None`: no crop), kept while tufts near them are built. Shared (a
/// chunk built on another thread takes the ones near it along: `around`, `merge`).
#[derive(Default)]
pub struct Outlines {
    by_chunk: HashMap<usize, Option<Arc<Outline>>>,
}

impl Outlines {
    /// Chunk `chunk`'s outline (made the first time), `None` if no crop grows near it.
    fn get(&mut self, terrain: &Terrain, chunk: usize) -> Option<&Outline> {
        self.by_chunk
            .entry(chunk)
            .or_insert_with(|| Outline::new(terrain, chunk).map(Arc::new))
            .as_deref()
    }

    /// The outlines kept of chunk `index` and the chunks round it (what building its
    /// ground and canopy looks into), for a build elsewhere.
    pub fn around(&self, terrain: &Terrain, index: usize) -> Self {
        let by_chunk = (around(terrain, index).into_iter())
            .filter_map(|c| Some((c, self.by_chunk.get(&c)?.clone())))
            .collect();
        Self { by_chunk }
    }

    /// Keeps the outlines `other` made too.
    pub fn merge(&mut self, other: Self) {
        for (chunk, outline) in other.by_chunk {
            self.by_chunk.entry(chunk).or_insert(outline);
        }
    }

    /// Whether `p` is inside crop `n`'s canopy (of the chunk whose squares it's in).
    fn inside(&mut self, terrain: &Terrain, n: usize, p: Vec2) -> bool {
        let chunk = terrain.chunk_at(p - terrain.cell_size() / 2.0);
        self.get(terrain, chunk)
            .and_then(|o| o.inside(n, p))
            .unwrap_or(false)
    }

    /// Whether chunk `chunk`'s outline is made.
    fn has(&self, chunk: usize) -> bool {
        self.by_chunk.contains_key(&chunk)
    }

    /// Keeps only the outlines of the chunks `keep` says.
    pub fn retain(&mut self, keep: impl Fn(usize) -> bool) {
        self.by_chunk.retain(|&chunk, _| keep(chunk));
    }

    pub fn clear(&mut self) {
        self.by_chunk.clear();
    }

    /// Keeps only the outlines whose chunk and those round it are here (a streamed map's):
    /// those made as the whole map's, which stay so.
    fn keep_whole(&mut self, terrain: &Terrain) {
        self.retain(|chunk| {
            around(terrain, chunk).into_iter().all(|c| {
                let (lo, hi) = terrain.chunk_bounds(c);
                let middle = (lo + hi) / 2.0;
                terrain.resident(middle.x, middle.y)
            })
        });
    }
}

/// How far the tufts' ring reaches with the camera's speed (`TuftRing`): all of
/// `TUFT_FADE` up to the first (m/s, about 40 km/h), none from the second (about 85 km/h),
/// shrinking in between. At speed nobody looks at the tufts (user's decision: skip them).
pub const TUFT_SPEEDS: (f32, f32) = (11.0, 24.0);
/// The camera's speed is smoothed over about this long (s), so the ring grows and shrinks
/// smoothly (the tiles keep up, the shader folds them in and out).
const SPEED_SETTLES: f32 = 0.6;
/// A frame's move longer than this (m) is a cut (a view switched, a rescue, a far move),
/// not speed.
const JUMP: f32 = 30.0;

/// The camera's speed, smoothed, and with it how far the tufts reach (`TUFT_SPEEDS`).
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct TuftRing {
    last: Option<Vec2>,
    pub speed: f32,
    /// The share the crops' shader shows now (`Rolling::share`, eased towards `share`
    /// over `wind::TOLD_EVERY`, a little behind it).
    pub shown: f32,
}

impl TuftRing {
    /// The camera at `eye` after `dt` (s).
    pub fn follow(&mut self, eye: Vec2, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        if let Some(last) = self.last {
            let moved = eye.distance(last);
            if moved < JUMP {
                let k = 1.0 - (-dt / SPEED_SETTLES).exp();
                self.speed += (moved / dt - self.speed) * k;
            }
        }
        self.last = Some(eye);
    }

    /// The share of `TUFT_FADE` the ring reaches (1 slow, 0 fast).
    pub fn share(&self) -> f32 {
        let (slow, fast) = TUFT_SPEEDS;
        1.0 - ((self.speed - slow) / (fast - slow)).clamp(0.0, 1.0)
    }

    /// Where tufts start folding and where they're gone (m from the camera) as the shader
    /// shows it (`shown`); never the same (the shader's `smoothstep` wants them apart),
    /// however fast.
    pub fn fade(&self) -> (f32, f32) {
        let share = self.shown.max(0.01);
        (TUFT_FADE.0 * share, TUFT_FADE.1 * share)
    }

    /// How far tiles are built (m from the camera; 0: none): the ring's share or the
    /// shown one, whichever is larger, so no tile is dropped while the shader still shows
    /// it.
    pub fn reach(&self) -> f32 {
        TUFT_FADE.1 * self.share().max(self.shown)
    }
}

fn follow_camera(
    time: Res<Time>,
    camera: Query<&GlobalTransform, crate::mirrors::MainView>,
    mut ring: ResMut<TuftRing>,
) {
    if let Some(camera) = camera.iter().next() {
        ring.follow(camera.translation().xz(), time.delta_secs());
    }
}

/// How far round the camera (m) the builder keeps the outlines it made for tufts.
const OUTLINES_KEPT: f32 = TUFT_FADE.1 + TILE;

/// A tile of tufts the builder made (`TuftBuilder`) for `generation` on its map at
/// `revision`: `None` if it needed a chunk that isn't here, else its mesh (`None`: no crop
/// there).
pub struct TuftMade {
    pub generation: u32,
    pub revision: u64,
    pub tile: IVec2,
    pub mesh: Option<Option<Mesh>>,
}

/// The tufts' side of the chunks' builder (`scenery::worker`): the tiles asked for
/// (`ToWorker::Tufts`, the main thread's list replacing the one before, nearest first),
/// worked on a piece at a time (an outline, a tile) only when the builder has nothing
/// else to do, and the chunks' outlines they look into kept (only those made with every
/// chunk round them here: the whole map's).
#[derive(Default)]
pub struct TuftBuilder {
    generation: u32,
    queue: std::collections::VecDeque<IVec2>,
    eye: Vec2,
    outlines: Outlines,
}

impl TuftBuilder {
    /// The tiles wanted now, nearest first, for `generation` (another: the outlines kept
    /// dropped, a map read again), the camera at `eye`.
    pub fn ask(&mut self, generation: u32, eye: Vec2, tiles: Vec<IVec2>) {
        if generation != self.generation {
            self.outlines.clear();
            self.generation = generation;
        }
        self.queue = tiles.into();
        self.eye = eye;
    }

    pub fn busy(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Another map: no outline of the one before kept.
    pub fn new_map(&mut self) {
        self.outlines.clear();
    }

    /// Groups went (`went`) or came on `terrain`: only outlines still the whole map's
    /// kept.
    pub fn groups_changed(&mut self, terrain: &Terrain, went: bool) {
        if went {
            self.outlines.keep_whole(terrain);
        }
    }

    /// The next piece of work on `terrain` (at `revision`): an outline the next tile looks
    /// into, or the tile itself; a tile done (made, or missing ground) to hand back.
    pub fn piece(&mut self, terrain: &Terrain, revision: u64) -> Option<TuftMade> {
        let &tile = self.queue.front()?;
        let eye = self.eye;
        self.outlines.by_chunk.retain(|&chunk, _| {
            let (lo, hi) = terrain.chunk_bounds(chunk);
            eye.clamp(lo, hi).distance(eye) < OUTLINES_KEPT
        });
        let done = |mesh| {
            Some(TuftMade {
                generation: self.generation,
                revision,
                tile,
                mesh,
            })
        };
        // The outlines of the chunks it looks into first (`Outlines::inside`), each a
        // piece of work of its own (a few ms each).
        let lo = tile_corner(terrain, tile);
        let (a, b) = (
            lo - TUFT_IN - terrain.cell_size() / 2.0,
            lo + TILE + TUFT_IN - terrain.cell_size() / 2.0,
        );
        let mut chunks: Vec<usize> = [a, Vec2::new(b.x, a.y), Vec2::new(a.x, b.y), b]
            .map(|p| terrain.chunk_at(p))
            .to_vec();
        chunks.sort_unstable();
        chunks.dedup();
        if let Some(chunk) = chunks.into_iter().find(|&c| !self.outlines.has(c)) {
            let _span = crate::profile_span!("tufts: an outline");
            let ((), missed) = crate::terrain::watch_missing(|| {
                self.outlines.get(terrain, chunk);
            });
            if !missed {
                return None;
            }
            // (Made with chunks round it missing: not the whole map's.)
            self.outlines.retain(|c| c != chunk);
            self.queue.pop_front();
            return done(None);
        }
        let _span = crate::profile_span!("tufts: a tile");
        self.queue.pop_front();
        let mut mesh = CropMesh::default();
        let ((), missed) =
            crate::terrain::watch_missing(|| tufts(terrain, lo, &mut self.outlines, &mut mesh));
        if missed {
            // (The outlines made with chunks round them missing may be wrong too.)
            self.outlines.keep_whole(terrain);
            return done(None);
        }
        done(Some((!mesh.is_empty()).then(|| mesh.build())))
    }
}

/// The tufts' tiles near the camera (an entity for every tile built, `None` if it has
/// no crop), made by the chunks' builder (`TuftBuilder`).
#[derive(Resource, Default)]
struct TuftTiles {
    tiles: HashMap<IVec2, Option<Entity>>,
    /// Tiles that needed a chunk that isn't here (a streamed map's), tried again when a
    /// group came near (within `waits_for`).
    waiting: std::collections::HashSet<IVec2>,
    following: Following,
    /// The tiles the builder was last asked for and hasn't handed back.
    asked: std::collections::HashSet<IVec2>,
    /// What the builder's tiles are made for: another after a reload or the setting
    /// turned off (what it hands back of an older one is dropped).
    generation: u32,
    /// Whether tiles are wanted (a generation's are in hand or asked for).
    live: bool,
}

/// How far round a tile its tufts may look at the ground (m): its chunks' outlines look
/// into the chunks round them.
fn waits_for(terrain: &Terrain) -> f32 {
    terrain.chunk_cells() as f32 * terrain.cell_size() + crate::terrain::stream::MARGIN
}

/// The lower corner of tile `tile` (on the cells' grid, from the chunk grid's origin).
fn tile_corner(terrain: &Terrain, tile: IVec2) -> Vec2 {
    tile.as_vec2() * TILE + terrain.grid_origin()
}

/// Asks the builder for the tiles of tufts coming within the ring (`TuftRing::reach`) of
/// the camera, nearest first (the list replacing the one before, so those that left the
/// ring are dropped), spawns those it handed back (within `TUFT_BUDGET`, at least one),
/// drops those well beyond the ring, and all of them without the setting or a builder.
/// Never waits for the builder: a tile not there yet is simply not drawn.
#[allow(clippy::too_many_arguments)]
fn stream_tufts(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut tiles: ResMut<TuftTiles>,
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Query<&GlobalTransform, crate::mirrors::MainView>,
    graphics: Option<Res<Graphics>>,
    material: Option<Res<CropMaterialHandle>>,
    builders: Option<Res<Builders>>,
    ring: Res<TuftRing>,
    mut reloads: MessageReader<crate::scenery::Reload>,
    mut wanted: Local<Vec<(IVec2, f32)>>,
) {
    let on = graphics.is_none_or(|g| g.crops == Crops::Tufts);
    let reloaded = reloads.read().count() > 0;
    let tiles = &mut *tiles;
    let (Some(material), Some(builders), Ok(camera), true, false) =
        (material, builders.as_deref(), camera.single(), on, reloaded)
    else {
        for (_, entity) in tiles.tiles.drain() {
            if let Some(entity) = entity {
                commands.entity(entity).despawn();
            }
        }
        tiles.asked.clear();
        if tiles.live {
            // (What the builder hands back of these dropped, and it told to stop.)
            tiles.live = false;
            tiles.generation += 1;
            if let Some(builders) = &builders {
                builders.tell(&ToWorker::Tufts {
                    generation: tiles.generation,
                    eye: Vec2::ZERO,
                    tiles: Vec::new(),
                });
            }
        }
        return;
    };
    if !tiles.live {
        tiles.live = true;
        tiles.generation += 1;
    }
    let eye = camera.translation().xz();
    let from_eye = |tile: IVec2| {
        let lo = tile_corner(&terrain, tile);
        eye.clamp(lo, lo + TILE).distance(eye)
    };
    let reach = ring.reach();
    if let Some(followed) = tiles.following.follow(&terrain) {
        // Those waiting for a group that came are tried again, those built on ground that
        // went taken away (both rarely: the camera is where the map is here); everything
        // wanted asked again (the builder's map changed too).
        let around = waits_for(&terrain);
        let near = |tile: IVec2, groups: &[UVec2]| {
            let lo = tile_corner(&terrain, tile);
            let near = terrain.groups_in(lo - around, lo + TILE + around);
            groups.iter().any(|g| near.contains(g))
        };
        tiles
            .waiting
            .retain(|&tile| !followed.new && !near(tile, &followed.came));
        tiles.tiles.retain(|&tile, entity| {
            let keep = !near(tile, &followed.went);
            if !keep && let Some(entity) = entity {
                commands.entity(*entity).despawn();
            }
            keep
        });
        tiles.asked.clear();
    }
    // Those well beyond the ring (all of them at speed) taken away.
    tiles.tiles.retain(|&tile, entity| {
        let keep = reach > 0.0 && from_eye(tile) < reach + TILE;
        if !keep && let Some(entity) = entity {
            commands.entity(*entity).despawn();
        }
        keep
    });
    // What the builder handed back: only what's for this map as it is now and still
    // wanted (else asked again, if wanted).
    let start = Instant::now();
    while let Some(bytes) = builders.reply(Reply::Tufts) {
        let made = match TuftMade::read(&bytes) {
            Ok(made) => made,
            Err(why) => {
                warn!("The tufts the builder made: {why}");
                continue;
            }
        };
        if made.generation != tiles.generation {
            continue;
        }
        tiles.asked.remove(&made.tile);
        if made.revision != terrain.revision()
            || tiles.tiles.contains_key(&made.tile)
            || from_eye(made.tile) >= reach
        {
            continue;
        }
        match made.mesh {
            None => {
                tiles.waiting.insert(made.tile);
            }
            Some(mesh) => {
                let entity = mesh.map(|mesh| {
                    commands
                        .spawn((
                            Mesh3d(meshes.add(mesh)),
                            MeshMaterial3d(material.0.clone()),
                            NotShadowCaster,
                            // Not in the mirrors.
                            bevy::camera::visibility::RenderLayers::layer(
                                crate::mirrors::MAIN_ONLY,
                            ),
                        ))
                        .id()
                });
                tiles.tiles.insert(made.tile, entity);
            }
        }
        if start.elapsed().as_secs_f32() > TUFT_BUDGET {
            break;
        }
    }
    // Those wanted, nearest first; the builder told when they aren't those it was.
    let at = ((eye - terrain.grid_origin()) / TILE).floor().as_ivec2();
    let around = (reach / TILE).ceil() as i32 + 1;
    // (Kept from frame to frame: its room reused.)
    wanted.clear();
    wanted.extend(
        (-around..=around)
            .flat_map(|b| (-around..=around).map(move |a| at + IVec2::new(a, b)))
            .filter(|tile| !tiles.tiles.contains_key(tile) && !tiles.waiting.contains(tile))
            .map(|tile| (tile, from_eye(tile)))
            .filter(|&(_, d)| d < reach),
    );
    if wanted.len() == tiles.asked.len() && wanted.iter().all(|(t, _)| tiles.asked.contains(t)) {
        return;
    }
    wanted.sort_by(|a, b| a.1.total_cmp(&b.1));
    tiles.asked = wanted.iter().map(|&(tile, _)| tile).collect();
    builders.tell(&ToWorker::Tufts {
        generation: tiles.generation,
        eye,
        tiles: wanted.iter().map(|&(tile, _)| tile).collect(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{RoadRibbons, ground_color};
    use bevy::mesh::VertexAttributeValues;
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
        let per_side = terrain.chunks_x();
        let richest = (0..terrain.chunk_count())
            .filter(|&c| terrain.has_chunk(c))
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
                if mesh.parts[t] == Part::Top {
                    tops += 1;
                    let middle = v.map(|k| Vec3::from_array(mesh.positions[k])).sum::<Vec3>() / 3.0;
                    // Smoothed edges may cut a little across the next cell (in coarse
                    // chunks across the next block); near a road the crop from `BRIDGE`
                    // out reaches up to the verge.
                    let reach = if terrain.chunk_step(terrain.chunk_at(middle.xz())) > 1 {
                        5.0
                    } else {
                        1.2
                    };
                    let grows = |p: Vec2| {
                        (0..9).any(|d| {
                            let off = Vec2::new((d % 3) as f32 - 1.0, (d / 3) as f32 - 1.0) * reach;
                            terrain.land_class(p.x + off.x, p.y + off.y) == crop.class
                        })
                    };
                    let (clear, away) = terrain.road_edge(middle.xz(), 6.0);
                    let near = grows(middle.xz())
                        || (clear < BRIDGE && grows(middle.xz() + away * (BRIDGE - clear)));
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
    /// another of its triangles (over chunks too) has the sloping edge under it, and the
    /// edge hangs from nothing but those.
    #[test]
    fn the_canopy_has_a_sloping_edge_round_every_edge() {
        let terrain = Terrain::baked();
        let block = richest_block(&terrain, 4);
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        // Per edge (its ends), how many canopy tops and sloping edges have it.
        type Edge = ((i64, i64), (i64, i64));
        let mut edges: Map<Edge, (u32, u32)> = Map::new();
        let pair = |a, b| if a < b { (a, b) } else { (b, a) };
        for (c, mesh) in &block {
            let (l, h) = terrain.chunk_bounds(*c);
            (lo, hi) = (lo.min(l), hi.max(h));
            for t in 0..mesh.triangles() {
                let v: Vec<usize> = (3 * t..3 * t + 3).collect();
                let top = mesh.parts[t] == Part::Top;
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
                } else if mesh.parts[t] == Part::Edge && ups.len() == 2 {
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

    /// The edge sways at its top and stands still at its foot (bend 1 at the canopy's
    /// height, 0 in the ground, between on the shoulder), as stems' roots do; and every
    /// stretch of edge has its fringe of stems.
    #[test]
    fn the_edge_bends_at_its_top_only_and_has_a_fringe_all_along() {
        let terrain = Terrain::baked();
        let block = richest_block(&terrain, 3);
        let (mut feet, mut tops, mut length) = (0, 0, 0.0);
        let mut roots: Map<(i32, i32), Vec<Vec2>> = Map::new();
        let mut stretches = vec![];
        let mut fringe = 0;
        for (_, mesh) in &block {
            for t in 0..mesh.triangles() {
                let v = 3 * t..3 * t + 3;
                let height = mesh.bend[v.start][1];
                let at = |k: usize| Vec3::from_array(mesh.positions[k]);
                let ground = |k: usize| terrain.drawn_land(at(k).x, at(k).z);
                match mesh.parts[t] {
                    Part::Edge => {
                        for k in v.clone() {
                            let (bend, y) = (mesh.bend[k][0], at(k).y - ground(k));
                            assert!((0.0..=1.0).contains(&bend), "{bend}");
                            if bend == 0.0 {
                                feet += 1;
                                assert!(y < -0.05, "a foot {y} m over the ground");
                            } else if bend == 1.0 {
                                tops += 1;
                                assert!((y - height).abs() < 1e-3, "a top {y} m up");
                            } else {
                                assert!(y > 0.0 && y < height, "the shoulder {y} m up");
                            }
                        }
                        let ups: Vec<usize> = v.filter(|&k| mesh.bend[k][0] == 1.0).collect();
                        if ups.len() == 2 {
                            let (a, b) = (at(ups[0]).xz(), at(ups[1]).xz());
                            length += a.distance(b);
                            stretches.push((a, b));
                        }
                    }
                    Part::Fringe => {
                        fringe += 1;
                        let root: Vec<usize> = v.filter(|&k| mesh.bend[k][0] == 0.0).collect();
                        assert_eq!(root.len(), 1);
                        assert!(at(root[0]).y < ground(root[0]), "a root over the ground");
                        let p = at(root[0]).xz();
                        let cell = (p / 2.0).floor().as_ivec2();
                        roots.entry((cell.x, cell.y)).or_default().push(p);
                    }
                    _ => {}
                }
            }
        }
        println!(
            "{feet} feet, {tops} tops, {length:.0} m of edge, {fringe} stems ({:.2} m apart)",
            length / fringe as f32
        );
        assert!(feet > 100 && tops > 100);
        // As many stems as the spacing gives, and one near every stretch longer than it.
        let expected = length / FRINGE_SPACING;
        assert!(
            (fringe as f32 - expected).abs() < 0.1 * expected,
            "{fringe}"
        );
        let mut bare = 0;
        for (a, b) in stretches
            .iter()
            .filter(|(a, b)| a.distance(*b) > FRINGE_SPACING)
        {
            let middle = (*a + *b) / 2.0;
            let cell = (middle / 2.0).floor().as_ivec2();
            let near = (0..9).any(|d| {
                let key = (cell.x + d % 3 - 1, cell.y + d / 3 - 1);
                roots.get(&key).is_some_and(|ps| {
                    ps.iter()
                        .any(|p| p.distance(middle) < a.distance(*b) / 2.0 + SLOPE + 0.1)
                })
            });
            bare += usize::from(!near);
        }
        assert_eq!(bare, 0, "stretches without a stem");
    }

    /// The top edges of the canopy's slopes in `block`: per stretch its ends and the crop's
    /// height.
    fn stretches(block: &[(usize, CropMesh)]) -> Vec<(Vec2, Vec2, f32)> {
        let mut out = vec![];
        for (_, mesh) in block {
            for t in 0..mesh.triangles() {
                let v = 3 * t..3 * t + 3;
                let ups: Vec<usize> = v.clone().filter(|&k| mesh.bend[k][0] == 1.0).collect();
                // Each stretch has two triangles in its top ring; the one with both top
                // corners.
                if mesh.parts[t] == Part::Edge && ups.len() == 2 {
                    let at = |k: usize| Vec3::from_array(mesh.positions[k]).xz();
                    out.push((at(ups[0]), at(ups[1]), mesh.bend[v.start][1]));
                }
            }
        }
        out
    }

    /// Where a field reaches up to a road, its edge runs along it at the verge: walking
    /// along every road's edge beside a field (the crop 3 and 5 m out and 2 m either way,
    /// that road the nearest), the canopy starts `VERGE` + `SLOPE` out (its edge; the slope's foot at
    /// the verge), ± 0.3 m.
    #[test]
    fn along_a_road_the_crop_ends_at_a_steady_verge() {
        let terrain = Terrain::baked();
        let block = richest_block(&terrain, 4);
        // The canopy's tops, by the 2 m cells they touch.
        let mut tops: Map<(i32, i32), Vec<[Vec2; 3]>> = Map::new();
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        for (c, mesh) in &block {
            let (l, h) = terrain.chunk_bounds(*c);
            (lo, hi) = (lo.min(l), hi.max(h));
            for t in (0..mesh.triangles()).filter(|&t| mesh.parts[t] == Part::Top) {
                let tri = [0, 1, 2].map(|k| Vec3::from_array(mesh.positions[3 * t + k]).xz());
                let (a, b) = (
                    tri[0].min(tri[1]).min(tri[2]),
                    tri[0].max(tri[1]).max(tri[2]),
                );
                for z in (a.y / 2.0).floor() as i32..=(b.y / 2.0).floor() as i32 {
                    for x in (a.x / 2.0).floor() as i32..=(b.x / 2.0).floor() as i32 {
                        tops.entry((x, z)).or_default().push(tri);
                    }
                }
            }
        }
        let inside = |p: Vec2| {
            let cell = (p / 2.0).floor().as_ivec2();
            tops.get(&(cell.x, cell.y)).is_some_and(|tris| {
                tris.iter().any(|[a, b, c]| {
                    let s = |u: Vec2, v: Vec2| (v - u).perp_dot(p - u);
                    let (d1, d2, d3) = (s(*a, *b), s(*b, *c), s(*c, *a));
                    (d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0) || (d1 <= 0.0 && d2 <= 0.0 && d3 <= 0.0)
                })
            })
        };
        let at = VERGE + SLOPE;
        let (mut walked, mut off) = (0, 0);
        for road in terrain.roads.iter().filter(|r| !r.bridge) {
            for (i, pair) in road.points.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let length = a.distance(b);
                let way = (b - a) / length.max(1e-6);
                let mut t = 0.5;
                while t < length {
                    let half = road.width_at(road.along[i] + t) / 2.0;
                    let half = if road.kind == crate::terrain::RoadKind::Water {
                        crate::terrain::water::reach(road.width)
                    } else {
                        half
                    };
                    for side in [way.perp(), -way.perp()] {
                        let edge = a + way * t + side * half;
                        let out = |d: f32| edge + side * d;
                        let ours = [0.5, at, 3.0, 5.0]
                            .into_iter()
                            .all(|d| (terrain.road_edge(out(d), 6.0).0 - d).abs() < 0.05);
                        // (Not within a cell of where the field ends along the road.)
                        let field = [3.0, 5.0].into_iter().all(|d| {
                            [-2.0, 0.0, 2.0].into_iter().all(|w| {
                                let q = out(d) + way * w;
                                CROPS
                                    .iter()
                                    .any(|c| c.class == terrain.land_class(q.x, q.y))
                            })
                        });
                        let within = [0.0, 6.0].into_iter().all(|d| {
                            let q = out(d);
                            q.cmpgt(lo + 2.0).all() && q.cmplt(hi - 2.0).all()
                        });
                        if ours && field && within {
                            walked += 1;
                            if !inside(out(at + 0.3)) || inside(out(at - 0.3)) {
                                off += 1;
                                println!("off the verge at {}", out(at));
                            }
                        }
                    }
                    t += 1.0;
                }
            }
        }
        println!("{walked} m of road edge beside a field, {off} m off the verge");
        assert!(walked > 300, "{walked}");
        // (Gerach's richest block since the fields' classes come from the aerial photo:
        // one metre off, where a field's corner meets the road.)
        assert!(off <= 1, "{off}");
    }

    /// Away from roads the edges run straight: between the bends (where a stretch turns
    /// from the one before by more than 2°) there are runs of several metres, and no
    /// point of a run is further off the line between its bends than the tolerance.
    #[test]
    fn edges_away_from_roads_run_straight() {
        let terrain = Terrain::baked();
        let block = richest_block(&terrain, 4);
        type Key = (i64, i64, i64);
        let key = |p: Vec2, h: f32| {
            (
                (p.x as f64 * 1000.0).round() as i64,
                (p.y as f64 * 1000.0).round() as i64,
                (h * 10.0) as i64,
            )
        };
        let mut links: Map<Key, Vec<Vec2>> = Map::new();
        for (a, b, h) in stretches(&block) {
            links.entry(key(a, h)).or_default().push(b);
            links.entry(key(b, h)).or_default().push(a);
        }
        let (mut length, mut bends) = (0.0, 0);
        for ((x, z, _), ends) in &links {
            let p = Vec2::new(*x as f32, *z as f32) / 1000.0;
            if terrain.road_edge(p, 6.0).0 < BRIDGE + 1.0 {
                continue;
            }
            length += ends.iter().map(|e| e.distance(p)).sum::<f32>() / 2.0;
            if let [a, b] = ends[..] {
                let turn = (p - a).normalize().angle_to((b - p).normalize()).abs();
                bends += usize::from(turn > 2f32.to_radians());
            }
        }
        let run = length / bends.max(1) as f32;
        println!("{length:.0} m of edge away from roads, {bends} bends, {run:.1} m apart");
        assert!(length > 200.0, "{length}");
        // (Gerach's richest block: 6.0 m before the fields took their classes from the
        // aerial photo; now another block, by the town at the map's south edge, its fields
        // cut round gardens: 4.1 m.)
        assert!(run > 4.0, "{run}");
    }

    /// An app building the tufts on `terrain` round `eye`, made by `builders` (a builder in
    /// place, told the map by the caller).
    fn tufting(terrain: Terrain, eye: Vec2, builders: Builders) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_resource::<TuftTiles>()
            .init_resource::<TuftRing>()
            .add_message::<crate::scenery::Reload>()
            .insert_resource(CropMaterialHandle(Handle::default()))
            .insert_resource(terrain)
            .insert_resource(builders)
            .add_systems(Update, stream_tufts);
        let at = Vec3::new(eye.x, 0.0, eye.y);
        app.world_mut()
            .spawn((Camera3d::default(), GlobalTransform::from_translation(at)));
        app.update();
        app
    }

    /// A builder in place on `terrain`, a map read whole.
    fn builder_on(terrain: &Terrain) -> Builders {
        let builders = Builders::in_place();
        builders.whole(terrain);
        builders
    }

    /// Runs the app until no tile is tried for a few frames and none is asked for.
    fn settle(app: &mut App) {
        let tried = |app: &App| {
            let tiles = app.world().resource::<TuftTiles>();
            (
                tiles.tiles.len() + tiles.waiting.len(),
                tiles.asked.is_empty(),
            )
        };
        let mut same = 0;
        while same < 5 {
            let before = tried(app);
            app.update();
            let now = tried(app);
            same = if now == before && now.1 { same + 1 } else { 0 };
        }
    }

    /// A mesh's attributes as bits (a crop's mesh has no indices: drawn as listed).
    fn mesh_bits(mesh: &Mesh) -> Vec<Vec<u32>> {
        let bits: Vec<Vec<u32>> = (mesh.attributes())
            .map(|(_, values)| {
                let floats: Vec<f32> = match values {
                    VertexAttributeValues::Float32x2(v) => v.as_flattened().to_vec(),
                    VertexAttributeValues::Float32x3(v) => v.as_flattened().to_vec(),
                    VertexAttributeValues::Float32x4(v) => v.as_flattened().to_vec(),
                    other => panic!("{other:?}"),
                };
                floats.into_iter().map(f32::to_bits).collect()
            })
            .collect();
        assert!(mesh.indices().is_none());
        bits
    }

    /// What `tiles_built` sees.
    type Built = (Map<(i32, i32), Option<Vec<Vec<u32>>>>, Vec<(i32, i32)>);

    /// The tiles built: each one's mesh as bits (none: no crop there), and the tiles
    /// waiting.
    fn tiles_built(app: &App) -> Built {
        let world = app.world();
        let meshes = world.resource::<Assets<Mesh>>();
        let tiles = world.resource::<TuftTiles>();
        let built = (tiles.tiles.iter())
            .map(|(tile, entity)| {
                let bits = entity.map(|entity| {
                    mesh_bits(meshes.get(&world.get::<Mesh3d>(entity).unwrap().0).unwrap())
                });
                ((tile.x, tile.y), bits)
            })
            .collect();
        let mut waiting: Vec<_> = tiles.waiting.iter().map(|t| (t.x, t.y)).collect();
        waiting.sort_unstable();
        (built, waiting)
    }

    /// The builder's tiles of tufts are those the main thread built (`tufts` on the map
    /// read whole, the outlines made afresh), to the bit; and a streamed map's groups
    /// coming and going in any order, the camera in the fields by a group's edge, build
    /// the tufts building them all at once with the groups here at the end does, to the
    /// bit, and wait for the same.
    #[test]
    fn tufts_follow_the_groups_as_built_all_at_once() {
        use crate::terrain::stream::change_groups;
        use crate::terrain::stream::tests::{comings_and_goings, gerach, group_files, streamed};
        let (whole, split) = gerach();
        // A tile of crops by a group's corner, the camera on it.
        let block = richest_block(whole, 1);
        let g = whole.group_of_chunk(block[0].0);
        let (lo, _) = whole.group_bounds(g);
        let eye = (0..)
            .map(|k| lo + Vec2::splat(4.0 + k as f32 * 8.0))
            .find(|p| crop_of(whole.land_class(p.x, p.y)).is_some())
            .unwrap();
        let pool = whole.groups_near(eye, 200.0);
        assert!(pool.len() >= 4, "{pool:?}");
        // Every tile in reach is tried: built or waiting.
        let mut all = tufting(whole.clone(), eye, builder_on(whole));
        settle(&mut all);
        let (built, waiting) = tiles_built(&all);
        let in_reach = built.len();
        assert!(waiting.is_empty());
        // Each as the main thread built it.
        let mut tufted = 0;
        for (&(x, y), bits) in &built {
            let mut mesh = CropMesh::default();
            let corner = tile_corner(whole, IVec2::new(x, y));
            tufts(whole, corner, &mut Outlines::default(), &mut mesh);
            let here = (!mesh.is_empty()).then(|| mesh_bits(&mesh.build()));
            assert!(&here == bits, "tile {x},{y} not the main thread's");
            tufted += usize::from(here.is_some());
        }
        println!("the whole map: {in_reach} tiles, {tufted} with tufts");
        assert!(tufted >= 4, "{tufted}");
        // The map's layer and groups, as the game tells the builder.
        let told = |files: &[&[u8]], evict: Vec<UVec2>, revision: u64| ToWorker::Groups {
            revision,
            files: files.iter().map(|f| f.to_vec()).collect(),
            evict,
        };
        for seed in 1..=4 {
            let (batches, here) = comings_and_goings(&pool, 6, seed);
            let builders = Builders::in_place();
            builders.tell(&ToWorker::Layer(split.layer.clone()));
            let terrain = Terrain::from_layer(&split.layer).unwrap();
            let mut app = tufting(terrain, eye, builders.clone());
            for (came, went) in &batches {
                change_groups(app.world_mut(), &group_files(came), went).unwrap();
                let revision = app.world().resource::<Terrain>().revision();
                builders.tell(&told(&group_files(came), went.clone(), revision));
                app.update();
                app.update();
            }
            settle(&mut app);
            let fresh_map = streamed(|g| here.contains(&g));
            let fresh_builders = Builders::in_place();
            fresh_builders.tell(&ToWorker::Layer(split.layer.clone()));
            let revision = fresh_map.revision();
            fresh_builders.tell(&told(&group_files(&here), Vec::new(), revision));
            let mut fresh = tufting(fresh_map, eye, fresh_builders);
            settle(&mut fresh);
            let (mine, theirs) = (tiles_built(&app), tiles_built(&fresh));
            let tufted = mine.0.values().flatten().count();
            println!(
                "seed {seed}: {} tiles, {tufted} with tufts, {} waiting",
                mine.0.len(),
                mine.1.len()
            );
            assert!(mine == theirs, "seed {seed}: not those built at once");
            assert_eq!(
                mine.0.len() + mine.1.len(),
                in_reach,
                "seed {seed}: not all tried"
            );
            // Those built are the whole map's.
            for (tile, bits) in &mine.0 {
                assert!(
                    bits == &built[tile],
                    "seed {seed}: tile {tile:?} not the whole map's"
                );
            }
            let count = app.world_mut().query::<&Mesh3d>().iter(app.world()).count();
            assert_eq!(count, tufted, "seed {seed}: meshes left behind");
        }
    }

    /// The ring follows the camera's speed: whole when slow, none at speed (and every tile
    /// gone, none asked for), whole again once slow.
    #[test]
    fn the_tufts_ring_is_empty_at_speed() {
        let mut ring = TuftRing::default();
        let dt = 1.0 / 60.0;
        let mut at = Vec2::ZERO;
        let mut drive = |ring: &mut TuftRing, speed: f32, seconds: f32| {
            for _ in 0..(seconds / dt) as usize {
                at.x += speed * dt;
                ring.follow(at, dt);
            }
        };
        drive(&mut ring, TUFT_SPEEDS.0 * 0.9, 5.0);
        assert_eq!(ring.reach(), TUFT_FADE.1);
        drive(&mut ring, TUFT_SPEEDS.1 * 1.1, 5.0);
        assert_eq!(ring.reach(), 0.0);
        let (fold, gone) = ring.fade();
        assert!(0.0 < fold && fold < gone && gone < 1.0, "{fold} {gone}");
        // A cut (a rescue, a far move) isn't speed.
        let mut still = TuftRing::default();
        still.follow(Vec2::ZERO, dt);
        still.follow(Vec2::splat(5000.0), dt);
        assert_eq!(still.speed, 0.0);
        // In the game: the camera driving through the fields at motorway speed.
        let whole = &crate::terrain::stream::tests::gerach().0;
        let block = richest_block(whole, 1);
        let (lo, hi) = whole.chunk_bounds(block[0].0);
        let eye = (lo + hi) / 2.0;
        let mut app = tufting(whole.clone(), eye, builder_on(whole));
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f32(dt),
        ))
        .add_systems(Update, follow_camera.before(stream_tufts));
        settle(&mut app);
        let tiles = |app: &App| app.world().resource::<TuftTiles>().tiles.len();
        assert!(tiles(&app) > 0);
        let speed = 120.0 / 3.6;
        for _ in 0..(3.0 / dt) as usize {
            let world = app.world_mut();
            let camera = world
                .query_filtered::<Entity, crate::mirrors::MainView>()
                .single(world)
                .unwrap();
            let mut at = world.get_mut::<GlobalTransform>(camera).unwrap();
            *at = GlobalTransform::from_translation(at.translation() + Vec3::X * speed * dt);
            app.update();
        }
        assert_eq!(app.world().resource::<TuftRing>().reach(), 0.0);
        let state = app.world().resource::<TuftTiles>();
        assert!(state.tiles.is_empty() && state.asked.is_empty());
        let count = app.world_mut().query::<&Mesh3d>().iter(app.world()).count();
        assert_eq!(count, 0);
        // Stopped: the ring comes back.
        for _ in 0..(3.0 / dt) as usize {
            app.update();
        }
        settle(&mut app);
        assert_eq!(app.world().resource::<TuftRing>().reach(), TUFT_FADE.1);
        assert!(tiles(&app) > 0);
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
        let mut parts = [0usize; 3];
        let mut with = 0;
        let mut coarsest = (0.0, Vec2::ZERO);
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
            // (Half crop: an edge across it.)
            let half = (hi - lo).element_product() / 2.0;
            if terrain.chunk_step(c) > 1 && (crop - half).abs() < (coarsest.0 - half).abs() {
                coarsest = (crop, (lo + hi) / 2.0);
            }
            let entry = by_step.entry(terrain.chunk_step(c)).or_default();
            entry.0 += crop;
            entry.1 += 1;
            let start = Instant::now();
            let mut mesh = CropMesh::default();
            canopy(&terrain, c, &mut mesh);
            slowest = slowest.max(start.elapsed().as_secs_f32() * 1000.0);
            if mesh.triangles() > most {
                parts = [Part::Top, Part::Edge, Part::Fringe].map(|p| mesh.count(p));
            }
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
             {slowest:.2} ms ({} m chunks); the most: {} top, {} edge, {} fringe",
            terrain.chunk_cells() as f32 * terrain.cell_size(),
            parts[0],
            parts[1],
            parts[2]
        );
        println!(
            "a coarse chunk half crop: around {:.0},{:.0} ({:.0} m²)",
            coarsest.1.x, coarsest.1.y, coarsest.0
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
        tufts(
            &terrain,
            lo + Vec2::splat(4.0 * TILE),
            &mut Outlines::default(),
            &mut tile,
        );
        println!(
            "a tile of tufts: {} triangles in {:.2} ms",
            tile.triangles(),
            start.elapsed().as_secs_f32() * 1000.0
        );
        // The soil under the crops: the richest chunks' ground, their outlines made anew
        // (the chunk's and its neighbours') and kept (as the scenery does).
        let ribbons = RoadRibbons::new(&terrain);
        let block = richest_block(&terrain, 3);
        let mut outlines = Outlines::default();
        for (c, _) in &block {
            soil(&terrain, *c, &mut outlines, &mut FlatMesh::default());
        }
        let (mut fresh, mut kept, mut added) = (0f32, 0f32, 0);
        for (c, _) in &block {
            let mut ground = FlatMesh::default();
            ribbons.ground_mesh(&terrain, *c, true, &mut ground);
            let before = ground.triangles();
            let start = Instant::now();
            soil(&terrain, *c, &mut Outlines::default(), &mut ground.clone());
            fresh = fresh.max(start.elapsed().as_secs_f32() * 1000.0);
            let start = Instant::now();
            soil(&terrain, *c, &mut outlines, &mut ground);
            kept = kept.max(start.elapsed().as_secs_f32() * 1000.0);
            added = added.max(ground.triangles() - before);
        }
        println!(
            "soil: slowest chunk {fresh:.2} ms with its outlines made, {kept:.2} ms with them \
             kept; at most {added} ground triangles more"
        );
    }

    /// Whether a ground colour is a crop field's own (`ground_color` of its class, flat).
    fn field_colour(color: [f32; 4]) -> bool {
        CROPS.iter().any(|crop| {
            let d = Vec4::from_array(color) - Vec4::from_array(ground_color(crop.class, 1.0, 0));
            d.x.abs() < 0.045 && (d.x - d.y).abs() < 1e-4 && (d.x - d.z).abs() < 1e-4
        })
    }

    /// Where crops are drawn, the ground follows their outline: every ground triangle is
    /// soil (a crop's `stem`) where it's inside a crop's foot (the canopy and the band under
    /// its slope) and not where it's outside, and no ground anywhere has a field's own
    /// colour (it's grass outside the crop). Without crops the fields keep their colours
    /// and there's no soil.
    #[test]
    fn the_ground_is_soil_under_the_crops_and_grass_round_them() {
        // (Untinted: a field's own colour is told by its class's colour.)
        let terrain = Terrain::baked().untinted();
        let ribbons = RoadRibbons::new(&terrain);
        let block = richest_block(&terrain, 3);
        let mut outlines = Outlines::default();
        let is_soil = |c: [f32; 4]| {
            CROPS
                .iter()
                .any(|crop| crop.stem.extend(1.0).to_array() == c)
        };
        let (mut soil_area, mut grass_area, mut wrong_area) = (0.0, 0.0, 0.0);
        let mut fields_without = 0;
        for (c, _) in &block {
            let mut plain = FlatMesh::default();
            ribbons.ground_mesh(&terrain, *c, false, &mut plain);
            fields_without += plain.colors.iter().filter(|&&c| field_colour(c)).count();
            assert!(!plain.colors.iter().any(|&c| is_soil(c)));
            let mut ground = FlatMesh::default();
            ribbons.ground_mesh(&terrain, *c, true, &mut ground);
            soil(&terrain, *c, &mut outlines, &mut ground);
            for &color in &ground.colors {
                assert!(!field_colour(color), "{color:?}");
            }
            // The feet round the chunk, to tell where each triangle is.
            let (lo, hi) = terrain.chunk_bounds(*c);
            let mut feet = Vec::new();
            for other in 0..terrain.chunk_count() {
                let (olo, ohi) = terrain.chunk_bounds(other);
                if olo.cmple(hi + 1.0).all()
                    && ohi.cmpge(lo - 1.0).all()
                    && let Some(o) = outlines.get(&terrain, other)
                {
                    feet.extend_from_slice(o.feet());
                }
            }
            for t in 0..ground.triangles() {
                let v = [0, 1, 2].map(|k| Vec3::from_array(ground.positions[3 * t + k]));
                let colors = [0, 1, 2].map(|k| ground.colors[3 * t + k]);
                let soiled = colors.map(is_soil);
                assert!(soiled.iter().all(|&s| s == soiled[0]), "{v:?}");
                let middle = (v[0] + v[1] + v[2]).xz() / 3.0;
                let inside = (0..CROPS.len()).any(|n| outlines.inside(&terrain, n, middle))
                    || feet.iter().any(|f| f.covers(middle));
                let area = (v[1] - v[0]).xz().perp_dot((v[2] - v[0]).xz()).abs() / 2.0;
                if inside != soiled[0] {
                    wrong_area += area;
                } else if inside {
                    soil_area += area;
                } else {
                    grass_area += area;
                }
            }
        }
        println!(
            "soil {soil_area:.0} m², the rest {grass_area:.0} m², on the wrong side \
             {wrong_area:.1} m²; {fields_without} field vertices without crops"
        );
        assert!(soil_area > 10_000.0);
        // (Each ground triangle is cut straight; the foot may bend a little inside it.)
        assert!(
            wrong_area < 0.002 * (soil_area + grass_area),
            "{wrong_area}"
        );
        assert!(fields_without > 1000);
    }
}
