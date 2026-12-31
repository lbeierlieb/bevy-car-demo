//! Low plants on the ground round the eye (the graphics setting "Foliage"): grass, flowers,
//! weeds, a wood's ferns and brush, reeds, all placed by `shaders/foliage.wesl`. One entity
//! with one mesh of nothing but indices, the same number of leaves always and everywhere; the
//! shader says where each is, by the eye's place, and folds away what doesn't grow.
//!
//! - What grows where is told by each chunk's points (`Terrain::growth`, made with the chunk by
//!   the builder), written once into one buffer (`words`) as the chunk is spawned: `Drawn` has a
//!   block for every chunk that can be loaded (`blocks`), and a table by the chunk's place on
//!   the map says which block is whose.
//! - A frame costs the same whatever grows: our car's place written into the buffer
//!   (`CAR`, so nothing grows through its floor), one draw. The wind goes in when it's told
//!   (`WIND`), as the trees'; the material is written only when the wet look is told anew.
//! - Only the main view has it (`mirrors::MAIN_ONLY`): no prepass, no shadows cast.
//! - Only where the GPU has storage buffers (`trees::placed::drawable`): never WebGL 2.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::{NoAutoAabb, NoFrustumCulling, RenderLayers};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::render::renderer::RenderQueue;
use bevy::render::storage::{GpuShaderBuffer, ShaderBuffer};
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};
use bevy::shader::ShaderRef;
use bevy::transform::TransformSystems;

use crate::car::Car;
use crate::graphics::ViewDistance;
use crate::terrain::{Terrain, growth};
use crate::weather::wet;
use crate::wind::SwayUniforms;

/// A square of tufts round the eye: how many along a side, how far apart (m), how far they
/// reach (m; they shrink away before it), how many leaves each has.
struct Level {
    side: u32,
    apart: f32,
    reach: f32,
    leaves: u32,
}

/// Dense and small near the eye, fewer and larger ones farther out, each level over the ones
/// beyond it.
const LEVELS: [Level; 3] = [
    Level {
        side: 90,
        apart: 0.3,
        reach: 13.0,
        leaves: 8,
    },
    Level {
        side: 128,
        apart: 0.48,
        reach: 30.0,
        leaves: 7,
    },
    Level {
        side: 128,
        apart: 1.0,
        reach: 62.0,
        leaves: 6,
    },
];

// Each level's square covers its reach wherever in its cell the eye is.
const _: () = {
    let mut k = 0;
    while k < LEVELS.len() {
        let l = &LEVELS[k];
        assert!((l.side / 2 - 1) as f32 * l.apart >= l.reach);
        k += 1;
    }
};

/// A leaf's corners, and the triangles between them (two at the foot, two halfway, the tip).
const LEAF: u32 = 5;
const TRIANGLES: [u32; 9] = [0, 1, 2, 2, 1, 3, 2, 3, 4];

/// Where the buffer has the wind (`SwayUniforms`), our car (`car_words`) and the table of the
/// chunks' blocks.
const WIND: u32 = 0;
const CAR: u32 = 16;
const TABLE: u32 = 32;

/// How many leaves there are.
fn leaves() -> u32 {
    LEVELS.iter().map(|l| l.side * l.side * l.leaves).sum()
}

/// A mesh of nothing but indices, numbering the leaves' corners.
fn indices() -> Mesh {
    let corners = (0..leaves()).flat_map(|leaf| TRIANGLES.map(|c| LEAF * leaf + c));
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    // (Bevy wants some; none is fetched: `FoliageMaterial::specialize`.)
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 4])
    .with_inserted_indices(Indices::U32(corners.collect()))
}

const SHADER: &str = "embedded://car_sim/shaders/foliage.wesl";

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct FoliageMaterial {
    #[uniform(0)]
    look: FoliageLook,
    #[storage(1, read_only, visibility(vertex))]
    words: Handle<ShaderBuffer>,
}

/// As `shaders/foliage.wesl`'s `Look`.
#[derive(ShaderType, Debug, Clone, Copy, Default, PartialEq)]
struct FoliageLook {
    grid: Vec4,
    more: UVec4,
    wet: Vec4,
    sky: Vec4,
}

impl FoliageLook {
    fn of(terrain: &Terrain, detail: bool, surface: wet::Surface) -> Self {
        let (lo, hi) = terrain.chunk_bounds(0);
        let side = terrain.growth_side();
        let across = terrain.chunks_x();
        Self {
            grid: Vec4::new(lo.x, lo.y, hi.x - lo.x, (side - 1) as f32 / (hi.x - lo.x)),
            more: UVec4::new(
                across as u32,
                (terrain.chunk_count() / across.max(1)) as u32,
                side as u32,
                detail.into(),
            ),
            wet: surface.wet,
            sky: surface.sky,
        }
    }
}

impl Material for FoliageMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    /// (With motion blur the main view has a prepass: what's behind the plants is blurred as
    /// they are.)
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Nothing comes from the mesh but its indices, as `trees::placed`.
        for buffer in &mut descriptor.vertex.buffers {
            buffer.attributes.clear();
        }
        // (A leaf is seen from both sides.)
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// What draws the plants (nothing while the setting is off).
#[derive(Resource, Default)]
pub struct Foliage {
    drawn: Option<Drawn>,
    /// Words on their way to the GPU, and where they go (`extract` takes them).
    writes: Vec<(u32, Vec<u32>)>,
    car: [u32; 16],
}

struct Drawn {
    entity: Entity,
    material: Handle<FoliageMaterial>,
    buffer: Handle<ShaderBuffer>,
    /// The map's (`FoliageLook::grid`, `more`).
    look: FoliageLook,
    /// Where the blocks start and how many words each has; those free.
    first: u32,
    block: u32,
    free: Vec<u32>,
    /// Each loaded chunk's block.
    chunks: HashMap<usize, u32>,
    sway: Option<SwayUniforms>,
}

/// How many chunks of a side of `side` m may be loaded at once: those whose middle is within
/// the farthest a chunk is kept.
fn blocks(side: f32) -> u32 {
    let kept = ViewDistance::Far.reach().1 / side + std::f32::consts::FRAC_1_SQRT_2;
    (std::f32::consts::PI * kept * kept).ceil() as u32
}

/// The assets the plants need (none in the tests without a renderer), but for the buffers,
/// which `PlacedAssets` has.
#[derive(bevy::ecs::system::SystemParam)]
pub struct FoliageAssets<'w> {
    foliage: Option<ResMut<'w, Foliage>>,
    materials: Option<ResMut<'w, Assets<FoliageMaterial>>>,
    wet: Option<Res<'w, wet::Told>>,
}

impl FoliageAssets<'_> {
    /// Every chunk gone: nothing kept (made again with the next chunk).
    pub fn clear(&mut self, commands: &mut Commands) {
        if let Some(foliage) = &mut self.foliage {
            if let Some(drawn) = foliage.drawn.take() {
                commands.entity(drawn.entity).try_despawn();
            }
            foliage.writes = Vec::new();
        }
    }

    /// Chunk `index` gone: its block given back.
    pub fn unload(&mut self, index: usize) {
        if let Some(foliage) = &mut self.foliage
            && let Some(drawn) = &mut foliage.drawn
            && let Some(block) = drawn.chunks.remove(&index)
        {
            drawn.free.push(block);
            foliage.writes.push((TABLE + index as u32, vec![0]));
        }
    }

    /// Chunk `index` of `terrain` is here with its `points` (`Terrain::growth`); `detail`:
    /// whether the ground is drawn in detail.
    pub fn plant(
        &mut self,
        commands: &mut Commands,
        (meshes, buffers): (&mut Assets<Mesh>, Option<&mut Assets<ShaderBuffer>>),
        terrain: &Terrain,
        detail: bool,
        index: usize,
        points: Vec<u32>,
    ) {
        let (Some(foliage), Some(materials), Some(buffers)) =
            (&mut self.foliage, &mut self.materials, buffers)
        else {
            return;
        };
        let surface = self.wet.as_ref().map_or_else(default, |told| told.surface);
        let Foliage { drawn, writes, .. } = &mut **foliage;
        let look = FoliageLook::of(terrain, detail, surface);
        // (Another map without all chunks cleared before: anew.)
        if let Some(old) = drawn.take_if(|d| (d.look.grid, d.look.more) != (look.grid, look.more)) {
            commands.entity(old.entity).try_despawn();
            writes.clear();
        }
        let drawn = drawn
            .get_or_insert_with(|| Drawn::new(commands, meshes, materials, buffers, look, terrain));
        if points.len() != drawn.block as usize {
            return;
        }
        let block = match drawn.chunks.get(&index) {
            Some(&block) => block,
            // (There's one for every chunk that may be loaded: `blocks`.)
            None => match drawn.free.pop() {
                Some(block) => block,
                None => return,
            },
        };
        drawn.chunks.insert(index, block);
        let start = drawn.first + block * drawn.block;
        writes.push((start, points));
        writes.push((TABLE + index as u32, vec![start]));
    }
}

impl Drawn {
    fn new(
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<FoliageMaterial>,
        buffers: &mut Assets<ShaderBuffer>,
        look: FoliageLook,
        terrain: &Terrain,
    ) -> Self {
        let _span = crate::profile_span!("foliage: its buffer and mesh");
        let first = TABLE + terrain.chunk_count() as u32;
        let block = (growth::HEAD + terrain.growth_side().pow(2)) as u32;
        let count = blocks(look.grid.z);
        let size = 4 * u64::from(first + count * block);
        let buffer = buffers.add(ShaderBuffer::with_size(
            size as _,
            RenderAssetUsages::RENDER_WORLD,
        ));
        let material = materials.add(FoliageMaterial {
            look,
            words: buffer.clone(),
        });
        let entity = commands.spawn((
            Mesh3d(meshes.add(indices())),
            MeshMaterial3d(material.clone()),
            Transform::IDENTITY,
            GlobalTransform::IDENTITY,
            NoAutoAabb,
            NoFrustumCulling,
            NotShadowCaster,
            RenderLayers::layer(crate::mirrors::MAIN_ONLY),
        ));
        Self {
            entity: entity.id(),
            material,
            buffer,
            look,
            first,
            block,
            free: (0..count).rev().collect(),
            chunks: HashMap::default(),
            sway: None,
        }
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Foliage>();
    if cfg!(target_arch = "wasm32") {
        return;
    }
    // (As `embedded_asset!` would from a file in `src/`.)
    app.world_mut()
        .resource_mut::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
        .insert_asset(
            std::path::PathBuf::new(),
            std::path::Path::new("car_sim/shaders/foliage.wesl"),
            include_bytes!("../shaders/foliage.wesl").as_slice(),
        );
    app.add_plugins(MaterialPlugin::<FoliageMaterial>::default())
        .add_systems(
            PostUpdate,
            (blow.after(crate::wind::tell), wetten, keep_off_our_car)
                .after(TransformSystems::Propagate)
                .run_if(|foliage: Res<Foliage>| foliage.drawn.is_some()),
        );
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .init_resource::<Pending>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(Render, write.in_set(RenderSystems::PrepareResources));
    }
}

/// Tells the shader the wind when it's told anew (`wind::Told`; still with the trees).
fn blow(
    told: Res<crate::wind::Told>,
    graphics: Option<Res<crate::graphics::Graphics>>,
    mut foliage: ResMut<Foliage>,
) {
    let Foliage { drawn, writes, .. } = &mut *foliage;
    let (Some(eased), Some(drawn)) = (told.0, drawn) else {
        return;
    };
    let sway = SwayUniforms::of(eased, graphics.is_none_or(|g| g.trees_sway));
    if drawn.sway == Some(sway) {
        return;
    }
    let words = [sway.wind, sway.reach, sway.gust].into_iter();
    let words = words.flat_map(|v| v.to_array()).map(f32::to_bits).collect();
    writes.push((WIND, words));
    drawn.sway = Some(sway);
}

/// Tells the material the wet look when it's told anew.
fn wetten(
    told: Option<Res<wet::Told>>,
    foliage: Res<Foliage>,
    mut materials: ResMut<Assets<FoliageMaterial>>,
) {
    if let Some(told) = told.filter(|told| told.is_changed())
        && let Some(drawn) = &foliage.drawn
        && let Some(mut material) = materials.get_mut(&drawn.material)
    {
        (material.look.wet, material.look.sky) = (told.surface.wet, told.surface.sky);
    }
}

/// Where our car is, for the shader to keep the plants under its floor.
fn keep_off_our_car(mut foliage: ResMut<Foliage>, cars: Query<(&Car, &GlobalTransform)>) {
    foliage.car = car_words(cars.single().ok().map(|(car, at)| (&car.setup.hull, at)));
}

/// The way from the world into the box round the car (its rows), half its size, and whether
/// there's one.
fn car_words(car: Option<(&crate::physics::collision::Obb, &GlobalTransform)>) -> [u32; 16] {
    let Some((hull, at)) = car else {
        return [0; 16];
    };
    let into = (at.to_matrix() * Mat4::from_translation(hull.center)).inverse();
    let rows = [into.row(0), into.row(1), into.row(2), hull.half.extend(1.0)];
    let mut words = [0; 16];
    for (word, v) in words.iter_mut().zip(rows.iter().flat_map(|r| r.to_array())) {
        *word = v.to_bits();
    }
    words
}

/// The render world's: what's still to write, into which buffer.
#[derive(Resource, Default)]
struct Pending {
    buffer: Option<AssetId<ShaderBuffer>>,
    writes: Vec<(u32, Vec<u32>)>,
    car: [u32; 16],
}

fn extract(mut main: ResMut<MainWorld>, mut pending: ResMut<Pending>) {
    let foliage = main.resource::<Foliage>();
    let buffer = foliage.drawn.as_ref().map(|d| d.buffer.id());
    if buffer != pending.buffer {
        pending.buffer = buffer;
        pending.writes = Vec::new();
    }
    if buffer.is_none() {
        return;
    }
    pending.car = foliage.car;
    if !foliage.writes.is_empty() {
        let mut foliage = main.resource_mut::<Foliage>();
        pending.writes.append(&mut foliage.writes);
    }
}

/// Writes the words where they go, once the buffer is there, and our car's.
fn write(
    mut pending: ResMut<Pending>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
) {
    let Some(buffer) = pending.buffer.and_then(|id| buffers.get(id)) else {
        return;
    };
    for (at, words) in pending.writes.drain(..) {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        queue.write_buffer(&buffer.buffer, 4 * u64::from(at), &bytes);
    }
    let mut car = [0; 64];
    for (bytes, word) in car.as_chunks_mut::<4>().0.iter_mut().zip(&pending.car) {
        *bytes = word.to_le_bytes();
    }
    queue.write_buffer(&buffer.buffer, 4 * u64::from(CAR), &car);
}

#[cfg(test)]
mod tests {
    use super::super::{Options, Parts, build_chunk};
    use super::*;
    use crate::graphics::Trees;
    use crate::physics::surface::Surface;
    use crate::terrain::DriveKind;
    use crate::terrain::format::class;

    const OPTIONS: Options = Options {
        detailed: false,
        crops: true,
        trees: Trees::Simple,
        ground: true,
        foliage: true,
    };

    /// All over Gerach, wherever a plant may stand (`growth::at`, the shader's rule) the ground
    /// is land things grow on: no road, track, path, sidewalk, railway or drive, no yard's
    /// paving, no stubble or ploughed field, no house, no water but the shallows; and it stands
    /// on the ground as the wheels find it. Most of what's wild does grow.
    #[test]
    fn plants_stand_only_where_things_grow() {
        let terrain = Terrain::baked();
        let parts = Parts::new(&terrain);
        let side = terrain.growth_side();
        let per = (side - 1) as f32 / terrain.chunk_side();
        let (mut stood, mut off, mut most, mut wild, mut wild_bare) = (0, 0, 0.0f32, 0, 0);
        let (mut among, mut wet) = (0, 0);
        let mut kinds = [0; 16];
        for index in (0..terrain.chunk_count()).step_by(23) {
            if !terrain.has_chunk(index) {
                continue;
            }
            let built = build_chunk(&parts, index, OPTIONS, Default::default());
            let (lo, hi) = terrain.chunk_bounds(index);
            let houses: Vec<Vec<Vec2>> = (parts.buildings.near(&terrain, index))
                .map(|k| terrain.buildings[k].outline.clone())
                .collect();
            for k in 0..9000u32 {
                let p = lo + Vec2::new(dice(k, 1), dice(k, 2)) * (hi - lo);
                let ground = terrain.ground(p.x, p.y, terrain.sample(p.x, p.y).0);
                let found = (built.growth.as_ref())
                    .and_then(|words| growth::at(words, side, (p - lo) * per));
                if terrain.land_class(p.x, p.y) == class::MEADOW
                    && terrain.road_clearance(p, 2.0) >= 2.0
                    && ground.normal.y > 0.95
                    && ground.surface == Surface::Grass
                {
                    wild += 1;
                    wild_bare += u32::from(found.is_none());
                }
                let Some((height, _, four)) = found else {
                    continue;
                };
                stood += 1;
                four.iter().for_each(|&kind| kinds[usize::from(kind)] += 1);
                // (A field ends where it's drawn to, along its corners: up to one of the chunk's
                // cells from where the wheels find it. Beside its crops, not among them, its
                // ground is drawn as grass, as `kinds` has it.)
                let cell = terrain.chunk_cell(index);
                let round = |reach: f32| {
                    let at = move |k: i32| p + Vec2::new((k % 5) as f32, (k / 5) as f32) * reach;
                    (0..25).map(move |k| at(k) - 2.0 * reach)
                };
                let crop = |c: u8| matches!(c, class::FARMLAND | class::GREEN_CROP);
                let class_at = |at: Vec2| terrain.land_class(at.x, at.y);
                let what = format!("{p} in chunk {index}: {:?}, {four:?}", ground.surface);
                let there = match ground.surface {
                    Surface::Grass | Surface::Forest | Surface::Water => true,
                    Surface::Field => round(cell / 2.0)
                        .map(class_at)
                        .any(|c| growth::grows(c) || crop(c)),
                    // (Under a bridge.)
                    _ => height < ground.height - 1.0,
                };
                assert!(there, "{what}");
                among += u32::from(round(3.0).map(class_at).all(crop));
                wet += u32::from(terrain.wading(p.x, p.y, height) > 0.15);
                // (A yard's way has no paving of its own.)
                let drive = terrain.drive_at(p).map(|d| d.kind);
                assert!(
                    drive.is_none_or(|kind| kind == DriveKind::Yard),
                    "{what} on a drive"
                );
                assert!(terrain.patch_at(p).is_none(), "{what} on a pitch");
                for outline in &houses {
                    let ends = outline.iter().zip(outline.iter().cycle().skip(1));
                    let crossed = ends.filter(|(a, b)| {
                        (a.y > p.y) != (b.y > p.y)
                            && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
                    });
                    assert!(crossed.count() % 2 == 0, "{what} in a house");
                }
                let gap = (height - ground.height).abs();
                off += u32::from(gap > 0.05);
                most = most.max(gap);
            }
        }
        println!(
            "{among} among crops, {wet} in water; {stood} stand, {off} over 5 cm off the ground (at most {most:.2} m); {wild_bare} of \
             {wild} places in meadows bare; by kind {kinds:?}"
        );
        assert!(stood > 100_000);
        // (The water's drawn where it is but for its shallowest rim.)
        assert!((among.max(wet) as f32) < 0.002 * stood as f32);
        assert!((off as f32) < 0.003 * stood as f32, "{off} of {stood}");
        assert!(
            (wild_bare as f32) < 0.05 * wild as f32,
            "{wild_bare} of {wild}"
        );
        // Every kind there is grows somewhere, and nothing on what's worked or paved.
        for (kind, &count) in kinds.iter().enumerate() {
            let kind = kind as u8;
            let some = kind >= growth::VILLAGE_LAWN || growth::grows(kind);
            assert_eq!(count > 0, some, "kind {kind}: {count}");
        }
    }

    fn dice(k: u32, salt: u32) -> f32 {
        crate::terrain::hash(k * 2 + salt * 7919)
    }

    /// What grows is told the same whether the ground is drawn in detail or not, and the ground
    /// is drawn the same with the foliage and without.
    #[test]
    fn the_foliage_leaves_the_ground_as_it_is() {
        let terrain = Terrain::baked();
        let parts = Parts::new(&terrain);
        let mut grown = 0;
        for index in (0..terrain.chunk_count()).step_by(211) {
            let build = |ground: bool, foliage: bool| {
                let options = Options {
                    ground,
                    foliage,
                    ..OPTIONS
                };
                build_chunk(&parts, index, options, Default::default())
            };
            let on = build(true, true);
            for ground in [true, false] {
                let (with, without) = (build(ground, true), build(ground, false));
                super::super::tests::same(&with, &without, index);
                assert!(without.growth.is_none());
                assert!(with.growth == on.growth, "chunk {index}");
            }
            grown += u32::from(on.growth.is_some());
        }
        assert!(grown > 10, "{grown}");
    }

    /// The shader's numbers are the code's.
    #[test]
    fn the_shader_reads_what_is_written() {
        let shader = include_str!("../shaders/foliage.wesl");
        for (name, value) in [
            ("WIND", WIND),
            ("CAR", CAR),
            ("TABLE", TABLE),
            ("LEAF", LEAF),
            ("HEAD", growth::HEAD as u32),
            ("VILLAGE_LAWN", growth::VILLAGE_LAWN.into()),
            ("REEDS", growth::REEDS.into()),
            ("NO_GROUND", growth::NO_GROUND.into()),
            ("LEVELS", LEVELS.len() as u32),
        ] {
            let line = format!("const {name}: u32 = {value}u;");
            assert!(shader.contains(&line), "{line}");
        }
        for (name, value) in [
            ("APART", growth::APART),
            ("LIGHT", growth::LIGHT),
            ("GREEN", growth::GREEN),
        ] {
            let line = format!("const {name}: f32 = {value:?};");
            assert!(shader.contains(&line), "{line}");
        }
        for l in &LEVELS {
            let (side, leaves) = (l.side, l.leaves);
            let line = format!(
                "return Level({side}u, {:?}, {:?}, {leaves}u);",
                l.apart, l.reach
            );
            assert!(shader.contains(&line), "{line}");
        }
        // The ground's colours are `ground.wesl`'s, line for line.
        let ground = include_str!("../shaders/ground.wesl");
        for (from, to) in [
            ("fn hash(", "\n}\n"),
            ("fn land_base(", "\n}\n"),
            ("const LARGE", ";"),
            ("const PATCHES", ";"),
            ("const TUSSOCKS", ";"),
            ("const VERGE", ";"),
        ] {
            let part = |text: &'static str| {
                let start = text.find(from).unwrap_or_else(|| panic!("no {from}"));
                &text[start..start + text[start..].find(to).unwrap()]
            };
            assert_eq!(part(shader), part(ground));
        }
        assert!(ground.contains("case LAWN: { return vec3(0.33, 0.52, 0.24); }"));
        assert!(shader.contains("const LAWN: vec3<f32> = vec3(0.33, 0.52, 0.24);"));
    }

    /// The cells of a level round the eye (the shader's `cell`).
    fn cells(level: &Level, eye: Vec2) -> impl Iterator<Item = IVec2> {
        let side = level.side as i32;
        let first = (eye / level.apart).floor().as_ivec2() - side / 2;
        (0..side * side).map(move |k| first + IVec2::new(k % side, k / side))
    }

    /// Wherever the eye is, a level's square has every cell whose tuft may be within its reach:
    /// so a tuft, which has its place from its cell alone, is there until it has shrunk away,
    /// and none comes in but at no size.
    #[test]
    fn a_tuft_stays_as_the_eye_moves() {
        for level in &LEVELS {
            for k in 0..40 {
                let eye = Vec2::new(-3000.0 + 7.13 * k as f32, 2500.0 - 3.77 * k as f32);
                let here: std::collections::HashSet<IVec2> = cells(level, eye).collect();
                let reach = (level.reach / level.apart).ceil() as i32 + 1;
                let middle = (eye / level.apart).floor().as_ivec2();
                for z in -reach..=reach {
                    for x in -reach..=reach {
                        let cell = middle + IVec2::new(x, z);
                        // (Its tuft is anywhere in it.)
                        let lo = cell.as_vec2() * level.apart;
                        let near = eye.clamp(lo, lo + level.apart).distance(eye) < level.reach;
                        assert!(!near || here.contains(&cell), "{cell} for {eye}");
                    }
                }
            }
        }
        let triangles = leaves() as usize * TRIANGLES.len() / 3;
        println!("{} leaves, {triangles} triangles", leaves());
        assert_eq!(
            indices().indices().unwrap().len(),
            TRIANGLES.len() * leaves() as usize
        );
    }

    /// The car's box: a point in it is within half its size, its floor under its middle.
    #[test]
    fn our_cars_box_is_where_it_stands() {
        let hull = crate::physics::collision::Obb {
            center: Vec3::new(0.0, 0.6, 0.2),
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            half: Vec3::new(0.9, 0.5, 2.1),
        };
        let at = Transform::from_xyz(-812.0, 251.0, 3300.0).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            2.1,
            0.1,
            -0.05,
        ));
        let words = car_words(Some((&hull, &at.into()))).map(f32::from_bits);
        let into = |p: Vec3| {
            let row = |k: usize| Vec4::from_slice(&words[4 * k..]).dot(p.extend(1.0));
            Vec3::new(row(0), row(1), row(2))
        };
        for p in [
            Vec3::ZERO,
            Vec3::new(0.9, -0.5, 2.1),
            Vec3::new(2.0, 0.0, -3.0),
        ] {
            let world = at.transform_point(hull.center + p);
            assert!(into(world).distance(p) < 2e-3, "{} for {p}", into(world));
        }
        assert_eq!(&words[12..], [0.9, 0.5, 2.1, 1.0]);
        assert_eq!(car_words(None), [0; 16]);
    }

    /// There's a block for every chunk that may be loaded; they're given back as chunks go, and
    /// with the setting off nothing is left of it.
    #[test]
    fn turned_off_nothing_is_left() {
        use bevy::ecs::system::RunSystemOnce;
        let terrain = Terrain::baked();
        let kept = ViewDistance::Far.reach().1;
        let side = terrain.chunk_side();
        let middle = |index: usize| terrain.chunk_bounds(index).0 + side / 2.0;
        for k in 0..60 {
            let eye = Vec2::new(-1000.0 + 13.0 * k as f32, 500.0 + 29.0 * k as f32);
            let near =
                (terrain.chunks_near(eye, kept)).filter(|&i| middle(i).distance(eye) <= kept);
            assert!(near.count() <= blocks(side) as usize);
        }
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<FoliageMaterial>()
            .init_asset::<ShaderBuffer>()
            .init_resource::<Foliage>();
        let block = growth::HEAD + terrain.growth_side().pow(2);
        let map = terrain.clone();
        let plant = move |mut commands: Commands,
                          mut meshes: ResMut<Assets<Mesh>>,
                          mut buffers: ResMut<Assets<ShaderBuffer>>,
                          mut plants: FoliageAssets| {
            for index in 0..blocks(side) as usize {
                let points = vec![0; block];
                let assets = (&mut *meshes, Some(&mut *buffers));
                plants.plant(&mut commands, assets, &map, true, index, points);
            }
        };
        app.world_mut().run_system_once(plant).unwrap();
        let drawn = |app: &App| {
            let foliage = app.world().resource::<Foliage>();
            let drawn = foliage.drawn.as_ref().unwrap();
            (drawn.chunks.len(), drawn.free.len())
        };
        assert_eq!(drawn(&app), (blocks(side) as usize, 0));
        let unload = |mut plants: FoliageAssets| (0..30).for_each(|i| plants.unload(i));
        app.world_mut().run_system_once(unload).unwrap();
        assert_eq!(drawn(&app), (blocks(side) as usize - 30, 30));
        let clear = |mut commands: Commands, mut plants: FoliageAssets| plants.clear(&mut commands);
        app.world_mut().run_system_once(clear).unwrap();
        app.update();
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&Mesh3d>().iter(world).count(), 0);
        assert!(world.resource::<Assets<Mesh>>().is_empty());
        assert!(world.resource::<Assets<ShaderBuffer>>().is_empty());
        assert!(world.resource::<Assets<FoliageMaterial>>().is_empty());
        let foliage = world.resource::<Foliage>();
        assert!(foliage.drawn.is_none() && foliage.writes.is_empty());
    }

    /// What the points cost a chunk's build, over every 11th chunk. Run alone: `cargo test
    /// --profile release-dev foliage_build_costs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn foliage_build_costs() {
        let terrain = Terrain::baked();
        let parts = Parts::new(&terrain);
        let (mut total, mut chunks) = ([0.0; 2], 0);
        for index in (0..terrain.chunk_count()).step_by(11) {
            if !terrain.has_chunk(index) {
                continue;
            }
            for (k, total) in total.iter_mut().enumerate() {
                let options = Options {
                    foliage: k == 1,
                    ..OPTIONS
                };
                let times = (0..3).map(|_| {
                    let start = std::time::Instant::now();
                    std::hint::black_box(build_chunk(&parts, index, options, Default::default()));
                    start.elapsed().as_secs_f32() * 1000.0
                });
                *total += times.fold(f32::MAX, f32::min);
            }
            chunks += 1;
        }
        let [without, with] = total.map(|t| t / chunks as f32);
        println!("{chunks} chunks: {without:.2} ms a chunk without, {with:.2} ms with");
    }
}
