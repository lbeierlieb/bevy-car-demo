//! Streams the map's meshes: only chunks near the camera are built and kept on the GPU,
//! so memory stays the same however big the map is. Each loaded chunk has a mesh per
//! `Layer` it has anything of: ground (one material, `ground`: the villages' ground near
//! the eye), road ribbons and their paint, objects (bridges, fences, things in the
//! gardens), small and fine things, windows, solar panels, houses (simple and detailed,
//! and the detailed ones' shadow casters), the delineator posts along the roads and their
//! reflectors (`delineators`), trees (swaying in the wind, `wind::SwayMaterial`), the
//! crops' canopy (`crops`) and water.
//!
//! Streaming (`stream`): chunks whose middle is within the view distance's reach
//! (`ViewDistance::reach`) are built nearest first. A chunk's build (its meshes, several
//! milliseconds: longer than a frame at a high frame rate) runs in the builder
//! (`worker`, `Builders`: natively a thread of its own building a few side by side, on
//! the web the page's Worker; the same code and messages), which keeps its own copy of
//! the map and its own `Parts` (made again there as groups come and go) and hands each
//! chunk's meshes back as arrays, `remote_in_flight` asked at a time; the main thread
//! only spawns them, so driving never waits for one, and keeps no `Parts`. Without a
//! builder (the web without a Worker) a chunk is built in the frame, within
//! `BUILD_BUDGET` a frame (at least one). What a build reads is `Parts` (the map's clone: cheap, see
//! `Terrain::chunks_mut`).
//!
//! After a far move (a join, a race's start, a rescue, a shot's `PLACE`) every chunk
//! missing within `NEAR_RING` of the camera is asked for at once, first, and
//! the rest as above (without a builder within `FILL_BUDGET` a frame) until nothing in
//! reach is missing (it logs "View at … filled"). The builder's chunks land
//! one after another, the nearest first (the near ring's before all others), at most one a
//! frame. Its meshes become assets first, `UPLOAD` bytes of them a frame (what makes a frame
//! long is their upload, on the render thread, a whole chunk's up to several milliseconds),
//! and with the last of them the chunk is spawned, whole. It runs after the
//! camera's move is propagated and before the asset events and visibility, so the new
//! chunks are drawn in the frame they're spawned; meshes placed at a chunk's middle get
//! their `GlobalTransform` at spawn for that.

use std::sync::Arc;

use bevy::asset::AssetEventSystems;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::visibility::{VisibilityRange, VisibilitySystems};
use bevy::light::NotShadowCaster;
use bevy::mesh::{MeshTag, VertexAttributeValues};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::platform::collections::HashMap;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::renderer::RenderDevice;
use bevy::shader::ShaderRef;
use bevy::transform::TransformSystems;

use crate::buildings::{Buildings, HouseLook, HouseMaterial, HouseMesh, HouseMeshes};
use crate::delineators::Delineators;
use crate::fences::Fences;
use crate::graphics::{Buildings as Detail, Crops, Graphics, Trees, ViewDistance};
use crate::markings::Markings;
use crate::terrain::{FlatMesh, RoadRibbons, Terrain};
use crate::things::{ThingMeshes, signs};
use crate::trees::placed::{self, Placed, PlacedAssets};
use crate::trees::{Forest, TreeMesh};

mod arrays;
pub mod foliage;
#[cfg(test)]
pub(crate) use arrays::pack;
pub mod ground;
pub mod worker;

use foliage::FoliageAssets;
use worker::{Builders, FromWorker, Reply, ToWorker};

/// Without a builder (chunks built in the frame: the web without a Worker), chunks are
/// built nearest first each frame until this much time has gone (s), at least one: a
/// chunk (about 100 m square) takes some 8 ms on average in the sandbox VM
/// (`chunk_build_costs`), a village's up to about 15 ms, one in the fields less.
const BUILD_BUDGET: f32 = 0.004;
/// A chunk missing this near the camera (m, to the chunk's nearest point) means a far
/// move (a join, a race's start, a rescue across the map): every chunk missing within it
/// is asked of the builder at once, before the others, whatever `remote_in_flight` or the
/// budget; no frame waits for them, they land as the builder hands them back (without a
/// builder they're built in the frame). Up to 4 chunks (the camera near a corner); at
/// 80 m it was 7, and at 150 m about 16.
const NEAR_RING: f32 = 50.0;
/// Without a builder, the budget while the view fills after a far move (s), until nothing
/// within the load distance is missing.
const FILL_BUDGET: f32 = 0.012;
/// Houses are detailed this near a chunk's middle (m), crossfading to simple over it
/// (switching in its middle where the crossfade can't be drawn, see `crossfades`).
const DETAILED_RANGE: std::ops::Range<f32> = 140.0..170.0;
/// How many chunks are asked of the Worker at a time (it builds one after another; one
/// more waiting keeps it busy, more would only be dropped when the camera turns away),
/// besides a far move's near ring. Natively `worker::native::in_flight`.
#[cfg(target_arch = "wasm32")]
const REMOTE_IN_FLIGHT: usize = 2;
/// The most of a chunk's meshes made into assets a frame (bytes), so uploaded by its render
/// frame: about 0.6 ms there (a megabyte takes more than one, measured on a desktop; a
/// chunk has up to two and a half). A single larger mesh goes alone (the largest, a village
/// chunk's houses, isn't much larger: `chunk_triangles`). Enough for the motorway: at 60 fps
/// twenty chunks and more a second, where a car at 250 km/h meets nine.
/// (Bevy's `RenderAssetBytesPerFrame` can't do it: the meshes' upload doesn't heed it.)
const UPLOAD: usize = 512 << 10;
/// The same while the view fills after a far move: about a whole chunk a frame.
const FILL_UPLOAD: usize = 3 << 20;
/// How long a frame takes in what the Worker handed back (s; copied in and read into
/// meshes, about a millisecond a chunk natively: `a_chunk_written_as_arrays_reads_back_the_same`),
/// at least one.
const TAKE_IN_BUDGET: f32 = 0.002;

pub struct SceneryPlugin;

impl Plugin for SceneryPlugin {
    fn build(&self, app: &mut App) {
        // The page's Worker, if it started one; natively the builder's thread.
        #[cfg(target_arch = "wasm32")]
        if let Some(builders) = worker::web::connect() {
            app.insert_resource(builders);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !app.world().contains_resource::<Builders>() {
            app.insert_resource(worker::native::start());
        }
        bevy::asset::embedded_asset!(app, "shaders/ground.wesl");
        bevy::asset::embedded_asset!(app, "shaders/wet_road.wesl");
        bevy::asset::embedded_asset!(app, "shaders/house.wesl");
        bevy::asset::embedded_asset!(app, "shaders/letters.wesl");
        app.add_plugins((
            MaterialPlugin::<RoadMaterial>::default(),
            MaterialPlugin::<HouseMaterial>::default(),
            MaterialPlugin::<signs::LettersMaterial>::default(),
        ));
        ground::plugin(app);
        placed::plugin(app);
        foliage::plugin(app);
        app.add_plugins((
            crate::water::WaterPlugin,
            crate::wind::WindPlugin,
            crate::crops::CropsPlugin,
            crate::things::tall::TallPlugin,
            crate::things::wires::WiresPlugin,
        ))
        .add_message::<Reload>()
        .add_systems(Startup, setup)
        // After the camera's move is propagated, so a far move's near ring is built for
        // where the camera is now, and before the new meshes' asset events, bounds and
        // visibility are worked out, so the new chunks are drawn in this frame.
        .add_systems(
            PostUpdate,
            (
                reload,
                // (Not above a quick travel's clouds: the ground isn't drawn there, and
                // the chunks under the flight would be built for nothing; but over its
                // point, for the descent through them.)
                stream.run_if(|aloft: Option<Res<crate::travel::clouds::Aloft>>| {
                    aloft.is_none_or(|aloft| aloft.builds())
                }),
                ground::assign,
                wet,
            )
                .chain()
                .after(TransformSystems::Propagate)
                .before(AssetEventSystems)
                .before(VisibilitySystems::CalculateBounds)
                .before(VisibilitySystems::VisibilityPropagate),
        );
    }
}

/// The `Fine` layer (thin fences, the small things in the gardens, lantern poles) is drawn
/// this near a chunk's middle (m): a few centimetres thick, they're far below a pixel
/// beyond, even at 4K, and in villages they were most of a chunk's triangles.
const FINE_RANGE: f32 = 250.0;

/// The render layer of what's drawn only into the sun's shadow map (the sun has it beside
/// the default one, cameras don't): the detailed houses' stand-in casters.
pub const SHADOW_LAYER: usize = 1;

/// Sent after the `Terrain` resource was replaced (the map editor's re-bake): every chunk
/// is built again from the new map. (A streamed map's groups coming and going need none:
/// `Terrain::revision`, see `reload`.)
#[derive(Message)]
pub struct Reload;

/// The roads' and their markings' material: the standard one, wet as the weather makes
/// the roads (`weather::wet`, `shaders/wet_road.wesl`).
pub type RoadMaterial = ExtendedMaterial<StandardMaterial, WetRoad>;

/// The wet roads' extension: their wetness and the sky's haze as told.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct WetRoad {
    #[uniform(100)]
    #[reflect(ignore)]
    pub surface: crate::weather::wet::Surface,
}

impl MaterialExtension for WetRoad {
    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/wet_road.wesl".into()
    }
}

/// Tells the roads', the markings', the ground's and the houses' materials the wet look when it's
/// told anew (`weather::wet::Told`): only then are they written.
fn wet(
    told: Option<Res<crate::weather::wet::Told>>,
    scenery: Option<Res<Scenery>>,
    layers: Option<Res<ground::Layers>>,
    mut roads: ResMut<Assets<RoadMaterial>>,
    mut grounds: ResMut<Assets<ground::GroundMaterial>>,
    mut houses: ResMut<Assets<HouseMaterial>>,
) {
    let (Some(told), Some(scenery)) = (told, scenery) else {
        return;
    };
    // (A new map's `Scenery` has new materials, dry until told.)
    if !told.is_changed() && !scenery.is_added() {
        return;
    }
    let surface = told.surface;
    for handle in [&scenery.road_material, &scenery.paint_material] {
        if let Some(mut material) = roads.get_mut(handle) {
            material.extension.surface = surface;
        }
    }
    if let Some(mut material) = houses.get_mut(&scenery.house_material) {
        material.extension.surface = surface;
    }
    if let Some(layers) = layers {
        ground::wet(&layers, &mut grounds, surface);
    }
}

/// The material of the windows lit at night (`night` sets how much they glow).
#[derive(Resource)]
pub struct WindowGlow(pub Handle<StandardMaterial>);

/// The material of the delineator posts' reflectors (`night` makes them glow in the dark).
#[derive(Resource)]
pub struct ReflectorGlow(pub Handle<StandardMaterial>);

/// What chunks are built from: the map (a clone, without its obstacles, which a build
/// doesn't need and which change with the parked cars) and its things by chunk. The
/// builder's (`worker::Builder`; here only on the web without a Worker), shared with the
/// builds running; made anew for a new map and (a streamed map) whenever groups come or
/// go, sharing what's made of the layer's roads alone.
struct Parts {
    terrain: Terrain,
    roads: RoadRibbons,
    markings: Arc<Markings>,
    buildings: Buildings,
    fences: Fences,
    things: crate::things::Things,
    lanterns: crate::lanterns::Lanterns,
    track: crate::rail::track::Track,
    forest: Forest,
    delineators: Delineators,
    junctions: Arc<crate::delineators::Junctions>,
    /// Per chunk, whether something it's built with isn't known yet (a streamed map's: its
    /// piers', track's or posts' places needed ground that isn't here); empty: none.
    unsure: Vec<bool>,
}

impl Parts {
    fn new(terrain: &Terrain) -> Self {
        Self::again(None, terrain)
    }

    /// The parts of `terrain`, taking what's made of the roads alone (the markings, the
    /// junctions the posts keep off, the ribbons' runs by chunk) from `old` if it's of the
    /// same map.
    fn again(old: Option<&Parts>, terrain: &Terrain) -> Self {
        let clone = terrain.without_obstacles();
        let old = old.filter(|o| o.terrain.fingerprint == terrain.fingerprint);
        let markings = old.map_or_else(|| Arc::new(Markings::new(terrain)), |o| o.markings.clone());
        let junctions = old.map_or_else(
            || Arc::new(crate::delineators::junctions(terrain)),
            |o| o.junctions.clone(),
        );
        let mut parts = Self {
            roads: RoadRibbons::again(old.map(|o| &o.roads), terrain),
            markings,
            buildings: Buildings::new(terrain),
            fences: Fences::new(terrain),
            things: crate::things::Things::new(terrain),
            lanterns: crate::lanterns::Lanterns::new(terrain),
            track: crate::rail::track::Track::new(terrain),
            forest: Forest::new(terrain),
            delineators: Delineators::with(terrain, &junctions),
            junctions,
            terrain: clone,
            unsure: Vec::new(),
        };
        let unsure: Vec<usize> = (parts.roads.unsure().iter())
            .chain(parts.track.unsure())
            .chain(parts.delineators.unsure())
            .copied()
            .collect();
        for index in unsure {
            if parts.unsure.is_empty() {
                parts.unsure = vec![false; terrain.chunk_count()];
            }
            parts.unsure[index] = true;
        }
        parts
    }

    /// Whether chunk `index` can be built: it's here and all it's built with is known.
    fn ready(&self, index: usize) -> bool {
        self.terrain.chunk_resident(index) && !self.unsure.get(index).copied().unwrap_or(false)
    }
}

/// Measures what `Parts::new` holds and its peak, and each of its parts alone (tests'
/// `map_memory`); the bytes it holds.
#[cfg(test)]
pub(crate) fn parts_memory(terrain: &Terrain) -> isize {
    use crate::terrain::memory::{line, measure};
    let (parts, took) = measure(|| Parts::new(terrain));
    line("scenery's Parts::new", &took);
    drop(parts);
    macro_rules! part {
        ($name:literal, $make:expr) => {
            let (part, took) = measure(|| $make);
            line(concat!("  ", $name), &took);
            drop(part);
        };
    }
    part!("the terrain's clone", terrain.without_obstacles());
    part!("RoadRibbons", RoadRibbons::new(terrain));
    part!("Markings", Markings::new(terrain));
    part!("Buildings", Buildings::new(terrain));
    part!("Fences", Fences::new(terrain));
    part!("Things", crate::things::Things::new(terrain));
    part!("Lanterns", crate::lanterns::Lanterns::new(terrain));
    part!("Track", crate::rail::track::Track::new(terrain));
    part!("Forest", Forest::new(terrain));
    part!("Delineators", Delineators::new(terrain));
    took.held
}

#[derive(Resource)]
struct Scenery {
    /// The map the chunks are of (a clone of it, shared: a frame's streaming reads it
    /// beside the rest of `Scenery` without copying it), and what they're built from here
    /// (none where the builder builds them: always natively).
    terrain: Arc<Terrain>,
    parts: Option<Arc<Parts>>,
    /// Whether the builder builds them (`Builders`), and the generation of what's asked of
    /// it (up by one whenever the chunks are built anew: what comes of an older one is
    /// dropped).
    remote: bool,
    generation: u32,
    /// The ground's (`ground::Layers::material`).
    ground_material: Handle<ground::GroundMaterial>,
    road_material: Handle<RoadMaterial>,
    /// The road markings' (its own, so night or wet looks can change it alone).
    paint_material: Handle<RoadMaterial>,
    object_material: Handle<StandardMaterial>,
    /// The houses' walls and roofs (`shaders/house.wesl`), near and far.
    house_material: Handle<HouseMaterial>,
    letters_material: Handle<signs::LettersMaterial>,
    window_material: Handle<StandardMaterial>,
    panel_material: Handle<StandardMaterial>,
    reflector_material: Handle<StandardMaterial>,
    /// The houses' level of detail the loaded chunks were built with.
    detail: Detail,
    /// Whether detailed and simple houses crossfade (`crossfades`), else they switch.
    crossfade: bool,
    /// Whether the loaded chunks have the crops' canopy (and the soil under it).
    canopy: bool,
    /// The trees the loaded chunks were built with.
    trees: Trees,
    /// Whether the loaded chunks' ground is made for the detail (`Terrain::detail_ground`).
    ground_detail: bool,
    /// Whether the loaded chunks have the foliage's points (`Terrain::growth`).
    foliage: bool,
    /// The crops' outlines of chunks near the loaded ones, kept for the canopy and the
    /// ground of the chunks next to them (`crops::soil` looks into the neighbours'); a
    /// build takes those near its chunk along and brings back the ones it made.
    outlines: crate::crops::Outlines,
    /// Entities of each loaded chunk, by chunk index.
    loaded: Vec<Option<Vec<Entity>>>,
    /// The chunks being built, by chunk index (dropping one cancels it; a Worker's goes on,
    /// and what it hands back is dropped).
    building: HashMap<usize, Building>,
    /// While the view fills after a far move (a hole in `NEAR_RING`), until nothing
    /// within the load distance is missing.
    fill: Option<Fill>,
    /// The chunks whose build needed a chunk that isn't here (a streamed map's), tried
    /// again when groups come or go.
    waiting: std::collections::HashSet<usize>,
}

impl Scenery {
    /// Every chunk built again (despawned, the builds running dropped, the Worker's too).
    fn clear(
        &mut self,
        commands: &mut Commands,
        placed: &mut PlacedAssets,
        plants: &mut FoliageAssets,
        builders: Option<&Builders>,
    ) {
        placed.clear();
        plants.clear(commands);
        for entity in self.loaded.iter_mut().filter_map(Option::take).flatten() {
            commands.entity(entity).despawn();
        }
        self.building.clear();
        self.outlines.clear();
        self.waiting.clear();
        self.generation += 1;
        if let Some(builders) = builders.filter(|_| self.remote) {
            builders.tell(&ToWorker::Clear {
                generation: self.generation,
            });
        }
    }

    /// The parts of `terrain` (none where the Worker builds them).
    fn parts_of(&self, terrain: &Terrain) -> Option<Arc<Parts>> {
        (!self.remote).then(|| Arc::new(Parts::again(self.parts.as_deref(), terrain)))
    }
}

/// How a view's filling went, logged once it's complete.
struct Fill {
    /// Where the camera was when it began (m, x and z).
    at: Vec2,
    since: Instant,
    frames: u32,
    chunks: usize,
    /// The longest frame's streaming (s).
    worst: f32,
}

#[allow(clippy::too_many_arguments)]
fn setup(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut ground_materials: ResMut<Assets<ground::GroundMaterial>>,
    mut road_materials: ResMut<Assets<RoadMaterial>>,
    mut house_materials: ResMut<Assets<HouseMaterial>>,
    mut letters_materials: ResMut<Assets<signs::LettersMaterial>>,
    mut images: ResMut<Assets<Image>>,
    builders: Option<Res<Builders>>,
) {
    let remote = builders.is_some();
    let layers = ground::layers(&terrain, &mut ground_materials, &mut images);
    if let Some(builders) = &builders
        && !terrain.is_streamed()
    {
        builders.whole(&terrain);
    }
    let clone = terrain.without_obstacles();
    let window = materials.add(StandardMaterial {
        perceptual_roughness: 0.2,
        ..default()
    });
    commands.insert_resource(WindowGlow(window.clone()));
    let reflector = materials.add(StandardMaterial {
        perceptual_roughness: 0.3,
        ..default()
    });
    commands.insert_resource(ReflectorGlow(reflector.clone()));
    commands.insert_resource(Scenery {
        parts: (!remote).then(|| Arc::new(Parts::new(&terrain))),
        terrain: Arc::new(clone),
        remote,
        generation: 0,
        ground_material: layers.material.clone(),
        road_material: road_materials.add(ExtendedMaterial {
            base: StandardMaterial {
                perceptual_roughness: 0.9,
                depth_bias: 1.0,
                ..default()
            },
            extension: WetRoad::default(),
        }),
        // White, rough; drawn over the road's ribbon (`markings::LIFT`).
        paint_material: road_materials.add(ExtendedMaterial {
            base: StandardMaterial {
                perceptual_roughness: 0.7,
                depth_bias: 4.0,
                ..default()
            },
            extension: WetRoad::default(),
        }),
        object_material: materials.add(StandardMaterial {
            perceptual_roughness: 0.85,
            ..default()
        }),
        house_material: house_materials.add(ExtendedMaterial {
            base: StandardMaterial {
                perceptual_roughness: 0.85,
                ..default()
            },
            extension: HouseLook::default(),
        }),
        letters_material: letters_materials.add(signs::material()),
        window_material: window.clone(),
        // Glass over the cells: a sheen of the sky and the sun.
        panel_material: materials.add(StandardMaterial {
            perceptual_roughness: 0.25,
            reflectance: 0.6,
            ..default()
        }),
        reflector_material: reflector,
        detail: Detail::Detailed,
        crossfade: false,
        canopy: true,
        trees: Trees::Simple,
        ground_detail: false,
        foliage: false,
        outlines: Default::default(),
        loaded: vec![None; terrain.chunk_count()],
        building: HashMap::default(),
        fill: None,
        waiting: Default::default(),
    });
    commands.insert_resource(layers);
}

/// Whether bevy can draw a `VisibilityRange`'s crossfade on this device. Where storage
/// buffers are short (WebGL 2) the vertex shader reads the ranges from a uniform array of
/// 64 `Vec4`s (1024 bytes), but bevy 0.20.1's view layout declares that binding at least
/// 16 bytes (`mesh_view_bindings.rs`, binding 14), so every pipeline of a crossfading mesh
/// fails validation and the game quits. Abrupt ranges never read the buffer (the shader
/// only does under `VISIBILITY_RANGE_DITHER`), so there the houses switch instead.
/// Six storage buffers: the shader's test (`AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_6`).
fn crossfades(device: &RenderDevice) -> bool {
    device.limits().max_storage_buffers_per_shader_stage >= 6
}

/// The ranges of a chunk's detailed and simple houses: crossfading over `DETAILED_RANGE`,
/// or switching abruptly in its middle.
fn house_ranges(crossfade: bool) -> (VisibilityRange, VisibilityRange) {
    if crossfade {
        (
            VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: DETAILED_RANGE,
                use_aabb: false,
            },
            VisibilityRange {
                start_margin: DETAILED_RANGE,
                end_margin: f32::MAX..f32::MAX,
                use_aabb: false,
            },
        )
    } else {
        let switch = (DETAILED_RANGE.start + DETAILED_RANGE.end) / 2.0;
        (
            VisibilityRange::abrupt(0.0, switch),
            VisibilityRange::abrupt(switch, f32::MAX),
        )
    }
}

fn reload(
    mut commands: Commands,
    mut reloads: MessageReader<Reload>,
    terrain: Res<Terrain>,
    mut scenery: ResMut<Scenery>,
    mut placed: PlacedAssets,
    mut plants: FoliageAssets,
    builders: Option<Res<Builders>>,
) {
    let clone = || terrain.without_obstacles();
    if reloads.read().count() > 0 {
        scenery.clear(&mut commands, &mut placed, &mut plants, builders.as_deref());
        // (A streamed map's layer and groups are told the builder as they come.)
        if let Some(builders) = builders.as_deref().filter(|_| scenery.remote)
            && !terrain.is_streamed()
        {
            builders.whole(&terrain);
        }
        scenery.parts = None;
        scenery.parts = scenery.parts_of(&terrain);
        scenery.terrain = Arc::new(clone());
        scenery.loaded = vec![None; terrain.chunk_count()];
        return;
    }
    let had = &scenery.terrain;
    if had.fingerprint != terrain.fingerprint || had.revision() == terrain.revision() {
        return;
    }
    // A streamed map's groups came or went: the parts again (the builder makes its own),
    // the chunks gone taken away (and their builds), those waiting tried again. The
    // chunks built stay: each is as the whole map's.
    let _span = crate::profile_span!("scenery: a revision");
    let scenery = &mut *scenery;
    scenery.parts = scenery.parts_of(&terrain);
    scenery.terrain = Arc::new(clone());
    for (index, loaded) in scenery.loaded.iter_mut().enumerate() {
        if loaded.is_some() && !terrain.chunk_resident(index) {
            for entity in loaded.take().unwrap() {
                commands.entity(entity).despawn();
            }
            placed.unload(index);
            plants.unload(index);
        }
    }
    scenery
        .building
        .retain(|&index, _| terrain.chunk_resident(index));
    scenery
        .outlines
        .retain(|index| terrain.chunk_resident(index));
    scenery.waiting.clear();
}

/// A chunk being built, and the map's revision it was asked at.
struct Building {
    revision: u64,
    state: BuildState,
}

enum BuildState {
    /// Built (on the web without a Worker, in the frame), or handed back by the builder.
    Done(Built),
    /// Asked of the builder.
    Asked,
    /// Its meshes are being made into assets, over some frames (`UPLOAD`).
    Landing(Landing),
}

/// A built chunk on its way: the meshes that are assets already (dropping their handles
/// frees them), and those that aren't.
struct Landing {
    origin: Vec3,
    placed: Option<Placed>,
    growth: Option<Vec<u32>>,
    assets: Vec<(Layer, Handle<Mesh>)>,
    rest: std::vec::IntoIter<(Layer, Mesh)>,
}

impl Landing {
    fn new(built: Built) -> Self {
        let Built { origin, meshes, .. } = built;
        Self {
            origin,
            placed: built.placed.map(|p| *p),
            growth: built.growth,
            assets: Vec::with_capacity(meshes.len()),
            rest: meshes.into_iter(),
        }
    }

    /// Makes the next meshes into assets as `room` (bytes, less what they take) lasts, one
    /// at least while there's any. Whether all of them are.
    fn go_on(&mut self, meshes: &mut Assets<Mesh>, room: &mut usize) -> bool {
        while let Some((_, mesh)) = self.rest.as_slice().first() {
            let size = bytes(mesh);
            // (More than a frame's whole room: alone.)
            if *room == 0 || (size > *room && *room < UPLOAD) {
                return false;
            }
            *room = room.saturating_sub(size);
            let (layer, mesh) = self.rest.next().unwrap();
            self.assets.push((layer, meshes.add(mesh)));
        }
        true
    }
}

/// Builds chunk `index` here, in the frame (the web without a Worker).
fn start(parts: &Arc<Parts>, index: usize, options: Options, outlines: Outlines) -> Building {
    let revision = parts.terrain.revision();
    let state = BuildState::Done(build_chunk(parts, index, options, outlines));
    Building { revision, state }
}

impl Building {
    fn is_done(&self) -> bool {
        !matches!(self.state, BuildState::Asked)
    }
}

/// How many chunks are asked of the builder at a time (besides a far move's near ring).
fn remote_in_flight() -> usize {
    #[cfg(target_arch = "wasm32")]
    return REMOTE_IN_FLIGHT;
    #[cfg(not(target_arch = "wasm32"))]
    worker::native::in_flight()
}

/// Takes in what the builder handed back (`bytes`): a build it was asked for (an older
/// generation's, or one not wanted any more, dropped).
fn take_in(scenery: &mut Scenery, bytes: &[u8]) {
    match FromWorker::read(bytes) {
        Ok(FromWorker::Built {
            generation,
            revision,
            index,
            built,
        }) => {
            let index = index as usize;
            if let Some(building) = scenery.building.get_mut(&index)
                && generation == scenery.generation
                && matches!(building.state, BuildState::Asked)
            {
                building.revision = revision;
                building.state = BuildState::Done(built);
            }
        }
        Ok(FromWorker::Problem(why)) => warn!("The chunks' builder: {why}"),
        // (`net::map_stream`'s and the tufts': never sorted here.)
        Ok(FromWorker::Boxes(_) | FromWorker::Tuft(_)) => {}
        Err(why) => warn!("What the chunks' builder handed back: {why}"),
    }
}

type Outlines = crate::crops::Outlines;

#[allow(clippy::too_many_arguments)]
fn stream(
    mut commands: Commands,
    mut scenery: ResMut<Scenery>,
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Query<&GlobalTransform, crate::mirrors::MainView>,
    graphics: Option<Res<Graphics>>,
    water: Option<Res<crate::water::Water>>,
    (trees, mut placed, mut plants): (
        Option<Res<crate::wind::TreeMaterial>>,
        PlacedAssets,
        FoliageAssets,
    ),
    crops: Option<Res<crate::crops::CropMaterialHandle>>,
    device: Option<Res<RenderDevice>>,
    builders: Option<Res<Builders>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let scenery = &mut *scenery;
    // How far chunks are loaded and kept follows the fog (the editors see far, and their
    // houses are detailed).
    let (load, unload) = (graphics.as_ref().map_or(ViewDistance::Far, |g| g.view)).reach();
    let detail = graphics.as_ref().map_or(Detail::Detailed, |g| g.buildings);
    let style = match &device {
        Some(device) if placed::drawable(device) => {
            graphics.as_ref().map_or(Trees::Leafy, |g| g.trees)
        }
        _ => Trees::Simple,
    };
    let ground = graphics.as_ref().is_none_or(|g| g.ground);
    // (Not in the editors: it would hide what's edited.)
    let foliage = graphics.as_ref().is_some_and(|g| g.foliage)
        && device
            .as_ref()
            .is_some_and(|device| placed::drawable(device));
    let canopy = graphics.is_none_or(|g| g.crops != Crops::Off);
    let crossfade = device.is_some_and(|device| crossfades(&device));
    if (
        scenery.detail,
        scenery.crossfade,
        scenery.canopy,
        scenery.trees,
        scenery.ground_detail,
        scenery.foliage,
    ) != (detail, crossfade, canopy, style, ground, foliage)
    {
        // Every chunk again with the other houses, crops, trees, ground or foliage.
        scenery.clear(&mut commands, &mut placed, &mut plants, builders.as_deref());
        scenery.detail = detail;
        scenery.crossfade = crossfade;
        scenery.canopy = canopy;
        scenery.trees = style;
        scenery.ground_detail = ground;
        scenery.foliage = foliage;
    }
    let materials = Materials {
        water: water.as_ref().map(|w| &w.0),
        trees: trees.as_ref().map(|t| &t.0),
        crops: crops.as_ref().filter(|_| canopy).map(|c| &c.0),
    };
    let options = Options {
        detailed: detail == Detail::Detailed,
        crops: materials.crops.is_some(),
        trees: style,
        ground,
        foliage,
    };
    let parts = scenery.parts.clone();
    // (Shared, not copied: `land` borrows the rest of `scenery`.)
    let terrain = Arc::clone(&scenery.terrain);
    let terrain = &*terrain;
    let revision = terrain.revision();
    let eye = camera.translation().xz();
    let builders = builders.as_deref().filter(|_| scenery.remote);
    // What the builder handed back, within the budget (at least one).
    if let Some(builders) = builders {
        let start = Instant::now();
        while let Some(bytes) = builders.reply(Reply::Chunks) {
            take_in(scenery, &bytes);
            if start.elapsed().as_secs_f32() >= TAKE_IN_BUDGET {
                break;
            }
        }
    }
    let ask = |index: usize, generation: u32| {
        if let Some(builders) = builders {
            builders.tell(&ToWorker::Build {
                generation,
                revision,
                index: index as u32,
                detailed: options.detailed,
                crops: options.crops,
                trees: options.trees,
                ground: options.ground,
                foliage: options.foliage,
                eye,
                unload,
            });
        }
        Building {
            revision,
            state: BuildState::Asked,
        }
    };
    let distance = |index: usize| {
        let (lo, hi) = terrain.chunk_bounds(index);
        ((lo + hi) / 2.0).distance(eye)
    };

    for index in 0..scenery.loaded.len() {
        if scenery.loaded[index].is_some() && distance(index) > unload {
            // Despawning drops the last handles to the chunk's meshes, which frees them.
            for entity in scenery.loaded[index].take().unwrap() {
                commands.entity(entity).despawn();
            }
            placed.unload(index);
            plants.unload(index);
        }
    }
    // Builds the camera has left behind are dropped.
    scenery
        .building
        .retain(|&index, _| distance(index) <= unload);

    let near = |index: usize| {
        let (lo, hi) = terrain.chunk_bounds(index);
        eye.clamp(lo, hi).distance(eye) < NEAR_RING
    };
    // The near ring's first, then nearest first; chunks that aren't on the map have
    // nothing (nor, on a streamed map, those not here or waiting for others).
    // (The Worker says itself whether all a chunk's built with is known.)
    let ready = |waiting: &std::collections::HashSet<usize>, index: usize| {
        let ready = match &parts {
            Some(parts) => parts.ready(index),
            None => terrain.chunk_resident(index),
        };
        terrain.has_chunk(index) && ready && !waiting.contains(&index)
    };
    let mut wanted: Vec<(usize, bool, f32)> = terrain
        .chunks_near(eye, load)
        .filter(|&index| scenery.loaded[index].is_none() && ready(&scenery.waiting, index))
        .map(|index| (index, near(index), distance(index)))
        .filter(|&(_, _, d)| d < load)
        .collect();
    wanted.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.total_cmp(&b.2)));
    let start_time = Instant::now();
    if scenery.fill.is_none() && wanted.first().is_some_and(|&(_, near, _)| near) {
        scenery.fill = Some(Fill {
            at: eye,
            since: start_time,
            frames: 0,
            chunks: 0,
            worst: 0.0,
        });
    }
    let budget = if scenery.fill.is_some() {
        FILL_BUDGET
    } else {
        BUILD_BUDGET
    };
    scenery.outlines.retain(|index| distance(index) < unload);
    // A finished build's meshes made into assets as `room` (bytes) lasts, and spawned with
    // the last of them.
    let mut spawned = 0;
    let mut land = |scenery: &mut Scenery, index: usize, room: &mut usize| {
        let Some(building) = scenery.building.remove(&index) else {
            return;
        };
        let asked_at = building.revision;
        let mut landing = match building.state {
            BuildState::Asked => return,
            // Built with a chunk that isn't here: again once groups came (at once if they
            // came since it was asked for).
            BuildState::Done(built) if built.missed => {
                if asked_at == revision {
                    scenery.waiting.insert(index);
                }
                return;
            }
            BuildState::Done(mut built) => {
                scenery.outlines.merge(std::mem::take(&mut built.outlines));
                Landing::new(built)
            }
            BuildState::Landing(landing) => landing,
        };
        let _span = crate::profile_span!("chunk landing");
        if !landing.go_on(&mut meshes, room) {
            scenery.building.insert(
                index,
                Building {
                    revision: asked_at,
                    state: BuildState::Landing(landing),
                },
            );
            return;
        }
        let _span = crate::profile_span!("chunk spawned");
        let trees = landing.placed.take();
        // (Some 150 KB written straight into the GPU's buffer, beside what `room` is for.)
        if let Some(points) = landing.growth.take() {
            let detail = scenery.ground_detail;
            let assets = (&mut *meshes, placed.buffers());
            plants.plant(&mut commands, assets, terrain, detail, index, points);
        }
        let origin = landing.origin;
        let mut entities = spawn_chunk(&mut commands, scenery, &materials, index, landing);
        if let Some(trees) = trees {
            let style = scenery.trees;
            entities.extend(placed.spawn(&mut commands, &mut meshes, style, index, trees, origin));
        }
        scenery.loaded[index] = Some(entities);
        spawned += 1;
    };
    // The near ring's builds started together (natively side by side, before any other).
    // No frame waits for them (user's decision: a chunk not drawn for a few frames
    // rather than a long frame): they land when the builder hands them back.
    let near_ring: Vec<usize> = (wanted.iter())
        .take_while(|&&(_, near, _)| near)
        .map(|&(index, ..)| index)
        .collect();
    for &index in &near_ring {
        if !scenery.building.contains_key(&index) {
            let building = match &parts {
                Some(parts) => start(
                    parts,
                    index,
                    options,
                    scenery.outlines.around(terrain, index),
                ),
                None => ask(index, scenery.generation),
            };
            scenery.building.insert(index, building);
        }
    }
    // Then the others, nearest first, as many at a time as `remote_in_flight` (without a
    // builder: within the budget, at least one a frame).
    let mut started = 0;
    for &(index, _, _) in &wanted {
        if scenery.loaded[index].is_some() || scenery.building.contains_key(&index) {
            continue;
        }
        let Some(parts) = &parts else {
            if scenery.building.len() >= remote_in_flight() {
                break;
            }
            scenery
                .building
                .insert(index, ask(index, scenery.generation));
            continue;
        };
        if started > 0 && start_time.elapsed().as_secs_f32() > budget {
            break;
        }
        let outlines = scenery.outlines.around(terrain, index);
        let building = start(parts, index, options, outlines);
        scenery.building.insert(index, building);
        started += 1;
    }
    // The builder's finished ones land one after another, the one begun first, then the near
    // ring's, then the nearest, one spawned a frame at most: the others wait in `building`,
    // done, for the next frames. Without a builder all that were built in this frame.
    let mut done: Vec<(bool, bool, f32, usize)> = (scenery.building.iter())
        .filter(|(_, building)| building.is_done())
        .map(|(&index, building)| {
            let begun = matches!(building.state, BuildState::Landing(_));
            (!begun, !near(index), distance(index), index)
        })
        .collect();
    if scenery.remote {
        done.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)));
        let mut room = if scenery.fill.is_some() {
            FILL_UPLOAD
        } else {
            UPLOAD
        };
        if let Some(&(.., index)) = done.first() {
            land(scenery, index, &mut room);
        }
    } else {
        let mut room = usize::MAX;
        for (.., index) in done {
            land(scenery, index, &mut room);
        }
    }
    if let Some(fill) = &mut scenery.fill {
        fill.frames += 1;
        fill.chunks += spawned;
        fill.worst = fill.worst.max(start_time.elapsed().as_secs_f32());
        let missing = terrain.chunks_near(eye, load).any(|index| {
            scenery.loaded[index].is_none()
                && ready(&scenery.waiting, index)
                && distance(index) < load
        });
        if !missing {
            info!(
                "View at ({:.0}, {:.0}) filled: {} chunks in {} frames, {:.0} ms, the \
                 longest frame's {:.0} ms",
                fill.at.x,
                fill.at.y,
                fill.chunks,
                fill.frames,
                fill.since.elapsed().as_secs_f32() * 1000.0,
                fill.worst * 1000.0
            );
            scenery.fill = None;
        }
    }
}

/// The materials of a chunk's meshes that aren't the standard material.
struct Materials<'a> {
    water: Option<&'a Handle<crate::water::WaterMaterial>>,
    trees: Option<&'a Handle<crate::wind::SwayMaterial>>,
    crops: Option<&'a Handle<crate::crops::CropMaterial>>,
}

/// How chunks are built: with the detailed houses, with the crops' canopy (and the soil
/// under it).
#[derive(Clone, Copy)]
struct Options {
    detailed: bool,
    crops: bool,
    /// Which trees (`Trees::Simple`: a mesh, `Layer::Trees`; the others: `Built::placed`).
    trees: Trees,
    /// The ground in detail (`Terrain::detail_ground`).
    ground: bool,
    /// What grows on it (`Terrain::growth`).
    foliage: bool,
}

/// What a chunk's mesh is, for its material, shadows and range (in shots a component on
/// the mesh too, for `MESHES`).
#[derive(Component, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Layer {
    Ground,
    Roads,
    Paint,
    /// What casts shadows of the rest: bridges, closed fences and hedges from
    /// `fences::CASTS` up, the bulky things (`things::casts`: in the gardens, crosses, shelters …).
    Objects,
    /// What's too small, thin or low for its shadow to show and seen from afar (kerbs,
    /// glass, low closed fences, walls and hedges, guard rails, the track): no shadows.
    Small,
    /// What's too thin or small to see from afar (rails and metal fences, the small
    /// things in the gardens, lantern poles): no shadows, drawn within `FINE_RANGE`.
    Fine,
    Windows,
    /// Solar panels (solar parks' tables, on roofs): dark blue with a sheen, their own
    /// material; they cast shadows.
    Panels,
    SimpleHouses,
    /// They cast no shadows, nor do the simple ones beside them: `HouseCasters` does.
    DetailedHouses,
    /// The detailed houses' shells with their chimneys and dormers, drawn only into the
    /// shadow map (`SHADOW_LAYER`), at any distance.
    HouseCasters,
    Posts,
    Reflectors,
    Trees,
    Canopy,
    Water,
    /// What's written on the place-name signs (`things::signs`): their own material, which
    /// fades them far off; no shadows, drawn within `signs::LETTERS_RANGE`.
    Letters,
}

impl Layer {
    /// Every layer, in the order of their numbers (`as u8`).
    pub(crate) const ALL: [Layer; 17] = [
        Layer::Ground,
        Layer::Roads,
        Layer::Paint,
        Layer::Objects,
        Layer::Small,
        Layer::Fine,
        Layer::Windows,
        Layer::Panels,
        Layer::SimpleHouses,
        Layer::DetailedHouses,
        Layer::HouseCasters,
        Layer::Posts,
        Layer::Reflectors,
        Layer::Trees,
        Layer::Canopy,
        Layer::Water,
        Layer::Letters,
    ];
}

/// A chunk's meshes, built: those placed at its middle (`origin`) relative to it.
struct Built {
    origin: Vec3,
    meshes: Vec<(Layer, Mesh)>,
    /// Its trees and hedges where the GPU places them.
    placed: Option<Box<Placed>>,
    /// What grows on its ground (`Terrain::growth`), with the foliage where any does.
    growth: Option<Vec<u32>>,
    /// The crops' outlines it looked into (those it was given and those it made).
    outlines: Outlines,
    /// Whether it needed a chunk that isn't here (a streamed map's): then it may differ
    /// from the whole map's, and isn't spawned.
    missed: bool,
}

/// Builds chunk `index`'s meshes (on any thread), watching for chunks that aren't here.
fn build_chunk(parts: &Parts, index: usize, options: Options, outlines: Outlines) -> Built {
    let (mut built, missed) =
        crate::terrain::watch_missing(|| build_meshes(parts, index, options, outlines));
    built.missed = missed;
    // Small for the GPU (and the hand-over); the water's colours aren't colours.
    for (layer, mesh) in &mut built.meshes {
        if *layer != Layer::Water {
            arrays::pack(mesh);
        }
    }
    built
}

/// Builds chunk `index`'s meshes.
fn build_meshes(parts: &Parts, index: usize, options: Options, mut outlines: Outlines) -> Built {
    let _span = crate::profile_span!("chunk", index);
    let terrain = &parts.terrain;
    let ground_span = crate::profile_span!("chunk ground");
    let (mut ground, mut roads, mut objects, mut windows): (FlatMesh, _, _, _) = Default::default();
    let (mut paint, mut small, mut fine, mut panels) = Default::default();
    ground.marks_land = options.ground || options.foliage;
    let mut letters = FlatMesh::default();
    let (mut simple, mut detailed, mut casters): (HouseMesh, HouseMesh, HouseMesh) =
        Default::default();
    // Where crops are drawn, their fields are grass but for the soil under the crops,
    // following the canopy's outline.
    parts
        .roads
        .ground_mesh(terrain, index, options.crops, &mut ground);
    crate::terrain::edging::paint(terrain, index, &ground, &mut paint);
    if options.crops {
        crate::crops::soil(terrain, index, &mut outlines, &mut ground);
    }
    // (What grows is told by the ground in detail, whether it's drawn so or not.)
    let mut land = (options.foliage && !options.ground).then(|| {
        let mut land = ground.clone();
        land.take_paved(&mut FlatMesh::default());
        ground.unmark_land();
        land
    });
    terrain.wet_ground(&mut ground);
    terrain.edge_skirt(index, &mut ground);
    ground.take_paved(&mut roads);
    let mut detail =
        (options.ground).then(|| terrain.detail_ground(index, options.crops, &mut ground));
    drop(ground_span);
    let roads_span = crate::profile_span!("chunk roads");
    parts.roads.mesh_parts(
        terrain,
        index,
        &mut roads,
        &mut objects,
        Some(&mut small),
        Some((&parts.markings, &mut paint)),
    );
    drop(roads_span);
    let houses_span = crate::profile_span!("chunk houses");
    let mut houses = HouseMeshes {
        glass: &mut small,
        lit: &mut windows,
        simple: &mut simple,
        detailed: options.detailed.then_some(&mut detailed),
        caster: options.detailed.then_some(&mut casters),
        panels: &mut panels,
    };
    parts.buildings.mesh(terrain, index, &mut houses);
    parts.fences.yards(terrain, index, &mut houses);
    drop(houses_span);
    let objects_span = crate::profile_span!("chunk fences, things, lanterns, track");
    parts
        .fences
        .mesh(terrain, index, &mut objects, &mut small, &mut fine);
    // (The ready-made bushes: `placed` below.)
    let bushes = (options.trees != Trees::Simple).then_some(crate::terrain::format::thing::BUSH);
    parts.things.mesh_but(
        terrain,
        index,
        &mut ThingMeshes {
            casting: &mut objects,
            low: &mut small,
            fine: &mut fine,
            panels: &mut panels,
            letters: &mut letters,
        },
        options.detailed,
        bushes,
    );
    crate::things::sport::paint(terrain, index, &mut paint);
    parts.lanterns.mesh(terrain, index, &mut fine, &mut windows);
    parts.track.mesh(index, &mut small);
    drop(objects_span);
    let trees_span = crate::profile_span!("chunk trees, posts");
    let mut trees = TreeMesh::default();
    if options.trees == Trees::Simple {
        parts.forest.mesh(terrain, index, &mut trees);
    }
    let (mut posts, mut reflectors) = (FlatMesh::default(), FlatMesh::default());
    parts
        .delineators
        .mesh(terrain, index, &mut posts, &mut reflectors);
    drop(trees_span);
    let canopy_span = crate::profile_span!("chunk canopy, water");
    let mut canopy = crate::crops::CropMesh::default();
    if options.crops {
        crate::crops::canopy_kept(terrain, index, &mut outlines, &mut canopy);
    }
    let mut surface = crate::terrain::WaterMesh::default();
    terrain.water_mesh(index, &mut surface);
    drop(canopy_span);
    let growth = options.foliage.then(|| {
        let own = (land.as_mut()).map(|land| terrain.detail_ground(index, options.crops, land));
        let mesh = land.as_ref().unwrap_or(&ground);
        let uvs = own.as_ref().or(detail.as_ref())?;
        let houses = terrain.grown_round(parts.buildings.near(terrain, index));
        let mut closed = houses.chain(parts.things.floors(terrain, index));
        terrain.growth(index, mesh, uvs, &surface, &mut closed)
    });

    let _meshes_span = crate::profile_span!("chunk meshes");
    // Meshes with a range are placed at the chunk's middle, as a range is measured to the
    // entity's origin; so is the water's.
    let (lo, hi) = terrain.chunk_bounds(index);
    let middle = (lo + hi) / 2.0;
    let origin = Vec3::new(middle.x, terrain.sample(middle.x, middle.y).0, middle.y);
    let placed = Placed::new(
        options.trees,
        || (parts.forest.trees(terrain, index)).chain(parts.things.bushes(terrain, index)),
        || parts.fences.hedges(terrain, index),
        origin,
    );
    let mut meshes = Vec::new();
    for (layer, mesh) in [
        (Layer::Ground, ground),
        (Layer::Roads, roads),
        (Layer::Paint, paint),
        (Layer::Objects, objects),
        (Layer::Small, small),
        (Layer::Fine, fine),
        (Layer::Panels, panels),
        (Layer::Windows, windows),
        (Layer::HouseCasters, casters.into_flat()),
        (Layer::Posts, posts),
        (Layer::Reflectors, reflectors),
        (Layer::Letters, letters),
    ] {
        if mesh.is_empty() {
            continue;
        }
        let placed = matches!(
            layer,
            Layer::Fine | Layer::HouseCasters | Layer::Posts | Layer::Reflectors | Layer::Letters
        );
        let mesh = if placed {
            mesh.build_around(origin)
        } else {
            mesh.build()
        };
        let mesh = match detail.take_if(|_| layer == Layer::Ground) {
            Some(uvs) => mesh.with_inserted_attribute(
                crate::buildings::PACKED_UV_0,
                VertexAttributeValues::Snorm16x2(uvs),
            ),
            None => mesh,
        };
        meshes.push((layer, mesh));
    }
    for (layer, mesh) in [
        (Layer::SimpleHouses, simple),
        (Layer::DetailedHouses, detailed),
    ] {
        if !mesh.is_empty() {
            meshes.push((layer, mesh.build_surfaces(origin)));
        }
    }
    if !trees.is_empty() {
        meshes.push((Layer::Trees, trees.build()));
    }
    if !canopy.is_empty() {
        meshes.push((Layer::Canopy, canopy.build()));
    }
    if !surface.is_empty() {
        meshes.push((Layer::Water, surface.build_around(origin)));
    }
    Built {
        origin,
        meshes,
        placed: placed.map(Box::new),
        growth: growth.flatten(),
        outlines,
        missed: false,
    }
}

/// What of `mesh` is uploaded (bytes): its vertices and indices.
fn bytes(mesh: &Mesh) -> usize {
    mesh.get_vertex_buffer_size() + mesh.get_index_buffer_bytes().map_or(0, <[u8]>::len)
}

/// Spawns a built chunk's meshes (assets by now), its entities.
fn spawn_chunk(
    commands: &mut Commands,
    scenery: &Scenery,
    materials: &Materials,
    index: usize,
    landing: Landing,
) -> Vec<Entity> {
    // What casts shadows: see "Shadows" in the `visuals` skill. Ground and roads don't
    // (on gentle real terrain self-shadowing is barely visible, and skipping it keeps the
    // big meshes out of the shadow pass); they still receive shadows from houses, trees
    // and cars. Detailed houses near the camera, simple ones beyond (`house_ranges`);
    // without the detailed ones the simple are everywhere.
    let (near, far) = house_ranges(scenery.crossfade);
    let detailed = scenery.detail == Detail::Detailed;
    let posts_range = VisibilityRange::abrupt(0.0, crate::delineators::RANGE);
    let fine_range = VisibilityRange::abrupt(0.0, FINE_RANGE);
    let letters_range = VisibilityRange::abrupt(0.0, signs::LETTERS_RANGE);
    let origin = landing.origin;
    // Its global transform too: spawned after this frame's propagation.
    let placed = (
        Transform::from_translation(origin),
        GlobalTransform::from_translation(origin),
    );
    let mut entities = Vec::new();
    for (layer, mesh) in landing.assets {
        let mesh = Mesh3d(mesh);
        let standard = |material: &Handle<StandardMaterial>| MeshMaterial3d(material.clone());
        let entity = match layer {
            // With a layer of the villages' ground: its slot in the tag (`ground::assign`).
            Layer::Ground => {
                let material = MeshMaterial3d(scenery.ground_material.clone());
                let mut ground = commands.spawn((mesh, material, NotShadowCaster));
                if scenery.terrain.has_village_layer(index) {
                    ground.insert((ground::VillageGround(index), MeshTag::new(0)));
                }
                ground
            }
            Layer::Roads => commands.spawn((
                mesh,
                MeshMaterial3d(scenery.road_material.clone()),
                NotShadowCaster,
            )),
            Layer::Paint => commands.spawn((
                mesh,
                MeshMaterial3d(scenery.paint_material.clone()),
                NotShadowCaster,
            )),
            Layer::Objects => commands.spawn((mesh, standard(&scenery.object_material))),
            Layer::Small => {
                commands.spawn((mesh, standard(&scenery.object_material), NotShadowCaster))
            }
            // Not in the mirrors (`mirrors::MAIN_ONLY`).
            Layer::Fine => commands.spawn((
                mesh,
                standard(&scenery.object_material),
                placed,
                fine_range.clone(),
                NotShadowCaster,
                RenderLayers::layer(crate::mirrors::MAIN_ONLY),
            )),
            Layer::Windows => {
                commands.spawn((mesh, standard(&scenery.window_material), NotShadowCaster))
            }
            Layer::Panels => commands.spawn((mesh, standard(&scenery.panel_material))),
            Layer::SimpleHouses if detailed => commands.spawn((
                mesh,
                MeshMaterial3d(scenery.house_material.clone()),
                placed,
                far.clone(),
                NotShadowCaster,
            )),
            Layer::SimpleHouses => {
                commands.spawn((mesh, MeshMaterial3d(scenery.house_material.clone()), placed))
            }
            Layer::DetailedHouses => commands.spawn((
                mesh,
                MeshMaterial3d(scenery.house_material.clone()),
                placed,
                near.clone(),
                NotShadowCaster,
            )),
            Layer::HouseCasters => commands.spawn((
                mesh,
                standard(&scenery.object_material),
                placed,
                RenderLayers::layer(SHADOW_LAYER),
            )),
            Layer::Posts => commands.spawn((
                mesh,
                standard(&scenery.object_material),
                placed,
                posts_range.clone(),
                NotShadowCaster,
            )),
            Layer::Reflectors => commands.spawn((
                mesh,
                standard(&scenery.reflector_material),
                placed,
                posts_range.clone(),
                NotShadowCaster,
            )),
            // (Not in the mirrors.)
            Layer::Letters => commands.spawn((
                mesh,
                MeshMaterial3d(scenery.letters_material.clone()),
                placed,
                letters_range.clone(),
                NotShadowCaster,
                RenderLayers::layer(crate::mirrors::MAIN_ONLY),
            )),
            // The trees, swaying in the wind (their own material; their shadows sway too).
            Layer::Trees => match materials.trees {
                Some(material) => commands.spawn((mesh, MeshMaterial3d(material.clone()))),
                None => continue,
            },
            // The crops' canopy, waving in the wind; it casts no shadows (its own would
            // flicker with the waves and darken the fields), but it receives them.
            // (Not in the mirrors.)
            Layer::Canopy => match materials.crops {
                Some(material) => commands.spawn((
                    mesh,
                    MeshMaterial3d(material.clone()),
                    NotShadowCaster,
                    RenderLayers::layer(crate::mirrors::MAIN_ONLY),
                )),
                None => continue,
            },
            // The water's surface: blended, drawn before everything else that is
            // (`water::DRAWN_FIRST`).
            Layer::Water => match materials.water {
                Some(material) => commands.spawn((
                    mesh,
                    MeshMaterial3d(material.clone()),
                    placed,
                    NotShadowCaster,
                )),
                None => continue,
            },
        };
        let entity = entity.id();
        // (For the shots' counts of what's seen, `MESHES`.)
        #[cfg(feature = "shot")]
        commands.entity(entity).insert(layer);
        entities.push(entity);
    }
    entities
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chunk built from a streamed map (its group and those round it here: see
    /// `terrain::stream`) is the one built from the whole map, mesh for mesh, to the bit:
    /// all the chunks of every 40th group of Gerach (some 350 chunks of every kind:
    /// villages, forest, fields, the motorway, the map's edge).
    #[test]
    fn a_streamed_chunk_is_built_as_from_the_whole_map() {
        use crate::terrain::stream::tests::{gerach, streamed};
        let (whole, _) = gerach();
        let whole_parts = Parts::new(whole);
        let options = Options {
            detailed: true,
            crops: true,
            trees: Trees::Simple,
            ground: false,
            foliage: false,
        };
        let mut checked = 0;
        for g in whole.groups().into_iter().step_by(40) {
            let part = streamed(|h| h.x.abs_diff(g.x) <= 1 && h.y.abs_diff(g.y) <= 1);
            let parts = Parts::new(&part);
            for index in whole.group_chunks(g) {
                let a = build_chunk(&whole_parts, index, options, Default::default());
                let b = build_chunk(&parts, index, options, Default::default());
                same(&a, &b, index);
                checked += 1;
            }
        }
        assert!(checked > 300, "{checked} chunks");
    }

    /// Whether two builds of chunk `index` are the same, mesh for mesh, to the bit.
    pub(super) fn same(a: &Built, b: &Built, index: usize) {
        assert_eq!(
            a.origin.to_array().map(f32::to_bits),
            b.origin.to_array().map(f32::to_bits)
        );
        assert_eq!(a.meshes.len(), b.meshes.len(), "chunk {index}'s meshes");
        for ((la, ma), (lb, mb)) in a.meshes.iter().zip(&b.meshes) {
            assert_eq!(la, lb, "chunk {index}");
            let attributes = |m: &Mesh| {
                (m.attributes())
                    .map(|(id, values)| (id.id, values.get_bytes().to_vec()))
                    .collect::<Vec<_>>()
            };
            assert!(attributes(ma) == attributes(mb), "chunk {index}'s {la:?}");
            assert_eq!(ma.indices(), mb.indices(), "chunk {index}'s {la:?}");
        }
    }

    /// Without the ground's detail a chunk's ground is made as it is without the setting at all
    /// (no UV: `ground.wesl` compiles nothing of the detail in), byte for byte what the ground
    /// is made of; with it only the ground's mesh changes: four bytes a vertex more.
    #[test]
    fn without_the_grounds_detail_the_ground_is_as_ever() {
        use crate::buildings::PACKED_UV_0;
        let (whole, _) = crate::terrain::stream::tests::gerach();
        let parts = Parts::new(whole);
        let options = Options {
            detailed: false,
            crops: true,
            trees: Trees::Simple,
            ground: false,
            foliage: false,
        };
        let on = Options {
            ground: true,
            foliage: false,
            ..options
        };
        let mut checked = 0;
        for index in (0..whole.chunk_count()).step_by(97) {
            if !whole.has_chunk(index) {
                continue;
            }
            let mut ground = FlatMesh::default();
            (parts.roads).ground_mesh(whole, index, true, &mut ground);
            crate::crops::soil(whole, index, &mut Outlines::default(), &mut ground);
            whole.wet_ground(&mut ground);
            whole.edge_skirt(index, &mut ground);
            ground.take_paved(&mut FlatMesh::default());
            let mut ever = ground.build();
            arrays::pack(&mut ever);
            let off = build_chunk(&parts, index, options, Default::default());
            let on = build_chunk(&parts, index, on, Default::default());
            assert_eq!(off.meshes.len(), on.meshes.len());
            let bytes_of = |m: &Mesh| {
                (m.attributes())
                    .map(|(id, values)| (id.id, values.get_bytes().to_vec()))
                    .collect::<Vec<_>>()
            };
            for ((layer, a), (_, b)) in off.meshes.iter().zip(&on.meshes) {
                if *layer != Layer::Ground {
                    assert!(bytes_of(a) == bytes_of(b), "chunk {index}'s {layer:?}");
                    continue;
                }
                assert!(bytes_of(a) == bytes_of(&ever), "chunk {index}'s ground");
                assert!(b.attribute(PACKED_UV_0).is_some());
                assert_eq!(b.count_vertices(), a.count_vertices());
                assert_eq!(b.get_vertex_size(), a.get_vertex_size() + 4);
                checked += 1;
            }
        }
        assert!(checked > 100, "{checked}");
    }

    /// What the ground's detail costs a chunk's build: the whole build without and with it, of
    /// the 40 chunks that take longest and of the average. Run alone:
    /// `cargo test --profile release-dev ground_detail_costs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn ground_detail_costs() {
        let (terrain, _) = crate::terrain::stream::tests::gerach();
        let parts = Parts::new(terrain);
        let mut times: Vec<[f32; 2]> = Vec::new();
        for index in (0..terrain.chunk_count())
            .filter(|&i| terrain.has_chunk(i))
            .step_by(6)
        {
            let mut best = [f32::MAX; 2];
            for _ in 0..3 {
                for (k, best) in best.iter_mut().enumerate() {
                    let options = Options {
                        detailed: true,
                        crops: true,
                        trees: Trees::Leafy,
                        ground: k == 1,
                        foliage: false,
                    };
                    let start = std::time::Instant::now();
                    std::hint::black_box(build_chunk(&parts, index, options, Default::default()));
                    *best = best.min(start.elapsed().as_secs_f32() * 1000.0);
                }
            }
            times.push(best);
        }
        // (By both, or the chunks a hiccup slowed without it would be among the fullest.)
        times.sort_by(|a, b| (b[0] + b[1]).total_cmp(&(a[0] + a[1])));
        for (name, times) in [("the 40 fullest", &times[..40]), ("all", &times[..])] {
            let mean = |k: usize| times.iter().map(|t| t[k]).sum::<f32>() / times.len() as f32;
            let (off, on) = (mean(0), mean(1));
            println!(
                "{name} of {} chunks: {off:.3} ms without, {on:.3} ms with ({:+.1} %)",
                times.len(),
                (on / off - 1.0) * 100.0
            );
        }
    }

    /// With only its own group here (none round it), a chunk is built only if all it's
    /// built with is here: one the scenery takes (`Parts::ready`, and its build not
    /// `missed`) is the whole map's to the bit; the others (all but a group's middle
    /// chunks: a build looks a chunk round) wait for the groups round them, and with
    /// those here every one is taken.
    #[test]
    fn a_streamed_chunk_is_built_only_with_all_it_needs_here() {
        use crate::terrain::stream::tests::{gerach, streamed};
        let (whole, _) = gerach();
        let whole_parts = Parts::new(whole);
        let options = Options {
            detailed: true,
            crops: true,
            trees: Trees::Simple,
            ground: true,
            foliage: false,
        };
        let (mut built, mut unsure, mut missed) = (0, 0, 0);
        for g in whole.groups().into_iter().step_by(50) {
            let part = streamed(|h| h == g);
            let parts = Parts::new(&part);
            let round = streamed(|h| h.x.abs_diff(g.x) <= 1 && h.y.abs_diff(g.y) <= 1);
            let round = Parts::new(&round);
            for index in whole.group_chunks(g) {
                assert!(round.ready(index), "chunk {index} with the groups round it");
                let c = build_chunk(&round, index, options, Default::default());
                assert!(!c.missed, "chunk {index} with the groups round it");
                if !parts.ready(index) {
                    unsure += 1;
                    continue;
                }
                let b = build_chunk(&parts, index, options, Default::default());
                if b.missed {
                    missed += 1;
                    continue;
                }
                let a = build_chunk(&whole_parts, index, options, Default::default());
                assert!(!a.missed);
                same(&a, &b, index);
                built += 1;
            }
        }
        println!("{built} chunks built, {missed} needed others, {unsure} unsure");
        assert!(built > 0 && missed > 100, "{built} built, {missed} missed");
    }

    /// A streamed map's chunks come with their groups and go with them: groups round the
    /// camera added (`stream::change_groups`) fill the view but for the chunks at the
    /// ring's edge that need groups beyond it (waiting); evicted, their chunks go; back,
    /// they come again, those waiting too once the groups round them are here.
    #[test]
    fn a_streamed_maps_chunks_come_and_go_with_its_groups() {
        use crate::terrain::stream::{change_groups, tests::gerach};
        let (whole, split) = gerach();
        let files: std::collections::HashMap<UVec2, &[u8]> = (split.groups.iter())
            .map(|(g, f)| (*g, f.as_slice()))
            .collect();
        let (mut app, camera) = streaming_on(Terrain::from_layer(&split.layer).unwrap());
        tell(&app, &worker::ToWorker::Layer(split.layer.clone()));
        let eye = Vec2::new(11000.0, -8900.0);
        *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
            GlobalTransform::from_translation(Vec3::new(eye.x, 0.0, eye.y));
        let (load, _) = ViewDistance::Far.reach();
        // Sets the groups here to those within `radius` of the camera, the builder's too.
        let ring = |app: &mut App, radius: f32| {
            let want = whole.groups_near(eye, radius);
            let here = app.world().resource::<Terrain>().groups_here();
            let add: Vec<&[u8]> = (want.iter())
                .filter(|g| !here.contains(g))
                .map(|g| files[g])
                .collect();
            let evict: Vec<UVec2> = here.into_iter().filter(|g| !want.contains(g)).collect();
            change_groups(app.world_mut(), &add, &evict).unwrap();
            let revision = app.world().resource::<Terrain>().revision();
            tell(
                app,
                &worker::ToWorker::Groups {
                    revision,
                    files: add.iter().map(|f| f.to_vec()).collect(),
                    evict,
                },
            );
        };
        // Runs until no build is left, then what's loaded: every loaded chunk here.
        let settle = |app: &mut App| {
            let start = std::time::Instant::now();
            loop {
                app.update();
                let scenery = app.world().resource::<Scenery>();
                if scenery.building.is_empty() && scenery.fill.is_none() {
                    break;
                }
                assert!(start.elapsed().as_secs() < 60, "the view never filled");
            }
            let scenery = app.world().resource::<Scenery>();
            let terrain = app.world().resource::<Terrain>();
            let loaded: Vec<usize> = (0..scenery.loaded.len())
                .filter(|&i| scenery.loaded[i].is_some())
                .collect();
            assert!(loaded.iter().all(|&i| terrain.chunk_resident(i)));
            loaded
        };
        let distance = |index: usize| {
            let (lo, hi) = whole.chunk_bounds(index);
            ((lo + hi) / 2.0).distance(eye)
        };
        ring(&mut app, load + 300.0);
        let all = settle(&mut app);
        // Every chunk within the view well inside the ring is built.
        let inner: Vec<usize> = (0..whole.chunk_count())
            .filter(|&i| whole.has_chunk(i) && distance(i) < load)
            .collect();
        assert!(
            inner.iter().all(|i| all.contains(i)),
            "a chunk in view missing"
        );
        // A smaller ring: the chunks beyond go, those near stay.
        ring(&mut app, 150.0);
        let near = settle(&mut app);
        assert!(near.len() < all.len() && near.iter().all(|i| all.contains(i)));
        let terrain = app.world().resource::<Terrain>();
        assert!((0..whole.chunk_count()).any(|i| terrain.chunk_resident(i) && !near.contains(&i)));
        // Back: all of them again.
        ring(&mut app, load + 300.0);
        assert_eq!(settle(&mut app), all);
        let mut meshes = app.world_mut().query_filtered::<Entity, With<Mesh3d>>();
        let alive = meshes.iter(app.world()).count();
        let scenery = app.world().resource::<Scenery>();
        assert_eq!(alive, scenery.loaded.iter().flatten().flatten().count());
    }

    /// What a streamed map's groups coming and going costs the game (natively; the web's
    /// about twice): with the groups round a spot here (about 256 chunks), one more
    /// added, each consumer's update, and what the scenery's parts hold. Run alone:
    /// `cargo test --profile release-dev stream_update_costs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn stream_update_costs() {
        use crate::terrain::memory::{line, measure};
        use crate::terrain::stream::tests::gerach;
        let (whole, split) = gerach();
        let spawn = whole.road_spawns(&crate::terrain::Spawn::DEFAULT, 1, 0.0)[0].0;
        let chunks = |near: &[UVec2]| {
            near.iter()
                .map(|&g| whole.group_chunks(g).len())
                .sum::<usize>()
        };
        let radius = (1..)
            .map(|k| k as f32 * 25.0)
            .find(|&r| chunks(&whole.groups_near(spawn, r)) >= 256)
            .unwrap();
        let near = whole.groups_near(spawn, radius);
        let files: Vec<&[u8]> = (split.groups.iter())
            .filter(|(g, _)| near.contains(g))
            .map(|(_, f)| f.as_slice())
            .collect();
        let mut part = Terrain::from_layer(&split.layer).unwrap();
        part.add_groups(&files).unwrap();
        let before = part.clone();
        println!("{} groups, {} chunks here", near.len(), chunks(&near));
        let (parts, took) = measure(|| Parts::new(&part));
        line("scenery's Parts::new (streamed)", &took);
        let one = (split.groups.iter())
            .find(|(g, _)| {
                !near.contains(g) && whole.groups_near(spawn, radius + 400.0).contains(g)
            })
            .map(|(_, f)| f.as_slice())
            .unwrap();
        let (_, took) = measure(|| part.add_group(one).unwrap());
        line("per group: Terrain::add_group", &took);
        let (_, took) = measure(|| Parts::again(Some(&parts), &part));
        line("per group: Parts::again", &took);
        macro_rules! part {
            ($name:literal, $make:expr) => {
                let (_, took) = measure(|| $make);
                line(concat!("  ", $name), &took);
            };
        }
        part!("the terrain's clone", part.clone());
        part!(
            "RoadRibbons (the runs by chunk kept)",
            RoadRibbons::again(Some(&parts.roads), &part)
        );
        part!("Buildings", Buildings::new(&part));
        part!("Fences", Fences::new(&part));
        part!("Things", crate::things::Things::new(&part));
        part!("Lanterns", crate::lanterns::Lanterns::new(&part));
        part!("Track", crate::rail::track::Track::new(&part));
        part!("Forest", Forest::new(&part));
        let junctions = crate::delineators::junctions(&part);
        part!(
            "Delineators (the junctions kept)",
            Delineators::with(&part, &junctions)
        );
        let catalogue = crate::catalogue::builtin();
        let spots = &part.overview().unwrap().spots;
        let (cars, took) = measure(|| crate::traffic::parked::cars(&part, spots, &catalogue));
        line(
            &format!("per group: the parked cars ({} here)", cars.len()),
            &took,
        );
        let solids: Vec<_> = cars.iter().map(|c| c.solid).collect();
        let (_, took) = measure(|| part.obstacles.with_parked(solids));
        line("per group: their grid", &took);
        let (_, took) = measure(|| part.edge_barricades());
        line("per group: the edge barricades", &took);
        let (_, took) = measure(|| crate::rail::Railway::new(&part));
        line("per group: the railway", &took);
        // The consumers as the game runs them, following the groups: everything at once on
        // the groups here (what each did on every batch before it followed them), then the
        // group coming.
        let consumer = |name: &str, mut app: App| {
            app.insert_resource(Terrain::empty()).update();
            app.insert_resource(before.clone());
            let start = std::time::Instant::now();
            app.update();
            let all = start.elapsed().as_secs_f32() * 1000.0;
            (app.world_mut().resource_mut::<Terrain>())
                .add_group(one)
                .unwrap();
            let start = std::time::Instant::now();
            app.update();
            let coming = start.elapsed().as_secs_f32() * 1000.0;
            let start = std::time::Instant::now();
            app.update();
            let idle = start.elapsed().as_secs_f32() * 1000.0;
            println!(
                "{name}: all at once {all:.3} ms, a group coming {coming:.3} ms (a frame \
                 without {idle:.3})"
            );
        };
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .add_plugins(crate::terrain::edge::EdgePlugin);
        consumer("the edge barricades drawn", app);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(crate::catalogue::Current(catalogue.clone()))
            .init_resource::<crate::traffic::FactoryLooks>()
            .add_plugins((
                crate::traffic::parked::ParkedPlugin,
                crate::traffic::parked::ShowParkedPlugin,
            ));
        app.world_mut().spawn((
            Camera3d::default(),
            GlobalTransform::from_translation(Vec3::new(spawn.x, 0.0, spawn.y)),
        ));
        consumer("the parked cars, their grid and those drawn", app);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, crate::rail::RailPlugin));
        consumer("the level crossings", app);
    }

    /// Where a Worker builds the chunks (here a `worker::Builder` on this thread in its
    /// place, told the map as the game tells it, every message written and read): the
    /// chunks of a streamed map come and go with its groups, and every chunk spawned is
    /// the whole map's, mesh for mesh, entity for entity, to the bit (the graphics changed
    /// half-way: all built again, with the other houses).
    #[test]
    fn a_streamed_maps_chunks_from_the_worker_are_the_whole_maps() {
        streamed_chunks_are_the_whole_maps(Some(Builders::in_place()));
    }

    /// The same with the native builder (its thread, building a few side by side).
    #[test]
    fn a_streamed_maps_chunks_from_the_builders_thread_are_the_whole_maps() {
        streamed_chunks_are_the_whole_maps(None);
    }

    fn streamed_chunks_are_the_whole_maps(builders: Option<Builders>) {
        use crate::terrain::stream::{change_groups, tests::gerach};
        use worker::ToWorker;
        let (whole, split) = gerach();
        let files: std::collections::HashMap<UVec2, &[u8]> = (split.groups.iter())
            .map(|(g, f)| (*g, f.as_slice()))
            .collect();
        let (mut app, camera) =
            streaming_with(Terrain::from_layer(&split.layer).unwrap(), builders);
        let builders = app.world().resource::<Builders>().clone();
        builders.tell(&ToWorker::Layer(split.layer.clone()));
        let eye = Vec2::new(11000.0, -8900.0);
        *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
            GlobalTransform::from_translation(Vec3::new(eye.x, 0.0, eye.y));
        // Sets the groups here to those within `radius` of the camera, the Worker's too.
        let ring = |app: &mut App, radius: f32| {
            let want = whole.groups_near(eye, radius);
            let here = app.world().resource::<Terrain>().groups_here();
            let add: Vec<&[u8]> = (want.iter())
                .filter(|g| !here.contains(g))
                .map(|g| files[g])
                .collect();
            let evict: Vec<UVec2> = here.into_iter().filter(|g| !want.contains(g)).collect();
            change_groups(app.world_mut(), &add, &evict).unwrap();
            let revision = app.world().resource::<Terrain>().revision();
            builders.tell(&ToWorker::Groups {
                revision,
                files: add.iter().map(|f| f.to_vec()).collect(),
                evict,
            });
        };
        let settle = |app: &mut App| {
            let start = std::time::Instant::now();
            loop {
                app.update();
                let scenery = app.world().resource::<Scenery>();
                if scenery.building.is_empty() && scenery.fill.is_none() {
                    break;
                }
                assert!(start.elapsed().as_secs() < 120, "the view never filled");
            }
        };
        // Every chunk loaded is the whole map's.
        let check = |app: &mut App, detailed: bool| {
            let options = Options {
                detailed,
                crops: true,
                trees: Trees::Simple,
                ground: true,
                foliage: false,
            };
            let whole_parts = Parts::new(whole);
            let world = app.world();
            let scenery = world.resource::<Scenery>();
            assert!(
                scenery.parts.is_none(),
                "parts kept where the builder builds"
            );
            let assets = world.resource::<Assets<Mesh>>();
            let mut checked = 0;
            for (index, entities) in scenery.loaded.iter().enumerate() {
                let Some(entities) = entities else { continue };
                assert!(world.resource::<Terrain>().chunk_resident(index));
                let built = build_chunk(&whole_parts, index, options, Default::default());
                assert_eq!(entities.len(), built.meshes.len(), "chunk {index}'s meshes");
                let meshes = entities.iter().map(|&e| {
                    let mesh = world.get::<Mesh3d>(e).expect("a mesh");
                    (
                        world.get::<Transform>(e).copied(),
                        assets.get(&mesh.0).unwrap().clone(),
                    )
                });
                let spawned = Built {
                    origin: built.origin,
                    meshes: (built.meshes.iter().zip(meshes))
                        .map(|((layer, _), (place, mesh))| {
                            // (As `spawn_chunk` places them.)
                            let placed = matches!(
                                layer,
                                Layer::Fine
                                    | Layer::SimpleHouses
                                    | Layer::DetailedHouses
                                    | Layer::HouseCasters
                                    | Layer::Posts
                                    | Layer::Reflectors
                                    | Layer::Water
                            );
                            let at = if placed { built.origin } else { Vec3::ZERO };
                            let place = place.expect("a place");
                            assert_eq!(place.translation, at, "chunk {index}'s {layer:?}");
                            (*layer, mesh)
                        })
                        .collect(),
                    placed: None,
                    growth: None,
                    outlines: Default::default(),
                    missed: false,
                };
                same(&built, &spawned, index);
                checked += 1;
            }
            checked
        };
        let (load, _) = ViewDistance::Far.reach();
        ring(&mut app, load + 300.0);
        settle(&mut app);
        let all = check(&mut app, true);
        assert!(all > 50, "{all} chunks");
        // A smaller ring and back: as many again.
        ring(&mut app, 150.0);
        settle(&mut app);
        assert!(check(&mut app, true) < all);
        ring(&mut app, load + 300.0);
        settle(&mut app);
        assert_eq!(check(&mut app, true), all);
        // The simple houses only: all again.
        app.world_mut().insert_resource(Graphics {
            buildings: Detail::Simple,
            view: ViewDistance::Far,
            ..Graphics::default()
        });
        settle(&mut app);
        assert_eq!(check(&mut app, false), all);
    }

    /// What the web's Worker holds (natively, a `worker::Builder`; wasm32 within a few %):
    /// the map's layer (drawn from only) with its parts, then the groups within the load
    /// ring of the spawn and their parts again, each step's heap held and peak; and a
    /// chunk's build there. Run alone: `cargo test --profile release-dev worker_memory --
    /// --ignored --nocapture`.
    #[test]
    #[ignore]
    fn worker_memory() {
        use crate::terrain::memory::{line, measure};
        use crate::terrain::stream::tests::gerach;
        use worker::{Builder, ToWorker};
        let (whole, split) = gerach();
        let spawn = whole.road_spawns(&crate::terrain::Spawn::DEFAULT, 1, 0.0)[0].0;
        let near = whole.groups_near(spawn, crate::net::map_stream::LOAD);
        let files: Vec<Vec<u8>> = (split.groups.iter())
            .filter(|(g, _)| near.contains(g))
            .map(|(_, f)| f.clone())
            .collect();
        let mut builder = Builder::default();
        let (_, took) = measure(|| {
            builder
                .take(&ToWorker::Layer(split.layer.clone()).write())
                .unwrap();
            builder.work();
        });
        line("the Worker: the layer and its parts", &took);
        let groups = ToWorker::Groups {
            revision: 1,
            files,
            evict: Vec::new(),
        };
        let (_, took) = measure(|| {
            builder.take(&groups.write()).unwrap();
            builder.work();
        });
        line(&format!("  and {} groups, their parts", near.len()), &took);
        let chunk = whole.group_chunks(whole.groups_near(spawn, 0.0)[0])[5];
        let build = ToWorker::Build {
            generation: 0,
            revision: 1,
            index: chunk as u32,
            detailed: true,
            crops: true,
            trees: Trees::Simple,
            ground: false,
            foliage: false,
            eye: spawn,
            unload: 600.0,
        };
        let (reply, took) = measure(|| {
            builder.take(&build.write()).unwrap();
            builder.work().unwrap().write()
        });
        line(
            &format!("  a chunk built ({} KB handed back)", reply.len() / 1000),
            &took,
        );
    }

    #[test]
    fn houses_switch_in_the_middle_of_the_range_without_a_crossfade() {
        let (near, far) = house_ranges(false);
        // Abrupt ranges never read the ranges buffer in the shader (WebGL 2).
        assert!(near.is_abrupt() && far.is_abrupt());
        let middle = (DETAILED_RANGE.start + DETAILED_RANGE.end) / 2.0;
        for distance in [0.0, 50.0, DETAILED_RANGE.start, middle - 0.01] {
            assert!(near.is_visible_at_all(distance) && far.is_culled(distance));
        }
        for distance in [middle, DETAILED_RANGE.end, 1000.0, 1e9] {
            assert!(near.is_culled(distance) && far.is_visible_at_all(distance));
        }
    }

    #[test]
    fn houses_crossfade_over_the_range_where_it_can_be_drawn() {
        let (near, far) = house_ranges(true);
        assert!(!near.is_abrupt() && !far.is_abrupt());
        let middle = (DETAILED_RANGE.start + DETAILED_RANGE.end) / 2.0;
        assert!(near.is_visible_at_all(middle) && far.is_visible_at_all(middle));
        assert!(far.is_culled(DETAILED_RANGE.start - 1.0));
        assert!(near.is_culled(DETAILED_RANGE.end));
    }

    /// Tells `app`'s builder `message` (as `net::map_stream` does in the game).
    fn tell(app: &App, message: &worker::ToWorker) {
        app.world().resource::<Builders>().tell(message);
    }

    /// An app streaming Gerach's chunks round its camera (returned), which starts off the
    /// map (the map's setup).
    fn streaming() -> (App, Entity) {
        streaming_on(Terrain::baked())
    }

    /// An app streaming `terrain`'s chunks round its camera (as `streaming`).
    fn streaming_on(terrain: Terrain) -> (App, Entity) {
        streaming_with(terrain, None)
    }

    /// The same, the chunks built by `builders` if given (as by the web's Worker), else
    /// by the builder's thread (as natively).
    fn streaming_with(terrain: Terrain, builders: Option<Builders>) -> (App, Entity) {
        let mut app = App::new();
        #[cfg(not(target_arch = "wasm32"))]
        let thread = worker::native::start;
        // (The web's tests have no threads: one on this one.)
        #[cfg(target_arch = "wasm32")]
        let thread = || Builders::in_place();
        app.insert_resource(builders.unwrap_or_else(thread));
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<ground::GroundMaterial>()
            .init_asset::<RoadMaterial>()
            .init_asset::<HouseMaterial>()
            .init_asset::<signs::LettersMaterial>()
            .add_message::<Reload>()
            .insert_resource(terrain)
            .insert_resource(crate::water::Water(Handle::default()))
            .insert_resource(crate::wind::TreeMaterial(Handle::default()))
            .insert_resource(crate::crops::CropMaterialHandle(Handle::default()))
            .add_systems(Startup, setup)
            .add_systems(PostUpdate, (reload, stream).chain());
        let far_off = GlobalTransform::from_translation(Vec3::splat(1e6));
        let camera = app.world_mut().spawn((Camera3d::default(), far_off)).id();
        app.update();
        (app, camera)
    }

    /// The houses are told how wet it is with the roads, and only when that's told anew: a
    /// material written makes bevy prepare every house again.
    #[test]
    fn the_houses_are_told_the_wet_when_the_roads_are() {
        use crate::weather::wet::Told;
        let (mut app, _) = streaming_on(Terrain::flat());
        app.insert_resource(Told::default())
            .add_systems(PreUpdate, wet);
        let written = |app: &mut App| {
            app.update();
            let mut events = app
                .world_mut()
                .resource_mut::<Messages<AssetEvent<HouseMaterial>>>();
            let modified = |e: &AssetEvent<_>| matches!(e, AssetEvent::Modified { .. });
            events.drain().filter(modified).count()
        };
        for _ in 0..3 {
            written(&mut app);
        }
        assert_eq!(written(&mut app), 0);
        let soaked = Vec4::new(0.0, 1.0, 5.0, 8.0);
        app.world_mut().resource_mut::<Told>().surface.wet = soaked;
        assert_eq!(written(&mut app), 1);
        let house = app.world().resource::<Scenery>().house_material.clone();
        let materials = app.world().resource::<Assets<HouseMaterial>>();
        let look = &materials.get(&house).unwrap().extension;
        assert_eq!(look.surface.wet, soaked);
        assert_eq!((0..10).map(|_| written(&mut app)).sum::<usize>(), 0);
    }

    /// Driving on (the camera along the motorway, 70 m/s at 60 frames a second), the chunks
    /// ahead come (built by the builder's thread) and the view is whole once they're
    /// in; none is built twice, none is kept out of reach, and a reload mid-way drops the
    /// builds running and starts again.
    #[test]
    fn chunks_come_as_the_camera_drives_on() {
        let (mut app, camera) = streaming();
        let (load, unload) = ViewDistance::Far.reach();
        let place = |app: &mut App, eye: Vec2| {
            *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
                GlobalTransform::from_translation(Vec3::new(eye.x, 0.0, eye.y));
        };
        let filled = |app: &App, eye: Vec2| {
            let scenery = app.world().resource::<Scenery>();
            let terrain = &scenery.terrain;
            (0..terrain.chunk_count()).all(|index| {
                let (lo, hi) = terrain.chunk_bounds(index);
                let d = ((lo + hi) / 2.0).distance(eye);
                let loaded = scenery.loaded[index].is_some();
                (loaded || d >= load || !terrain.has_chunk(index)) && (!loaded || d <= unload)
            })
        };
        let wait = |app: &mut App, eye: Vec2| {
            let start = std::time::Instant::now();
            while !filled(app, eye) || !app.world().resource::<Scenery>().building.is_empty() {
                assert!(
                    start.elapsed().as_secs() < 60,
                    "the view at {eye} never filled"
                );
                app.update();
            }
        };
        let from = Vec2::new(11000.0, -8900.0);
        place(&mut app, from);
        wait(&mut app, from);
        let mut eye = from;
        for frame in 0..240 {
            eye += Vec2::new(0.0, -70.0 / 60.0);
            place(&mut app, eye);
            if frame == 120 {
                app.world_mut().write_message(Reload);
            }
            app.update();
        }
        wait(&mut app, eye);
        let scenery = app.world().resource::<Scenery>();
        let mut entities: Vec<Entity> =
            scenery.loaded.iter().flatten().flatten().copied().collect();
        let count = entities.len();
        entities.sort();
        entities.dedup();
        assert_eq!(entities.len(), count, "an entity in two chunks");
        // Every chunk's entities alive, and no other chunk mesh entity (none built twice).
        let mut meshes = app.world_mut().query_filtered::<Entity, With<Mesh3d>>();
        let alive = meshes.iter(app.world()).count();
        assert_eq!(alive, count, "chunk meshes not in a loaded chunk");
    }

    /// Along the motorway: no frame makes more than `UPLOAD` of meshes into assets (but for
    /// a single larger mesh, alone), a chunk's entities come all at once, and the view is
    /// whole again soon after the car stops.
    #[test]
    fn a_frame_takes_in_no_more_than_its_share_of_meshes() {
        let (mut app, camera) = streaming();
        let place = |app: &mut App, z: f32| {
            *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
                GlobalTransform::from_translation(Vec3::new(11000.0, 0.0, z));
        };
        place(&mut app, -8900.0);
        let start = std::time::Instant::now();
        while app.world().resource::<Scenery>().fill.is_some()
            || app
                .world()
                .resource::<Scenery>()
                .loaded
                .iter()
                .flatten()
                .count()
                == 0
        {
            assert!(start.elapsed().as_secs() < 60, "the view never filled");
            app.update();
        }
        let ids = |app: &App| -> std::collections::HashSet<AssetId<Mesh>> {
            app.world().resource::<Assets<Mesh>>().ids().collect()
        };
        let (mut had, mut most, mut taken, mut split) = (ids(&app), 0, 0, 0);
        for frame in 0..600 {
            place(&mut app, -8900.0 - 70.0 / 60.0 * frame as f32);
            app.update();
            // (The builder's thread has a frame's time.)
            std::thread::sleep(std::time::Duration::from_millis(2));
            let now = ids(&app);
            let meshes = app.world().resource::<Assets<Mesh>>();
            let new: Vec<usize> = (now.difference(&had))
                .map(|&id| bytes(meshes.get(id).unwrap()))
                .collect();
            let sum: usize = new.iter().sum();
            assert!(
                sum <= UPLOAD || new.len() == 1,
                "{sum} bytes in frame {frame}"
            );
            let scenery = app.world().resource::<Scenery>();
            split += (scenery.building.values())
                .filter(|b| matches!(b.state, BuildState::Landing(_)))
                .count();
            (had, most, taken) = (now, most.max(sum), taken + sum);
        }
        assert!(taken > 4 * UPLOAD, "the drive needs chunks");
        assert!(split > 0, "no chunk took more than a frame");
        println!("{taken} bytes over 600 frames, {most} at most in one");
    }

    /// After a far move (the start's view at the spawn, then across the map), the near
    /// ring is asked first and comes a few frames later (no frame waits for it, user's
    /// decision), and the rest follows over the next frames. Prints the frames until the near ring was
    /// there, the longest frame and how long the view took (run alone to measure).
    #[test]
    fn a_far_move_fills_the_near_ring_first_and_the_rest_over_frames() {
        let (mut app, camera) = streaming();
        // The village's spawn, then by the paint shop.
        for eye in [Vec2::new(-2989.0, -2015.0), Vec2::new(3489.0, -76.0)] {
            *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
                GlobalTransform::from_translation(Vec3::new(eye.x, 0.0, eye.y));
            let (load, _) = ViewDistance::Far.reach();
            let missing = |app: &App, within: &dyn Fn(Vec2, Vec2) -> bool| {
                let terrain = app.world().resource::<Terrain>();
                let scenery = app.world().resource::<Scenery>();
                (0..terrain.chunk_count())
                    .filter(|&index| {
                        let (lo, hi) = terrain.chunk_bounds(index);
                        scenery.loaded[index].is_none() && within(lo, hi)
                    })
                    .count()
            };
            let in_view = |lo: Vec2, hi: Vec2| ((lo + hi) / 2.0).distance(eye) < load;
            let in_ring = |lo: Vec2, hi: Vec2| eye.clamp(lo, hi).distance(eye) < NEAR_RING;
            let terrain = app.world().resource::<Terrain>();
            let chunks = (0..terrain.chunk_count())
                .filter(|&index| {
                    let (lo, hi) = terrain.chunk_bounds(index);
                    in_view(lo, hi)
                })
                .count();
            let start = std::time::Instant::now();
            // The frames until the near ring was there, and the longest frame.
            let (mut frames, mut ring, mut worst) = (0, None, 0.0f32);
            loop {
                let frame = std::time::Instant::now();
                app.update();
                worst = worst.max(frame.elapsed().as_secs_f32());
                frames += 1;
                if ring.is_none() && missing(&app, &in_ring) == 0 {
                    ring = Some(frames);
                }
                assert!(start.elapsed().as_secs() < 60, "the view never filled");
                if missing(&app, &in_view) == 0 {
                    break;
                }
            }
            assert!(frames > 1, "the whole view in one frame");
            assert!(app.world().resource::<Scenery>().fill.is_none());
            println!(
                "view at {eye}: {chunks} chunks in {frames} frames, {:.0} ms of building, \
                 the near ring after {} frames, the longest frame {:.1} ms",
                start.elapsed().as_secs_f32() * 1000.0,
                ring.unwrap_or(frames),
                worst * 1000.0
            );
        }
    }

    /// What the survey's trees, bushes and hedges (the bake's `country.rs`) cost: the
    /// objects mesh (houses' simple level, fences, trees) of the densest chunk, the densest
    /// village chunk and the average open-country chunk (no houses), with and without
    /// them (without: the plants and hedges with a width of their own left out), and the
    /// obstacle grid. `cargo test --profile release-dev open_country_costs -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore]
    fn open_country_costs() {
        let after = Terrain::baked();
        let mut before = after.clone();
        before.plants.retain(|p| p.crown == 0.0);
        before.fences.retain(|f| f.width == 0.0);
        let mut kinds = std::collections::BTreeMap::new();
        for p in &after.plants {
            *kinds.entry(format!("{:?}", p.kind)).or_insert(0) += 1;
        }
        println!(
            "plants {} (before {}): {kinds:?}; fences {} (before {})",
            after.plants.len(),
            before.plants.len(),
            after.fences.len(),
            before.fences.len()
        );
        let objects = |terrain: &Terrain| {
            let buildings = Buildings::new(terrain);
            let (fences, forest) = (Fences::new(terrain), Forest::new(terrain));
            let houses: Vec<usize> = (0..terrain.chunk_count())
                .map(|c| buildings.houses_in(c))
                .collect();
            let triangles: Vec<(usize, f32)> = (0..terrain.chunk_count())
                .map(|c| {
                    let start = std::time::Instant::now();
                    let (mut objects, mut small, mut fine, mut lit, mut simple) =
                        Default::default();
                    let mut panels = FlatMesh::default();
                    buildings.mesh(
                        terrain,
                        c,
                        &mut HouseMeshes {
                            glass: &mut objects,
                            lit: &mut lit,
                            simple: &mut simple,
                            detailed: None,
                            caster: None,
                            panels: &mut panels,
                        },
                    );
                    fences.mesh(terrain, c, &mut objects, &mut small, &mut fine);
                    let mut trees = TreeMesh::default();
                    forest.mesh(terrain, c, &mut trees);
                    let ms = start.elapsed().as_secs_f32() * 1000.0;
                    (
                        objects.triangles()
                            + panels.triangles()
                            + small.triangles()
                            + fine.triangles()
                            + simple.triangles()
                            + trees.triangles(),
                        ms,
                    )
                })
                .collect();
            (houses, triangles)
        };
        let (houses, with) = objects(&after);
        let (_, without) = objects(&before);
        let densest = (0..with.len()).max_by_key(|&c| with[c].0).unwrap();
        let village = (0..with.len()).max_by_key(|&c| houses[c]).unwrap();
        let open: Vec<usize> = (0..with.len()).filter(|&c| houses[c] == 0).collect();
        let average = |t: &[(usize, f32)]| {
            open.iter().map(|&c| t[c].0).sum::<usize>() as f32 / open.len() as f32
        };
        let slowest = with.iter().map(|t| t.1).fold(0.0, f32::max);
        for (name, c) in [("densest", densest), ("densest village", village)] {
            println!(
                "{name} chunk {c} ({} houses): {} triangles (before {}), built in {:.2} ms",
                houses[c], with[c].0, without[c].0, with[c].1
            );
        }
        println!(
            "{} open-country chunks: {:.0} triangles on average (before {:.0}); slowest chunk \
             {slowest:.2} ms (budget {} ms a frame)",
            open.len(),
            average(&with),
            average(&without),
            BUILD_BUDGET * 1000.0
        );
        for (name, terrain) in [("with", &after), ("without", &before)] {
            let start = std::time::Instant::now();
            let obstacles = crate::obstacles::build(terrain);
            println!(
                "obstacles {name}: {} boxes in {:?}",
                obstacles.len(),
                start.elapsed()
            );
        }
    }

    /// What a chunk's build costs, part by part (ground, roads, houses, fences, things,
    /// lanterns, track, trees and posts, crops and water, the meshes built), over 3×3
    /// chunks each round the motorway, Reckendorf, Gerach's race grid and Baunach: the
    /// mean and the longest of each part a place (ms, each chunk's fastest of 3 builds).
    /// `cargo test --profile release-dev chunk_build_costs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn chunk_build_costs() {
        const PARTS: [&str; 10] = [
            "ground",
            "roads",
            "houses",
            "fences",
            "things",
            "lanterns",
            "track",
            "trees",
            "crops+water",
            "meshes",
        ];
        let terrain = Terrain::baked();
        // What the builds' shared parts cost to make (at the start and on a reload), and
        // of that the map's clone.
        let start = std::time::Instant::now();
        let parts = Parts::new(&terrain);
        let made = start.elapsed().as_secs_f32() * 1000.0;
        let start = std::time::Instant::now();
        drop(terrain.clone());
        let clone = start.elapsed().as_secs_f32() * 1000.0;
        println!("parts made in {made:.0} ms, the map's clone in that {clone:.0} ms");
        let Parts {
            roads,
            markings,
            buildings,
            fences,
            things,
            lanterns,
            track,
            forest,
            delineators,
            ..
        } = &parts;
        let mut outlines = crate::crops::Outlines::default();
        let build = |index: usize, outlines: &mut crate::crops::Outlines| {
            let mut times = [0.0f32; PARTS.len()];
            let mut clock = std::time::Instant::now();
            let mut lap = |part: usize, times: &mut [f32; PARTS.len()]| {
                times[part] = clock.elapsed().as_secs_f32() * 1000.0;
                clock = std::time::Instant::now();
            };
            let (mut ground, mut road, mut objects, mut windows) = (
                FlatMesh::default(),
                FlatMesh::default(),
                FlatMesh::default(),
                FlatMesh::default(),
            );
            let mut letters = FlatMesh::default();
            let (mut paint, mut simple, mut detailed) = Default::default();
            let (mut small, mut fine, mut casters, mut panels) = Default::default();
            roads.ground_mesh(&terrain, index, true, &mut ground);
            crate::crops::soil(&terrain, index, outlines, &mut ground);
            terrain.wet_ground(&mut ground);
            terrain.edge_skirt(index, &mut ground);
            lap(0, &mut times);
            roads.mesh_parts(
                &terrain,
                index,
                &mut road,
                &mut objects,
                Some(&mut small),
                Some((markings, &mut paint)),
            );
            lap(1, &mut times);
            buildings.mesh(
                &terrain,
                index,
                &mut HouseMeshes {
                    glass: &mut small,
                    lit: &mut windows,
                    simple: &mut simple,
                    detailed: Some(&mut detailed),
                    caster: Some(&mut casters),
                    panels: &mut panels,
                },
            );
            lap(2, &mut times);
            fences.mesh(&terrain, index, &mut objects, &mut small, &mut fine);
            lap(3, &mut times);
            things.mesh(
                &terrain,
                index,
                &mut ThingMeshes {
                    casting: &mut objects,
                    low: &mut small,
                    fine: &mut fine,
                    panels: &mut panels,
                    letters: &mut letters,
                },
                true,
            );
            crate::things::sport::paint(&terrain, index, &mut paint);
            crate::terrain::edging::paint(&terrain, index, &ground, &mut paint);
            lap(4, &mut times);
            lanterns.mesh(&terrain, index, &mut fine, &mut windows);
            lap(5, &mut times);
            track.mesh(index, &mut small);
            lap(6, &mut times);
            let mut trees = TreeMesh::default();
            forest.mesh(&terrain, index, &mut trees);
            let (mut posts, mut reflectors) = (FlatMesh::default(), FlatMesh::default());
            delineators.mesh(&terrain, index, &mut posts, &mut reflectors);
            lap(7, &mut times);
            let mut canopy = crate::crops::CropMesh::default();
            crate::crops::canopy_kept(&terrain, index, outlines, &mut canopy);
            let mut surface = crate::terrain::WaterMesh::default();
            terrain.water_mesh(index, &mut surface);
            lap(8, &mut times);
            let mut built = Vec::new();
            for mesh in [
                ground,
                road,
                paint,
                objects,
                small,
                fine,
                panels,
                windows,
                HouseMesh::into_flat(casters),
                posts,
                reflectors,
            ] {
                built.push(mesh.build_around(Vec3::ZERO));
            }
            built.push(HouseMesh::build_surfaces(simple, Vec3::ZERO));
            built.push(HouseMesh::build_surfaces(detailed, Vec3::ZERO));
            built.push(trees.build());
            built.push(canopy.build());
            built.push(surface.build_around(Vec3::ZERO));
            lap(9, &mut times);
            std::hint::black_box(built);
            times
        };
        let places = [
            ("motorway", Vec2::new(11000.0, -8900.0)),
            ("Reckendorf", Vec2::new(-1450.0, -1250.0)),
            ("race grid, Gerach", Vec2::new(-2990.0, -2030.0)),
            ("Baunach", Vec2::new(-90.0, 2280.0)),
        ];

        let mut all = Vec::new();
        for (name, at) in places {
            let (lo, hi) = terrain.chunk_bounds(terrain.chunk_at(at));
            let size = hi - lo;
            let chunks: Vec<usize> = (-1..=1)
                .flat_map(|dz| (-1..=1).map(move |dx| Vec2::new(dx as f32, dz as f32)))
                .map(|d| terrain.chunk_at(at + d * size))
                .filter(|&c| terrain.has_chunk(c))
                .collect();
            // The neighbours' crop outlines made first, as when streaming.
            for &c in &chunks {
                build(c, &mut outlines);
            }
            let times: Vec<[f32; PARTS.len()]> = chunks
                .iter()
                .map(|&c| {
                    let runs: Vec<_> = (0..3).map(|_| build(c, &mut outlines)).collect();
                    let total = |t: &[f32; PARTS.len()]| t.iter().sum::<f32>();
                    *runs
                        .iter()
                        .min_by(|a, b| total(a).total_cmp(&total(b)))
                        .unwrap()
                })
                .collect();
            all.extend(times.iter().copied());
            print_costs(name, &PARTS, &times);
        }
        print_costs("all", &PARTS, &all);
    }

    /// What a village's chunks draw: triangles per layer (`Layer`, which says what casts
    /// shadows) over 3×3 chunks round the places of `chunk_build_costs`, and what is
    /// uploaded of them (`bytes`: the layer's, its largest mesh's, the largest chunk's).
    /// `cargo test --profile release-dev chunk_triangles -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn chunk_triangles() {
        let terrain = Terrain::baked();
        let parts = Parts::new(&terrain);
        let options = Options {
            detailed: true,
            crops: true,
            trees: Trees::Simple,
            ground: false,
            foliage: false,
        };
        for (name, at) in [
            ("motorway", Vec2::new(11000.0, -8900.0)),
            ("Reckendorf", Vec2::new(-1450.0, -1250.0)),
            ("race grid, Gerach", Vec2::new(-2990.0, -2030.0)),
            ("Baunach", Vec2::new(-90.0, 2280.0)),
        ] {
            let (lo, hi) = terrain.chunk_bounds(terrain.chunk_at(at));
            let mut sums: Vec<(Layer, usize, usize, usize, usize)> = Vec::new();
            let mut chunks: Vec<usize> = Vec::new();
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let c = terrain.chunk_at(at + Vec2::new(dx as f32, dz as f32) * (hi - lo));
                    if !terrain.has_chunk(c) {
                        continue;
                    }
                    let built = build_chunk(&parts, c, options, Default::default());
                    chunks.push(built.meshes.iter().map(|(_, mesh)| bytes(mesh)).sum());
                    for (layer, mesh) in built.meshes {
                        let (triangles, size) = (mesh.count_vertices() / 3, bytes(&mesh));
                        match sums.iter_mut().find(|(l, ..)| *l == layer) {
                            Some((_, n, meshes, all, most)) => {
                                (*n, *meshes) = (*n + triangles, *meshes + 1);
                                (*all, *most) = (*all + size, size.max(*most));
                            }
                            None => sums.push((layer, triangles, 1, size, size)),
                        }
                    }
                }
            }
            println!(
                "{name}: triangles (meshes), kB (largest mesh) by layer over 3×3 chunks; a \
                 chunk's kB {:?}",
                chunks.iter().map(|b| b / 1024).collect::<Vec<_>>()
            );
            for (layer, n, meshes, all, most) in sums {
                let layer = format!("{layer:?}");
                println!(
                    "  {layer:16} {n:7} ({meshes})  {:6} ({})",
                    all / 1024,
                    most / 1024
                );
            }
        }
    }

    fn print_costs<const N: usize>(name: &str, parts: &[&str; N], times: &[[f32; N]]) {
        let n = times.len() as f32;
        let total: Vec<f32> = times.iter().map(|t| t.iter().sum()).collect();
        println!(
            "{name} ({} chunks): total mean {:.2} ms, longest {:.2} ms",
            times.len(),
            total.iter().sum::<f32>() / n,
            total.iter().copied().fold(0.0, f32::max)
        );
        for (k, part) in parts.iter().enumerate() {
            let mean = times.iter().map(|t| t[k]).sum::<f32>() / n;
            let max = times.iter().map(|t| t[k]).fold(0.0, f32::max);
            println!("  {part:12} mean {mean:6.2}  longest {max:6.2}");
        }
    }
}
