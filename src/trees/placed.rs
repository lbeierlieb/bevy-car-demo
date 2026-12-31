//! The ready-made trees (`made`) placed by the GPU: a chunk's trees and hedges are some
//! words in one buffer (`Placed`, made with the chunk), and a few entities draw them, one
//! or more a level of detail (`Part`), each with a mesh of nothing but indices whose
//! vertices `shaders/placed_trees.wesl` looks up: the index says which face of which run,
//! the run which tree and which ready-made one. So there's nothing on the CPU per tree but
//! writing its words once, and all chunks share one material, so they batch.
//!
//! - The levels cross over by the tree's own distance to the eye (`fades`, in the shader),
//!   dithered, the one's pixels the other's gaps. An entity is drawn only while its chunk
//!   may have a tree at its level (an abrupt `VisibilityRange`).
//! - Shadows are cast by `Level::Caster` (on `scenery::SHADOW_LAYER`) within `CASTS` of the
//!   eye and by the far trees beyond; the near and middle ones, on `mirrors::MAIN_ONLY`,
//!   cast none. The mirrors see the far trees alone, near too (the shader tells a mirror by
//!   its lopsided projection).
//! - The wind is in the buffer's first words (`GUST`), written when it's told anew: the
//!   material is never written, so nothing is prepared again for it.
//! - The buffer's room is shared out (`Room`) as chunks land and given back as they go. It
//!   grows by doubling (bevy copies it over on the GPU). A chunk's words go straight into
//!   the GPU's buffer from the render world (`write`), never through the asset.
//! - Only where the GPU has storage buffers to spare (`drawable`): never WebGL 2.

use std::ops::Range;

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::{NoAutoAabb, RenderLayers, VisibilityRange};
use bevy::light::{NotShadowCaster, TransmittedShadowReceiver};
use bevy::mesh::{Indices, MeshTag, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::storage::{GpuShaderBuffer, ShaderBuffer};
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};
use bevy::shader::ShaderRef;

use super::made::{Level, Made, Shape, UNIT};
use super::{Tree, TreeSway};
use crate::fences::HedgePiece;
use crate::graphics::Trees;
use crate::maths;
use crate::terrain::hash;
use crate::wind::SwayUniforms;

/// How far off (m) the near trees go over into the next, and those into the far ones
/// (`Trees::Detailed` has no middle ones).
const fn fades(style: Trees) -> [f32; 4] {
    match style {
        Trees::Leafy => [66.0, 78.0, 205.0, 235.0],
        _ => [125.0, 145.0, 125.0, 145.0],
    }
}
/// Trees nearer than this cast by their stand-ins, those beyond by their far form (m): past
/// where any shadow is drawn (`graphics::cascades`), so the change never shows.
const CASTS: f32 = 140.0;
/// A tree may stand this far from its chunk's middle (m: half its diagonal, over its side,
/// up or down a slope).
const AROUND: f32 = 90.0;
/// The most faces one entity draws; a chunk with more has another.
const MOST_FACES: usize = 1 << 16;
/// The buffer's words to begin with, and what they're handed out in.
const WORDS: u32 = 1 << 19;
const GRAIN: u32 = 16;
/// How many of them the wind has at the start (`SwayUniforms`).
const GUST: u32 = 16;
/// The words of a tree, and of a part's head (`Placed::words`).
const TREE: usize = 8;
const HEAD: usize = 2;

/// Whether this GPU can draw them: storage buffers for the vertex shader beside bevy's
/// (some ten in all; WebGL 2 has none).
pub fn drawable(device: &RenderDevice) -> bool {
    device.limits().max_storage_buffers_per_shader_stage >= 14
}

/// One entity's share of a chunk's trees: where its words start in the chunk's, how many
/// faces it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub level: Level,
    pub start: u32,
    pub faces: u32,
}

/// A chunk's trees and hedges, for the GPU: its trees (`TREE` words each, places about the
/// chunk's middle), then for each part its head (how far back the trees start, how many
/// runs) and its runs (the ready-made faces' first `UNIT`, over the tree).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placed {
    pub words: Vec<u32>,
    pub parts: Vec<Part>,
    /// What holds them all, swaying too.
    pub lo: Vec3,
    pub hi: Vec3,
}

/// A tree to be placed, still in metres.
struct Standing {
    shape: Shape,
    variant: usize,
    at: Vec3,
    /// How it's turned; mirrored.
    turn: f32,
    flip: bool,
    height: f32,
    /// Its crown's radius along and across.
    radius: Vec2,
    /// How much the ground rises along it.
    slope: f32,
    colour: Vec3,
    lean: Vec2,
    sway: TreeSway,
}

impl Standing {
    fn tree(tree: &Tree, origin: Vec3) -> Self {
        let seed = tree.seed;
        let dice = |salt: u32| hash(seed ^ salt);
        let shape = Shape::of(tree.kind, seed);
        let height = tree.kind.top() * tree.size;
        // As wide as the survey has it, else as its kind grows, more or less.
        let own = tree.size * tree.wide * tree.kind.crown();
        let radius = if tree.surveyed {
            own
        } else {
            own * shape.wide() * (0.88 + 0.24 * dice(0x31f7))
        };
        let lean = match shape {
            Shape::Spruce | Shape::Column => 0.012,
            Shape::Alder | Shape::Willow => 0.08,
            _ => 0.05,
        };
        let way = Vec2::from_angle(dice(0x77c1) * std::f32::consts::TAU);
        // Lighter or darker, yellower or bluer.
        let (light, warm) = (0.84 + 0.32 * dice(0x1c3d), 2.0 * dice(0x6b21) - 1.0);
        let hue = Vec3::new(1.0 + 0.13 * warm, 1.0, 1.0 - 0.18 * warm);
        Self {
            shape,
            variant: pick(dice(0x2f0b), shape),
            at: tree.ground - origin,
            turn: tree.turn,
            flip: dice(0x5d17) < 0.5,
            height,
            radius: Vec2::splat(radius),
            slope: 0.0,
            colour: shape.colour() * light * hue,
            lean: way * lean * height * dice(0x40e9),
            sway: tree.sway(),
        }
    }

    fn hedge(piece: &HedgePiece, origin: Vec3) -> Self {
        let HedgePiece { a, b, .. } = *piece;
        let along = (b - a).xz();
        let seed = (a.x * 7.31 + a.z * 3.17).to_bits();
        let long = along.length().max(0.01);
        let shape = Shape::of_hedge(piece.height);
        let size = shape.piece();
        Self {
            shape,
            variant: pick(hash(seed ^ 0x2f0b), shape),
            at: (a + b) / 2.0 - origin,
            // (Its length runs along x, turned as `Vec3::X` is by the shader.)
            turn: maths::atan2(-along.y, along.x),
            flip: false,
            height: piece.height,
            radius: Vec2::new(long / 2.0, piece.thickness / 2.0 * size.x / size.z),
            slope: (b.y - a.y) / long,
            colour: shape.colour(),
            lean: Vec2::ZERO,
            sway: TreeSway::default(),
        }
    }

    fn words(&self) -> [u32; TREE] {
        let unorm16 = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u32;
        let unorm8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        // A place about the chunk's middle, to the centimetre and better.
        let snorm16 = |v: f32| ((v.clamp(-1.0, 1.0) * 32767.0).round() as i16 as u16) as u32;
        let turn = self.turn.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
        let c = self.colour;
        [
            self.at.x.to_bits(),
            self.at.y.to_bits(),
            self.at.z.to_bits(),
            unorm16(turn) | unorm16(self.sway.phase) << 16,
            // (Heights and widths to 64 m, a millimetre a step.)
            unorm16(self.height / 64.0) | unorm16(self.radius.x / 64.0) << 16,
            unorm16(self.radius.y / 64.0) | snorm16(self.slope / 4.0) << 16,
            unorm8(c.x)
                | unorm8(c.y) << 8
                | unorm8(c.z) << 16
                | (unorm8(self.sway.quick / 2.0) >> 1) << 24
                | u32::from(self.flip) << 31,
            // (Leans to 4 m, sways to 1 m.)
            (snorm16(self.lean.x / 4.0) >> 6)
                | (snorm16(self.lean.y / 4.0) >> 6) << 10
                | (unorm16(self.sway.reach) >> 4) << 20,
        ]
    }
}

/// A variant of `shape` by the dice's `roll` (0..1).
fn pick(roll: f32, shape: Shape) -> usize {
    ((roll * shape.variants() as f32) as usize).min(shape.variants() - 1)
}

impl Placed {
    /// A chunk's trees and hedges in `style`, about `origin`; none for today's trees or a
    /// chunk without any.
    pub fn new<T: Iterator<Item = Tree>, H: Iterator<Item = HedgePiece>>(
        style: Trees,
        trees: impl FnOnce() -> T,
        hedges: impl FnOnce() -> H,
        origin: Vec3,
    ) -> Option<Self> {
        let made = Made::of(style)?;
        let standing: Vec<Standing> = (trees().map(|t| Standing::tree(&t, origin)))
            .chain(hedges().map(|h| Standing::hedge(&h, origin)))
            .collect();
        if standing.is_empty() {
            return None;
        }
        let mut placed = Self {
            words: standing.iter().flat_map(Standing::words).collect(),
            parts: Vec::new(),
            lo: Vec3::MAX,
            hi: Vec3::MIN,
        };
        for s in &standing {
            // (Ready-made crowns reach some way past their radius: `the_levels_agree`.)
            let out = 1.5 * s.radius.max_element() + s.lean.length() + s.sway.reach + 0.5;
            placed.lo = placed.lo.min(s.at - Vec3::new(out, 1.5, out));
            placed.hi = (placed.hi).max(s.at + Vec3::new(out, 1.15 * s.height + 1.0, out));
        }
        for level in Level::ALL {
            let mut runs: Vec<u32> = Vec::new();
            for (k, s) in standing.iter().enumerate() {
                let own = made.runs(s.shape, s.variant, level);
                if (runs.len() + own.count as usize) * level.run() > MOST_FACES {
                    placed.part(level, std::mem::take(&mut runs));
                }
                let step = (level.run() / UNIT) as u32;
                runs.extend((0..own.count).map(|r| (own.first + r * step) << 16 | k as u32));
            }
            placed.part(level, runs);
        }
        Some(placed)
    }

    fn part(&mut self, level: Level, runs: Vec<u32>) {
        if runs.is_empty() {
            return;
        }
        let start = self.words.len() as u32;
        self.parts.push(Part {
            level,
            start,
            faces: (runs.len() * level.run()) as u32,
        });
        self.words.extend([start, runs.len() as u32]);
        self.words.extend(runs);
    }

    /// Whether every run is of a tree here (what was handed over may be damaged).
    pub fn sound(&self) -> bool {
        self.parts.iter().all(|part| {
            let start = part.start as usize;
            let head = self.words.get(start..start + HEAD);
            head.is_some_and(|head| {
                let runs = head[1] as usize;
                head[0] as usize == start && start + HEAD + runs <= self.words.len()
            })
        })
    }
}

/// The material of every chunk's placed trees (`shaders/placed_trees.wesl`).
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
#[bind_group_data(PlacedKey)]
pub struct PlacedMaterial {
    #[uniform(0)]
    look: PlacedLook,
    /// The ready-made trees (`Made::words`).
    #[storage(1, read_only, visibility(vertex))]
    made: Handle<ShaderBuffer>,
    /// The chunks' (`Placed::words`, each where its room is).
    #[storage(2, read_only, visibility(vertex))]
    placed: Handle<ShaderBuffer>,
    leafy: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct PlacedKey {
    leafy: bool,
}

impl From<&PlacedMaterial> for PlacedKey {
    fn from(material: &PlacedMaterial) -> Self {
        Self {
            leafy: material.leafy,
        }
    }
}

#[derive(ShaderType, Debug, Clone, Copy, Default, PartialEq)]
pub struct PlacedLook {
    /// `fades`.
    fades: Vec4,
    /// How many faces a run has at each level.
    runs: UVec4,
    /// `CASTS`.
    casts: Vec4,
}

impl Material for PlacedMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    /// Leaves' edges are smoothed by the multisampling (without it: cut at the middle).
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::AlphaToCoverage
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Nothing comes from the mesh but its indices, which reach past its vertices: their
        // buffer stays (bevy tells pipelines apart by it), with nothing to fetch.
        for buffer in &mut descriptor.vertex.buffers {
            buffer.attributes.clear();
        }
        // (A card is seen from both sides.)
        descriptor.primitive.cull_mode = None;
        if key.bind_group_data.leafy
            && let Some(fragment) = &mut descriptor.fragment
        {
            fragment
                .shader_defs
                .push("STANDARD_MATERIAL_DIFFUSE_TRANSMISSION".into());
        }
        Ok(())
    }
}

const SHADER: &str = "embedded://car_sim/shaders/placed_trees.wesl";

/// The room in the buffer, handed out in `GRAIN`s: the free stretches, in order.
#[derive(Debug, Default)]
struct Room {
    size: u32,
    free: Vec<Range<u32>>,
}

impl Room {
    fn take(&mut self, words: u32) -> Option<Range<u32>> {
        let words = words.next_multiple_of(GRAIN);
        let k = self.free.iter().position(|r| r.end - r.start >= words)?;
        let start = self.free[k].start;
        self.free[k].start += words;
        if self.free[k].is_empty() {
            self.free.remove(k);
        }
        Some(start..start + words)
    }

    fn give(&mut self, range: Range<u32>) {
        let k = self.free.partition_point(|r| r.start < range.start);
        self.free.insert(k, range);
        // Joined with the stretch after it and the one before.
        for k in [k, k.wrapping_sub(1)] {
            if let Some([a, b]) = self.free.get(k..k.saturating_add(2))
                && a.end == b.start
            {
                self.free[k].end = b.end;
                self.free.remove(k + 1);
            }
        }
    }

    fn grow(&mut self, size: u32) {
        let from = std::mem::replace(&mut self.size, size);
        self.give(from..size);
    }
}

/// What draws the placed trees in the style chosen (nothing with today's).
#[derive(Resource, Default)]
pub struct Placing {
    drawn: Option<Drawn>,
    /// The chunks' words on their way to the GPU (`extract` takes them).
    writes: Vec<(u32, Vec<u32>)>,
}

struct Drawn {
    style: Trees,
    /// The wind as the buffer has it.
    sway: Option<SwayUniforms>,
    material: Handle<PlacedMaterial>,
    buffer: Handle<ShaderBuffer>,
    room: Room,
    /// Each loaded chunk's share of the buffer.
    chunks: HashMap<usize, Range<u32>>,
    /// The meshes of nothing but indices, by how many faces they have.
    meshes: Vec<(usize, Handle<Mesh>)>,
}

/// The meshes' sizes (faces), each some 1.4 of the one before: an entity draws the smallest
/// that holds its faces, the rest of them of no size.
fn sizes() -> impl Iterator<Item = usize> {
    let halves = (7..16).flat_map(|k| [1usize << k, (1usize << k) * 181 / 128]);
    halves.chain([MOST_FACES])
}

/// A mesh of `faces` faces: only indices, numbering their corners.
fn indices(faces: usize) -> Mesh {
    let corners = (0..faces as u32).flat_map(|f| [0, 1, 2, 0, 2, 3].map(|c| 4 * f + c));
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    // (Bevy wants some; none is fetched: `PlacedMaterial::specialize`.)
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 4])
    .with_inserted_indices(Indices::U32(corners.collect()))
}

/// The assets placed trees need (none in the tests without a renderer).
#[derive(bevy::ecs::system::SystemParam)]
pub struct PlacedAssets<'w> {
    placing: Option<ResMut<'w, Placing>>,
    materials: Option<ResMut<'w, Assets<PlacedMaterial>>>,
    buffers: Option<ResMut<'w, Assets<ShaderBuffer>>>,
}

impl PlacedAssets<'_> {
    /// The buffers, for the foliage (`scenery::foliage`) in the same systems.
    pub fn buffers(&mut self) -> Option<&mut Assets<ShaderBuffer>> {
        self.buffers.as_deref_mut()
    }

    /// Every chunk gone: nothing kept of the style drawn (made again with the next chunk).
    pub fn clear(&mut self) {
        if let Some(placing) = &mut self.placing {
            **placing = Placing::default();
        }
    }

    /// Chunk `index` gone: its room given back.
    pub fn unload(&mut self, index: usize) {
        if let Some(placing) = &mut self.placing
            && let Some(drawn) = &mut placing.drawn
            && let Some(range) = drawn.chunks.remove(&index)
        {
            drawn.room.give(range);
        }
    }

    /// Spawns chunk `index`'s placed trees (built in `style`) at its middle `origin`.
    pub fn spawn(
        &mut self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        style: Trees,
        index: usize,
        placed: Placed,
        origin: Vec3,
    ) -> Vec<Entity> {
        let (Some(placing), Some(materials), Some(buffers)) =
            (&mut self.placing, &mut self.materials, &mut self.buffers)
        else {
            return Vec::new();
        };
        let Placing { drawn, writes } = &mut **placing;
        if drawn.as_ref().is_none_or(|d| d.style != style) {
            *drawn = Drawn::new(style, materials, buffers, meshes);
            writes.clear();
        }
        let Some(drawn) = drawn else {
            return Vec::new();
        };
        let words = placed.words.len() as u32;
        let range = loop {
            if let Some(range) = drawn.room.take(words) {
                break range;
            }
            let size = 2 * drawn.room.size;
            drawn.room.grow(size);
            if let Some(mut buffer) = buffers.get_mut(&drawn.buffer) {
                buffer.resize(4 * size as u64);
            }
        };
        let base = range.start;
        if let Some(old) = drawn.chunks.insert(index, range) {
            drawn.room.give(old);
        }
        let bounds = (
            Aabb::from_min_max(placed.lo, placed.hi),
            NoAutoAabb,
            Transform::from_translation(origin),
            // (Spawned after this frame's propagation.)
            GlobalTransform::from_translation(origin),
        );
        let fades = fades(style);
        let entities = placed.parts.iter().map(|part| {
            let mesh = (drawn.meshes.iter()).find(|(size, _)| *size >= part.faces as usize);
            let mesh = &mesh.expect("a part is never larger than the largest").1;
            let mut entity = commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(drawn.material.clone()),
                MeshTag::new((part.level as u32) << 29 | (base + part.start)),
                bounds.clone(),
            ));
            let within = |end: f32| VisibilityRange::abrupt(0.0, end + AROUND);
            let main = RenderLayers::layer(crate::mirrors::MAIN_ONLY);
            match part.level {
                Level::Near => entity.insert((within(fades[1]), main, NotShadowCaster)),
                Level::Middle => entity.insert((within(fades[3]), main, NotShadowCaster)),
                Level::Far => &mut entity,
                Level::Caster => entity.insert((
                    within(CASTS),
                    RenderLayers::layer(crate::scenery::SHADOW_LAYER),
                )),
            };
            if style == Trees::Leafy {
                entity.insert(TransmittedShadowReceiver);
            }
            #[cfg(feature = "shot")]
            entity.insert(crate::scenery::Layer::Trees);
            entity.id()
        });
        let entities = entities.collect();
        writes.push((base, placed.words));
        entities
    }
}

impl Drawn {
    fn new(
        style: Trees,
        materials: &mut Assets<PlacedMaterial>,
        buffers: &mut Assets<ShaderBuffer>,
        meshes: &mut Assets<Mesh>,
    ) -> Option<Self> {
        let _span = crate::profile_span!("ready-made trees: their buffers");
        let made = Made::of(style)?;
        let usage = RenderAssetUsages::RENDER_WORLD;
        let ready = buffers.add(ShaderBuffer::new(made.words.clone(), usage));
        let mut buffer = ShaderBuffer::with_size(4 * WORDS as u64, RenderAssetUsages::default());
        buffer.copy_on_resize = true;
        let buffer = buffers.add(buffer);
        let material = materials.add(PlacedMaterial {
            look: PlacedLook {
                fades: Vec4::from_array(fades(style)),
                runs: UVec4::from_array(Level::ALL.map(|l| l.run() as u32)),
                casts: Vec4::splat(CASTS),
            },
            made: ready,
            placed: buffer.clone(),
            leafy: style == Trees::Leafy,
        });
        let mut room = Room::default();
        room.grow(WORDS);
        room.take(GUST);
        Some(Self {
            style,
            sway: None,
            material,
            buffer,
            room,
            chunks: HashMap::default(),
            meshes: (sizes().map(|n| (n, meshes.add(indices(n))))).collect(),
        })
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Placing>();
    if cfg!(target_arch = "wasm32") {
        return;
    }
    // (As `embedded_asset!` would from a file in `src/`.)
    app.world_mut()
        .resource_mut::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
        .insert_asset(
            std::path::PathBuf::new(),
            std::path::Path::new("car_sim/shaders/placed_trees.wesl"),
            include_bytes!("../shaders/placed_trees.wesl").as_slice(),
        );
    app.add_plugins(MaterialPlugin::<PlacedMaterial>::default())
        .add_systems(PostUpdate, blow.after(crate::wind::tell));
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .init_resource::<Pending>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(Render, write.in_set(RenderSystems::PrepareResources));
    }
}

/// Tells the shader the wind when it's told anew (`wind::Told`).
fn blow(
    told: Res<crate::wind::Told>,
    graphics: Option<Res<crate::graphics::Graphics>>,
    mut placing: ResMut<Placing>,
) {
    let (Some(eased), Some(drawn)) = (told.0, &placing.drawn) else {
        return;
    };
    let sway = SwayUniforms::of(eased, graphics.is_none_or(|g| g.trees_sway));
    if drawn.sway == Some(sway) {
        return;
    }
    let words = [sway.wind, sway.reach, sway.gust].into_iter();
    let words = words.flat_map(|v| v.to_array()).map(f32::to_bits).collect();
    placing.writes.push((0, words));
    if let Some(drawn) = &mut placing.drawn {
        drawn.sway = Some(sway);
    }
}

/// The render world's: the words still to write, into which buffer.
#[derive(Resource, Default)]
struct Pending {
    buffer: AssetId<ShaderBuffer>,
    writes: Vec<(u32, Vec<u32>)>,
}

fn extract(mut main: ResMut<MainWorld>, mut pending: ResMut<Pending>) {
    let placing = main.resource::<Placing>();
    let buffer = (placing.drawn.as_ref()).map_or(AssetId::default(), |d| d.buffer.id());
    if buffer != pending.buffer {
        pending.buffer = buffer;
        pending.writes.clear();
    }
    if !placing.writes.is_empty() {
        let mut placing = main.resource_mut::<Placing>();
        pending.writes.append(&mut placing.writes);
    }
}

/// Writes the chunks' words where their room is, once the buffer is there (and as large).
fn write(
    mut pending: ResMut<Pending>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
) {
    if pending.writes.is_empty() {
        return;
    }
    let Some(buffer) = buffers.get(pending.buffer) else {
        return;
    };
    let size = buffer.buffer.size();
    pending.writes.retain(|(base, words)| {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let at = 4 * *base as u64;
        let fits = at + bytes.len() as u64 <= size;
        if fits {
            queue.write_buffer(&buffer.buffer, at, &bytes);
        }
        !fits
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fences::Fences;
    use crate::terrain::Terrain;
    use crate::trees::Forest;

    /// A chunk's words hold each of its trees once a level, where it stands and as tall as
    /// today's; its parts are no larger than the largest mesh; damaged ones are found out.
    #[test]
    fn a_chunks_words_hold_its_trees() {
        let terrain = Terrain::baked();
        let forest = Forest::new(&terrain);
        let fences = Fences::new(&terrain);
        let (mut chunks, mut trees, mut hedges, mut words, mut most) = (0, 0, 0, 0, 0);
        for index in (0..terrain.chunk_count()).step_by(7) {
            let (lo, hi) = terrain.chunk_bounds(index);
            let origin = ((lo + hi) / 2.0).extend(100.0).xzy();
            for style in [Trees::Detailed, Trees::Leafy] {
                let all: Vec<Tree> = forest.trees(&terrain, index).collect();
                let pieces = fences.hedges(&terrain, index).count();
                let placed = Placed::new(
                    style,
                    || forest.trees(&terrain, index),
                    || fences.hedges(&terrain, index),
                    origin,
                );
                let Some(placed) = placed else {
                    assert_eq!((all.len(), pieces), (0, 0));
                    continue;
                };
                assert!(placed.sound());
                chunks += 1;
                trees += all.len();
                hedges += pieces;
                words += placed.words.len();
                for (k, tree) in all.iter().enumerate() {
                    let w = &placed.words[TREE * k..][..TREE];
                    let at = Vec3::from_array([w[0], w[1], w[2]].map(f32::from_bits));
                    assert!((at + origin).distance(tree.ground) < 2e-3);
                    let height = (w[4] & 0xffff) as f32 / 65535.0 * 64.0;
                    let own = tree.kind.top() * tree.size;
                    assert!((height - own).abs() < 2e-3, "{height} {own}");
                    assert!(at.cmpge(placed.lo).all() && at.cmple(placed.hi).all());
                    assert!((at.y + height) < placed.hi.y);
                }
                let made = Made::of(style).unwrap();
                for level in Level::ALL {
                    // Every run of every tree, in the trees' order.
                    let parts = placed.parts.iter().filter(|p| p.level == level);
                    let runs: Vec<u32> = parts
                        .flat_map(|p| {
                            most = most.max(p.faces as usize);
                            let start = p.start as usize + HEAD;
                            placed.words[start..][..p.faces as usize / level.run()].to_vec()
                        })
                        .collect();
                    let mut counts = vec![0; all.len() + pieces];
                    for run in &runs {
                        counts[(run & 0xffff) as usize] += 1;
                    }
                    for (tree, count) in all.iter().zip(&counts) {
                        let s = Standing::tree(tree, origin);
                        assert_eq!(*count, made.runs(s.shape, s.variant, level).count);
                    }
                }
                let mut damaged = placed.clone();
                damaged.words.pop();
                assert!(!damaged.sound());
            }
        }
        println!(
            "{chunks} chunks: {trees} trees, {hedges} hedges' pieces, {:.1} KB a chunk, the \
             largest part {most} faces",
            words as f32 * 4.0 / 1024.0 / chunks as f32
        );
        assert!(trees > 500 && hedges > 100 && most <= MOST_FACES);
        assert!(sizes().is_sorted() && sizes().last() == Some(MOST_FACES));
    }

    /// The numbers the shader shares with the code are the code's.
    #[test]
    fn the_shader_reads_what_is_written() {
        let shader = include_str!("../shaders/placed_trees.wesl");
        use crate::trees::made;
        for (name, value) in [
            ("NEAR", Level::Near as u32),
            ("MIDDLE", Level::Middle as u32),
            ("CASTER", Level::Caster as u32),
            ("BIRCH", made::BIRCH),
            ("DABS", made::DABS),
            ("LEAVES", made::LEAVES),
            ("NEEDLES", made::NEEDLES),
            ("TIP", made::TIP),
            ("TUFT", made::TUFT),
            ("TREE", TREE as u32),
            ("HEAD", HEAD as u32),
            ("UNIT", UNIT as u32),
        ] {
            let line = format!("const {name}: u32 = {value}u;");
            assert!(shader.contains(&line), "{line}");
        }
    }

    /// Chunks spawned and unloaded give their room back; another style, or all built
    /// again, leaves neither buffers nor meshes nor materials of the one before.
    #[test]
    fn a_change_leaves_nothing_behind() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<PlacedMaterial>()
            .init_asset::<ShaderBuffer>()
            .init_resource::<Placing>();
        let words = |style: Trees, n: usize| {
            let piece = |i: usize| HedgePiece {
                a: Vec3::X * i as f32,
                b: Vec3::X * (i as f32 + 1.0),
                height: 1.5,
                thickness: 0.8,
            };
            let hedges = move || (0..n).map(piece);
            Placed::new(style, std::iter::empty::<Tree>, hedges, Vec3::ZERO).unwrap()
        };
        let spawn = |app: &mut App, style: Trees, chunks: usize| {
            for index in 0..chunks {
                let placed = words(style, 900);
                let parts = placed.parts.len();
                let entities = app
                    .world_mut()
                    .run_system_once(
                        move |mut commands: Commands,
                              mut meshes: ResMut<Assets<Mesh>>,
                              mut assets: PlacedAssets| {
                            let placed = placed.clone();
                            assets.spawn(
                                &mut commands,
                                &mut meshes,
                                style,
                                index,
                                placed,
                                Vec3::ZERO,
                            )
                        },
                    )
                    .unwrap();
                assert_eq!(entities.len(), parts);
            }
            app.update();
            let world = app.world();
            let drawn = world.resource::<Placing>().drawn.as_ref().unwrap();
            assert_eq!((drawn.style, drawn.chunks.len()), (style, chunks));
            let buffer = world.resource::<Assets<ShaderBuffer>>().get(&drawn.buffer);
            assert_eq!(buffer.unwrap().buffer_size(), 4 * drawn.room.size as u64);
            assert!(chunks < 50 || drawn.room.size > WORDS, "it never grew");
        };
        let assets = |app: &App| {
            let world = app.world();
            [
                world.resource::<Assets<Mesh>>().len(),
                world.resource::<Assets<ShaderBuffer>>().len(),
                world.resource::<Assets<PlacedMaterial>>().len(),
            ]
        };
        spawn(&mut app, Trees::Leafy, 60);
        let before = assets(&app);
        assert_eq!(before, [sizes().count(), 2, 1]);
        // Loaded again and all unloaded: the room is whole again but for the wind's.
        spawn(&mut app, Trees::Leafy, 60);
        let unload = |mut assets: PlacedAssets| (0..70).for_each(|i| assets.unload(i));
        app.world_mut().run_system_once(unload).unwrap();
        let placing = app.world().resource::<Placing>();
        let room = &placing.drawn.as_ref().unwrap().room;
        assert_eq!(room.free, vec![GUST..room.size]);
        // The entities gone (as `Scenery::clear` has them) and all the rest with them.
        let clear = |mut commands: Commands, all: Query<Entity, With<MeshTag>>| {
            all.iter().for_each(|e| commands.entity(e).despawn());
        };
        app.world_mut().run_system_once(clear).unwrap();
        spawn(&mut app, Trees::Detailed, 3);
        app.update();
        assert_eq!(assets(&app), before);
        app.world_mut().run_system_once(clear).unwrap();
        let clear = |mut assets: PlacedAssets| assets.clear();
        app.world_mut().run_system_once(clear).unwrap();
        app.update();
        app.update();
        assert_eq!(assets(&app), [0; 3]);
        assert!(app.world().resource::<Placing>().writes.is_empty());
    }

    /// What a chunk's trees cost to build (all of its part of the build, as `scenery` does
    /// it) and how much is uploaded, in the woods and over the whole map: today's mesh and
    /// the ready-made ones' words. `cargo test --profile release-dev tree_build_costs --
    /// --ignored --nocapture`.
    #[test]
    #[ignore]
    fn tree_build_costs() {
        let terrain = Terrain::baked();
        let forest = Forest::new(&terrain);
        let fences = Fences::new(&terrain);
        for style in [Trees::Detailed, Trees::Leafy] {
            Made::of(style);
        }
        let mut counts: Vec<(usize, usize)> = (0..terrain.chunk_count())
            .map(|i| (forest.trees(&terrain, i).count(), i))
            .filter(|c| c.0 > 0)
            .collect();
        counts.sort_unstable();
        counts.reverse();
        let all = counts.iter().step_by(7).copied().collect();
        for (name, chunks) in [
            ("the 40 fullest", counts[..40].to_vec()),
            ("every 7th", all),
        ] {
            for style in Trees::ALL {
                let (mut total, mut longest, mut bytes) = (0.0, 0.0f32, 0);
                let mut faces = [0; 4];
                for &(_, index) in &chunks {
                    let start = std::time::Instant::now();
                    let size = if style == Trees::Simple {
                        let mut mesh = crate::trees::TreeMesh::default();
                        forest.mesh(&terrain, index, &mut mesh);
                        let mut mesh = mesh.build();
                        crate::scenery::pack(&mut mesh);
                        mesh.get_vertex_buffer_size()
                    } else {
                        let placed = Placed::new(
                            style,
                            || forest.trees(&terrain, index),
                            || fences.hedges(&terrain, index),
                            Vec3::ZERO,
                        );
                        let placed = placed.unwrap();
                        for part in &placed.parts {
                            faces[part.level as usize] += part.faces as usize;
                        }
                        4 * placed.words.len()
                    };
                    let took = start.elapsed().as_secs_f32() * 1000.0;
                    total += took;
                    longest = longest.max(took);
                    bytes += size;
                }
                let n = chunks.len();
                println!(
                    "{name}, {style:?}: {} trees a chunk, {:.2} ms, longest {longest:.2} ms, \
                     {:.1} KB, faces by level {:?}",
                    chunks.iter().map(|c| c.0).sum::<usize>() / n,
                    total / n as f32,
                    bytes as f32 / 1024.0 / n as f32,
                    faces.map(|f| f / n)
                );
            }
        }
    }

    /// The room is handed out without overlaps, given back joined up, and grows.
    #[test]
    fn the_room_is_shared_out() {
        let mut room = Room::default();
        assert_eq!(room.take(1), None);
        room.grow(1600);
        let mut taken: Vec<Range<u32>> = Vec::new();
        for i in 0..200u32 {
            if i % 3 == 2 && !taken.is_empty() {
                let k = (i as usize * 7) % taken.len();
                room.give(taken.swap_remove(k));
            }
            let words = 1 + (i * 37) % 150;
            let range = room.take(words).unwrap_or_else(|| {
                room.grow(2 * room.size);
                room.take(words).unwrap()
            });
            assert!(range.end - range.start >= words && range.end <= room.size);
            for other in &taken {
                assert!(range.end <= other.start || other.end <= range.start);
            }
            taken.push(range);
        }
        for range in taken {
            room.give(range);
        }
        assert_eq!(room.free, vec![0..room.size]);
    }
}
