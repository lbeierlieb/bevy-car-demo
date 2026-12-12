//! Streams the map's meshes: only chunks near the camera are built and kept on the GPU,
//! so memory stays the same however big the map is. Each loaded chunk has a few meshes:
//! ground, road ribbons, objects (houses, fences), trees (swaying in the wind,
//! `wind::SwayMaterial`), the crops' canopy (`crops`), water, and the delineator posts
//! along the roads (`delineators`, near the camera only).
//!
//! Streaming (`stream`): chunks whose middle is within the view distance's reach
//! (`ViewDistance::reach`) are built nearest first, within `BUILD_BUDGET` a frame (at
//! least one chunk). After a far move (a join, a race's start, a rescue, a shot's
//! `PLACE`) every chunk missing within `NEAR_RING` of the camera is built at once,
//! whatever the budget, and the rest within `FILL_BUDGET` a frame until nothing in reach
//! is missing (about 110 chunks over ~45 frames, the longest ~50 ms; it logs "View at …
//! filled"). It runs after the camera's move is propagated and before the asset events
//! and visibility, so the new chunks are drawn in the frame the move lands; meshes placed
//! at a chunk's middle get their `GlobalTransform` at spawn for that.

use bevy::asset::AssetEventSystems;
use bevy::camera::visibility::{VisibilityRange, VisibilitySystems};
use bevy::light::NotShadowCaster;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::renderer::RenderDevice;
use bevy::transform::TransformSystems;

use crate::buildings::{Buildings, HouseMeshes};
use crate::delineators::Delineators;
use crate::fences::Fences;
use crate::graphics::{Buildings as Detail, Crops, Graphics, ViewDistance};
use crate::markings::Markings;
use crate::terrain::{FlatMesh, RoadRibbons, Terrain};
use crate::trees::{Forest, TreeMesh};

/// Chunks are built nearest first each frame until this much time has gone (s), at least
/// one: a chunk (about 100 m square) takes 8 ms on average in the sandbox VM, a village's
/// with its roads cut out of the ground up to about 12 ms, one in the fields less.
const BUILD_BUDGET: f32 = 0.004;
/// A chunk missing this near the camera (m, to the chunk's nearest point) means a far
/// move (a join, a race's start, a rescue across the map): every chunk missing within it
/// is built at once, whatever the budget, so there's never a hole near the car. Up to 4
/// chunks (the camera near a corner), about 50 ms; at 80 m it was 7 chunks, 76 ms, and
/// 150 m about 16, 100–180 ms.
const NEAR_RING: f32 = 50.0;
/// The budget while the view fills after a far move (s), until nothing within the load
/// distance is missing.
const FILL_BUDGET: f32 = 0.012;
/// Houses are detailed this near a chunk's middle (m), crossfading to simple over it
/// (switching in its middle where the crossfade can't be drawn, see `crossfades`).
const DETAILED_RANGE: std::ops::Range<f32> = 140.0..170.0;

pub struct SceneryPlugin;

impl Plugin for SceneryPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            crate::water::WaterPlugin,
            crate::wind::WindPlugin,
            crate::crops::CropsPlugin,
        ))
        .add_message::<Reload>()
        .add_systems(Startup, setup)
        // After the camera's move is propagated, so a far move's near ring is built for
        // where the camera is now, and before the new meshes' asset events, bounds and
        // visibility are worked out, so the new chunks are drawn in this frame.
        .add_systems(
            PostUpdate,
            (reload, stream)
                .chain()
                .after(TransformSystems::Propagate)
                .before(AssetEventSystems)
                .before(VisibilitySystems::CalculateBounds)
                .before(VisibilitySystems::VisibilityPropagate),
        );
    }
}

/// Sent after the `Terrain` resource was replaced (the map editor's re-bake): every chunk
/// is built again from the new map.
#[derive(Message)]
pub struct Reload;

/// The material of the windows lit at night (`night` sets how much they glow).
#[derive(Resource)]
pub struct WindowGlow(pub Handle<StandardMaterial>);

/// The material of the delineator posts' reflectors (`night` makes them glow in the dark).
#[derive(Resource)]
pub struct ReflectorGlow(pub Handle<StandardMaterial>);

#[derive(Resource)]
struct Scenery {
    roads: RoadRibbons,
    markings: Markings,
    buildings: Buildings,
    fences: Fences,
    things: crate::things::Things,
    lanterns: crate::lanterns::Lanterns,
    track: crate::rail::track::Track,
    forest: Forest,
    delineators: Delineators,
    ground_material: Handle<StandardMaterial>,
    road_material: Handle<StandardMaterial>,
    /// The road markings' (its own, so night or wet looks can change it alone).
    paint_material: Handle<StandardMaterial>,
    object_material: Handle<StandardMaterial>,
    window_material: Handle<StandardMaterial>,
    reflector_material: Handle<StandardMaterial>,
    /// The houses' level of detail the loaded chunks were built with.
    detail: Detail,
    /// Whether detailed and simple houses crossfade (`crossfades`), else they switch.
    crossfade: bool,
    /// Whether the loaded chunks have the crops' canopy (and the soil under it).
    canopy: bool,
    /// The crops' outlines of chunks near the loaded ones, kept for the canopy and the
    /// ground of the chunks next to them (`crops::soil` looks into the neighbours').
    outlines: crate::crops::Outlines,
    /// Entities of each loaded chunk, by chunk index.
    loaded: Vec<Option<Vec<Entity>>>,
    /// While the view fills after a far move (a hole in `NEAR_RING`), until nothing
    /// within the load distance is missing.
    fill: Option<Fill>,
}

/// How a view's filling went, logged once it's complete.
struct Fill {
    /// Where the camera was when it began (m, x and z).
    at: Vec2,
    since: Instant,
    frames: u32,
    chunks: usize,
    /// The longest frame's building (s).
    worst: f32,
}

fn setup(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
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
        roads: RoadRibbons::new(&terrain),
        markings: Markings::new(&terrain),
        buildings: Buildings::new(&terrain),
        fences: Fences::new(&terrain),
        things: crate::things::Things::new(&terrain),
        lanterns: crate::lanterns::Lanterns::new(&terrain),
        track: crate::rail::track::Track::new(&terrain),
        forest: Forest::new(&terrain),
        delineators: Delineators::new(&terrain),
        ground_material: materials.add(StandardMaterial {
            perceptual_roughness: 0.95,
            ..default()
        }),
        road_material: materials.add(StandardMaterial {
            perceptual_roughness: 0.9,
            depth_bias: 1.0,
            ..default()
        }),
        // White, rough; drawn over the road's ribbon (`markings::LIFT`).
        paint_material: materials.add(StandardMaterial {
            perceptual_roughness: 0.7,
            depth_bias: 4.0,
            ..default()
        }),
        object_material: materials.add(StandardMaterial {
            perceptual_roughness: 0.85,
            ..default()
        }),
        window_material: window.clone(),
        reflector_material: reflector,
        detail: Detail::Detailed,
        crossfade: false,
        canopy: true,
        outlines: Default::default(),
        loaded: vec![None; terrain.chunk_count()],
        fill: None,
    });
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
) {
    if reloads.read().count() == 0 {
        return;
    }
    for entity in scenery.loaded.iter_mut().filter_map(Option::take).flatten() {
        commands.entity(entity).despawn();
    }
    scenery.roads = RoadRibbons::new(&terrain);
    scenery.markings = Markings::new(&terrain);
    scenery.buildings = Buildings::new(&terrain);
    scenery.fences = Fences::new(&terrain);
    scenery.things = crate::things::Things::new(&terrain);
    scenery.lanterns = crate::lanterns::Lanterns::new(&terrain);
    scenery.track = crate::rail::track::Track::new(&terrain);
    scenery.forest = Forest::new(&terrain);
    scenery.delineators = Delineators::new(&terrain);
    scenery.outlines.clear();
    scenery.loaded = vec![None; terrain.chunk_count()];
}

#[allow(clippy::too_many_arguments)]
fn stream(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut scenery: ResMut<Scenery>,
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Query<&GlobalTransform, With<Camera3d>>,
    graphics: Option<Res<Graphics>>,
    water: Option<Res<crate::water::Water>>,
    trees: Option<Res<crate::wind::TreeMaterial>>,
    crops: Option<Res<crate::crops::CropMaterialHandle>>,
    device: Option<Res<RenderDevice>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    // How far chunks are loaded and kept follows the fog (the editors see far, and their
    // houses are detailed).
    let (load, unload) = (graphics.as_ref().map_or(ViewDistance::Far, |g| g.view)).reach();
    let detail = graphics.as_ref().map_or(Detail::Detailed, |g| g.buildings);
    let canopy = graphics.is_none_or(|g| g.crops != Crops::Off);
    let crossfade = device.is_some_and(|device| crossfades(&device));
    if (scenery.detail, scenery.crossfade, scenery.canopy) != (detail, crossfade, canopy) {
        // Every chunk again with the other houses or crops.
        for entity in scenery.loaded.iter_mut().filter_map(Option::take).flatten() {
            commands.entity(entity).despawn();
        }
        scenery.detail = detail;
        scenery.crossfade = crossfade;
        scenery.canopy = canopy;
        scenery.outlines.clear();
    }
    let eye = camera.translation().xz();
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
        }
    }

    let near = |index: usize| {
        let (lo, hi) = terrain.chunk_bounds(index);
        eye.clamp(lo, hi).distance(eye) < NEAR_RING
    };
    // The near ring's first, then nearest first; chunks that aren't on the map have
    // nothing.
    let mut wanted: Vec<(usize, bool, f32)> = (0..scenery.loaded.len())
        .filter(|&index| scenery.loaded[index].is_none() && terrain.has_chunk(index))
        .map(|index| (index, near(index), distance(index)))
        .filter(|&(_, _, d)| d < load)
        .collect();
    wanted.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.total_cmp(&b.2)));
    let start = Instant::now();
    if scenery.fill.is_none() && wanted.first().is_some_and(|&(_, near, _)| near) {
        scenery.fill = Some(Fill {
            at: eye,
            since: start,
            frames: 0,
            chunks: 0,
            worst: 0.0,
        });
    }
    let wanted_count = wanted.len();
    let mut built = 0;
    let budget = if scenery.fill.is_some() {
        FILL_BUDGET
    } else {
        BUILD_BUDGET
    };
    let mut outlines = std::mem::take(&mut scenery.outlines);
    outlines.retain(|index| distance(index) < unload);
    for (index, near, _) in wanted {
        // At least one a frame.
        if !near && built > 0 && start.elapsed().as_secs_f32() > budget {
            break;
        }
        let materials = Materials {
            water: water.as_ref().map(|w| &w.0),
            trees: trees.as_ref().map(|t| &t.0),
            crops: crops.as_ref().filter(|_| canopy).map(|c| &c.0),
        };
        let entities = build_chunk(
            &mut commands,
            &terrain,
            &scenery,
            &mut meshes,
            &materials,
            &mut outlines,
            index,
        );
        scenery.loaded[index] = Some(entities);
        built += 1;
    }
    scenery.outlines = outlines;
    if let Some(fill) = &mut scenery.fill {
        fill.frames += 1;
        fill.chunks += built;
        fill.worst = fill.worst.max(start.elapsed().as_secs_f32());
        if built == wanted_count {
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

fn build_chunk(
    commands: &mut Commands,
    terrain: &Terrain,
    scenery: &Scenery,
    meshes: &mut Assets<Mesh>,
    materials: &Materials,
    outlines: &mut crate::crops::Outlines,
    index: usize,
) -> Vec<Entity> {
    let _span = crate::profile_span!("chunk", index);
    let ground_span = crate::profile_span!("chunk ground");
    let (mut ground, mut roads, mut objects, mut windows) = Default::default();
    let mut paint = FlatMesh::default();
    let (mut simple, mut detailed) = (FlatMesh::default(), FlatMesh::default());
    // Where crops are drawn, their fields are grass but for the soil under the crops,
    // following the canopy's outline.
    let crops = materials.crops.is_some();
    scenery
        .roads
        .ground_mesh(terrain, index, crops, &mut ground);
    if crops {
        crate::crops::soil(terrain, index, outlines, &mut ground);
    }
    terrain.wet_ground(&mut ground);
    terrain.edge_skirt(index, &mut ground);
    drop(ground_span);
    let roads_span = crate::profile_span!("chunk roads");
    scenery.roads.mesh_painted(
        terrain,
        index,
        &mut roads,
        &mut objects,
        Some((&scenery.markings, &mut paint)),
    );
    drop(roads_span);
    let detail = scenery.detail == Detail::Detailed;
    let houses_span = crate::profile_span!("chunk houses");
    scenery.buildings.mesh(
        terrain,
        index,
        &mut HouseMeshes {
            glass: &mut objects,
            lit: &mut windows,
            simple: &mut simple,
            detailed: detail.then_some(&mut detailed),
        },
    );
    drop(houses_span);
    let objects_span = crate::profile_span!("chunk fences, things, lanterns, track");
    scenery.fences.mesh(terrain, index, &mut objects);
    scenery.things.mesh(terrain, index, &mut objects);
    scenery
        .lanterns
        .mesh(terrain, index, &mut objects, &mut windows);
    scenery.track.mesh(index, &mut objects);
    drop(objects_span);
    let trees_span = crate::profile_span!("chunk trees, posts");
    let mut trees = TreeMesh::default();
    scenery.forest.mesh(terrain, index, &mut trees);
    let (mut posts, mut reflectors) = (FlatMesh::default(), FlatMesh::default());
    scenery
        .delineators
        .mesh(terrain, index, &mut posts, &mut reflectors);
    drop(trees_span);

    // Ground and roads don't cast shadows: on gentle real terrain self-shadowing is barely
    // visible, and skipping it keeps the big meshes out of the shadow pass. They still
    // receive shadows from houses, trees and cars. Detailed houses near the camera, simple
    // ones beyond (`house_ranges`). The two are placed at the chunk's middle, as a range
    // is measured to the entity's origin.
    let (near, far) = house_ranges(scenery.crossfade);
    let posts_range = VisibilityRange::abrupt(0.0, crate::delineators::RANGE);
    let (lo, hi) = terrain.chunk_bounds(index);
    let middle = (lo + hi) / 2.0;
    let origin = Vec3::new(middle.x, terrain.sample(middle.x, middle.y).0, middle.y);
    let layers: [(
        FlatMesh,
        &Handle<StandardMaterial>,
        bool,
        Option<VisibilityRange>,
    ); 9] = [
        (ground, &scenery.ground_material, false, None),
        (roads, &scenery.road_material, false, None),
        (paint, &scenery.paint_material, false, None),
        (objects, &scenery.object_material, true, None),
        (windows, &scenery.window_material, false, None),
        (
            simple,
            &scenery.object_material,
            true,
            detail.then_some(far),
        ),
        (detailed, &scenery.object_material, true, Some(near)),
        (
            posts,
            &scenery.object_material,
            true,
            Some(posts_range.clone()),
        ),
        (
            reflectors,
            &scenery.reflector_material,
            false,
            Some(posts_range),
        ),
    ];
    let _spawn_span = crate::profile_span!("chunk meshes built, spawned");
    let mut entities = Vec::new();
    for (mesh, material, casts_shadows, range) in layers {
        if mesh.is_empty() {
            continue;
        }
        let mut entity = match range {
            Some(range) => commands.spawn((
                Mesh3d(meshes.add(mesh.build_around(origin))),
                MeshMaterial3d(material.clone()),
                // Its global one too: spawned after this frame's propagation.
                Transform::from_translation(origin),
                GlobalTransform::from_translation(origin),
                range,
            )),
            None => commands.spawn((
                Mesh3d(meshes.add(mesh.build())),
                MeshMaterial3d(material.clone()),
            )),
        };
        if !casts_shadows {
            entity.insert(NotShadowCaster);
        }
        entities.push(entity.id());
    }
    // The trees, swaying in the wind (their own material; their shadows sway too).
    if let Some(material) = materials.trees
        && !trees.is_empty()
    {
        let entity = commands.spawn((
            Mesh3d(meshes.add(trees.build())),
            MeshMaterial3d(material.clone()),
        ));
        entities.push(entity.id());
    }
    // The crops' canopy, waving in the wind; it casts no shadows (its own would flicker
    // with the waves and darken the fields), but it receives them.
    if let Some(material) = materials.crops {
        let mut canopy = crate::crops::CropMesh::default();
        crate::crops::canopy_kept(terrain, index, outlines, &mut canopy);
        if !canopy.is_empty() {
            let entity = commands.spawn((
                Mesh3d(meshes.add(canopy.build())),
                MeshMaterial3d(material.clone()),
                NotShadowCaster,
            ));
            entities.push(entity.id());
        }
    }
    // The water's surface: blended, drawn before everything else that is
    // (`water::DRAWN_FIRST`).
    if let Some(water) = materials.water {
        let mut surface = crate::terrain::WaterMesh::default();
        terrain.water_mesh(index, &mut surface);
        if !surface.is_empty() {
            let entity = commands.spawn((
                Mesh3d(meshes.add(surface.build_around(origin))),
                MeshMaterial3d(water.clone()),
                // Its global one too: spawned after this frame's propagation.
                Transform::from_translation(origin),
                GlobalTransform::from_translation(origin),
                NotShadowCaster,
            ));
            entities.push(entity.id());
        }
    }
    entities
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// After a far move (the start's view at the spawn, then across the map), the near
    /// ring is there in the first frame and the rest follows over the next frames. Prints
    /// the longest frame and how long the view took (run alone to measure).
    #[test]
    fn a_far_move_fills_the_near_ring_at_once_and_the_rest_over_frames() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .add_message::<Reload>()
            .insert_resource(Terrain::baked())
            .insert_resource(crate::water::Water(Handle::default()))
            .insert_resource(crate::wind::TreeMaterial(Handle::default()))
            .insert_resource(crate::crops::CropMaterialHandle(Handle::default()))
            .add_systems(Startup, setup)
            .add_systems(PostUpdate, (reload, stream).chain());
        // Off the map for the start (the map's setup).
        let far_off = GlobalTransform::from_translation(Vec3::splat(1e6));
        let camera = app.world_mut().spawn((Camera3d::default(), far_off)).id();
        app.update();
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
            let (mut frames, mut worst) = (0, 0.0f32);
            loop {
                let frame = std::time::Instant::now();
                app.update();
                worst = worst.max(frame.elapsed().as_secs_f32());
                frames += 1;
                assert_eq!(missing(&app, &in_ring), 0, "a hole near the camera");
                assert!(frames < 1000, "the view never filled");
                if missing(&app, &in_view) == 0 {
                    break;
                }
            }
            assert!(frames > 1, "the whole view in one frame");
            assert!(app.world().resource::<Scenery>().fill.is_none());
            println!(
                "view at {eye}: {chunks} chunks in {frames} frames, {:.0} ms of building, \
                 the longest frame {:.0} ms",
                start.elapsed().as_secs_f32() * 1000.0,
                worst * 1000.0
            );
        }
    }

    /// What the open country's trees and hedges (the bake's `country.rs`) cost: the
    /// objects mesh (houses' simple level, fences, trees) of the densest chunk, the densest
    /// village chunk and the average open-country chunk (no houses), with and without
    /// them (without: the plants not in a garden and the hedges standing in fields left
    /// out), and the obstacle grid. `cargo test --profile release-dev open_country_costs
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn open_country_costs() {
        use crate::terrain::PlantKind;
        use crate::terrain::format::class::{FARMLAND, LAWN, MEADOW};
        let after = Terrain::baked();
        let mut before = after.clone();
        let field = |c: u8| c == 0 || (FARMLAND..=MEADOW).contains(&c);
        before.plants.retain(|p| match p.kind {
            PlantKind::GardenTree => true,
            PlantKind::Bush => after.land_class(p.at.x, p.at.y) == LAWN,
            _ => false,
        });
        before.fences.retain(|f| {
            f.kind != crate::fences::FenceKind::Hedge
                || !f.points.iter().all(|p| field(after.land_class(p.x, p.y)))
        });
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
                    let (mut objects, mut lit, mut simple) = Default::default();
                    buildings.mesh(
                        terrain,
                        c,
                        &mut HouseMeshes {
                            glass: &mut objects,
                            lit: &mut lit,
                            simple: &mut simple,
                            detailed: None,
                        },
                    );
                    fences.mesh(terrain, c, &mut objects);
                    let mut trees = TreeMesh::default();
                    forest.mesh(terrain, c, &mut trees);
                    let ms = start.elapsed().as_secs_f32() * 1000.0;
                    (
                        objects.triangles() + simple.triangles() + trees.triangles(),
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
                obstacles.boxes.len(),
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
        let roads = RoadRibbons::new(&terrain);
        let markings = Markings::new(&terrain);
        let buildings = Buildings::new(&terrain);
        let fences = Fences::new(&terrain);
        let things = crate::things::Things::new(&terrain);
        let lanterns = crate::lanterns::Lanterns::new(&terrain);
        let track = crate::rail::track::Track::new(&terrain);
        let forest = Forest::new(&terrain);
        let delineators = Delineators::new(&terrain);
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
            let (mut paint, mut simple, mut detailed) = Default::default();
            roads.ground_mesh(&terrain, index, true, &mut ground);
            crate::crops::soil(&terrain, index, outlines, &mut ground);
            terrain.wet_ground(&mut ground);
            terrain.edge_skirt(index, &mut ground);
            lap(0, &mut times);
            roads.mesh_painted(
                &terrain,
                index,
                &mut road,
                &mut objects,
                Some((&markings, &mut paint)),
            );
            lap(1, &mut times);
            buildings.mesh(
                &terrain,
                index,
                &mut HouseMeshes {
                    glass: &mut objects,
                    lit: &mut windows,
                    simple: &mut simple,
                    detailed: Some(&mut detailed),
                },
            );
            lap(2, &mut times);
            fences.mesh(&terrain, index, &mut objects);
            lap(3, &mut times);
            things.mesh(&terrain, index, &mut objects);
            lap(4, &mut times);
            lanterns.mesh(&terrain, index, &mut objects, &mut windows);
            lap(5, &mut times);
            track.mesh(index, &mut objects);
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
                ground, road, paint, objects, windows, simple, detailed, posts, reflectors,
            ] {
                built.push(mesh.build_around(Vec3::ZERO));
            }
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
