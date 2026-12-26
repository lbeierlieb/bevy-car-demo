//! The rain seen round the camera (cosmetic, local): streaks falling through a box round
//! the eye, one mesh of quads moved wholly by `shaders/rain.wesl` (the time is bevy's
//! `globals.time`), so nothing is done on the CPU a frame. The material is told only when
//! what it shows changes: the rain's amount (eased in the shader from what it showed,
//! `wind::Eased`), the drops' colour with the light, the eye's clear room (from the
//! driver's seat none inside the car). How many drops there are follows
//! `Graphics::particles` (none with them off: the Lowest preset); the shown weather's rain
//! (`look::Shown`) shows a share of them. Hidden in a shop's scene and while dry.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use super::look::Shown;
use crate::graphics::{Graphics, Particles};
use crate::wind::Eased;

/// How many drops there are for each setting of the particles (off, low, high).
const DROPS: [usize; 3] = [0, 4000, 10_000];
/// The box round the eye: its side and height (m).
const SIDE: f32 = 36.0;
const HEIGHT: f32 = 18.0;
/// How fast the drops fall and drift with the wind (m/s), how long and wide a streak is
/// (m), how many pixels wide it's drawn at least.
const FALL: f32 = 8.5;
const DRIFT: f32 = 1.8;
const STREAK: f32 = 0.5;
const WIDTH: f32 = 0.01;
const LEAST: f32 = 1.2;
/// The eye's clear room (m): from the driver's seat it reaches past the windscreen.
const ROOM: (f32, f32) = (0.5, 1.6);
/// The drops' colour by day and at night (linear) and their opacity.
const DAY: Vec3 = Vec3::new(0.62, 0.65, 0.7);
const NIGHT: Vec3 = Vec3::new(0.035, 0.04, 0.05);
const OPACITY: f32 = 0.32;
/// How long the shown amount takes to follow the rain (s).
const EASE: f32 = 2.0;
/// The told amount and colour change by this much before they're told again.
const STEP: f32 = 0.02;

pub struct RainPlugin;

impl Plugin for RainPlugin {
    fn build(&self, app: &mut App) {
        // (As `embedded_asset!` would from a file in `src/`.)
        app.world_mut()
            .resource_mut::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
            .insert_asset(
                std::path::PathBuf::new(),
                std::path::Path::new("car_sim/shaders/rain.wesl"),
                include_bytes!("../shaders/rain.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<RainMaterial>::default())
            .add_systems(Startup, spawn)
            .add_systems(PostUpdate, tell);
    }
}

pub type RainMaterial = ExtendedMaterial<StandardMaterial, RainLook>;

/// As `shaders/rain.wesl`'s `Rain` (vectors of four: WebGL 2 wants 16 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct RainUniforms {
    /// The box's side and height (m), the fall (m/s), a streak's length (m).
    pub space: Vec4,
    /// The drift (m/s, the map's x and z), the eye's clear room (m), a streak's width (m).
    pub drift: Vec4,
    /// The amount as told (`Eased::to_vec4`).
    pub amount: Vec4,
    /// The drops' colour (linear) and opacity.
    pub color: Vec4,
    /// The least width (pixels).
    pub least: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct RainLook {
    #[uniform(100)]
    #[reflect(ignore)]
    pub uniforms: RainUniforms,
}

impl MaterialExtension for RainLook {
    fn vertex_shader() -> ShaderRef {
        "embedded://car_sim/shaders/rain.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/rain.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The rain's mesh: its drops (how many it was made for).
#[derive(Component)]
struct Rain {
    drops: usize,
}

fn spawn(mut commands: Commands, mut materials: ResMut<Assets<RainMaterial>>) {
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial {
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            // A streak faces the eye wound either way.
            cull_mode: None,
            ..default()
        },
        extension: RainLook::default(),
    });
    commands.spawn((
        Rain { drops: usize::MAX },
        MeshMaterial3d(material),
        Transform::default(),
        Visibility::Hidden,
        NoFrustumCulling,
        NotShadowCaster,
        NotShadowReceiver,
    ));
}

/// `drops` quads, each at a home in the unit box (its four vertices alike), its corners
/// in the first UV and its rank and length in the second (see `shaders/rain.wesl`).
fn mesh(drops: usize) -> Mesh {
    let mut seed = 0x9e37_79b9u32;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let mut positions = Vec::with_capacity(4 * drops);
    let mut corners = Vec::with_capacity(4 * drops);
    let mut ranks = Vec::with_capacity(4 * drops);
    let mut indices = Vec::with_capacity(6 * drops);
    for i in 0..drops {
        let home = [random(), random(), random()];
        let drop = [i as f32 / drops as f32, random()];
        for corner in [[-1.0, 0.0], [1.0, 0.0], [1.0, 1.0], [-1.0, 1.0]] {
            positions.push(home);
            corners.push(corner);
            ranks.push(drop);
        }
        let v = 4 * i as u32;
        indices.extend([v, v + 1, v + 2, v, v + 2, v + 3]);
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, ranks)
    .with_inserted_indices(Indices::U32(indices))
}

/// How much of the drops a rain (0..1) shows: drizzle a sparse few, heavy rain all.
pub fn amount(rain: f32) -> f32 {
    if rain <= 0.0 {
        0.0
    } else {
        (0.12 + 1.1 * rain).min(1.0)
    }
}

/// Tells the rain's material what it shows when that changes (never a frame for the
/// time: the shader eases), makes its mesh when the setting changes, hides it while dry.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn tell(
    time: Res<Time>,
    graphics: Res<Graphics>,
    shown: Res<Shown>,
    darkness: Option<Res<crate::grade::Darkness>>,
    away: Option<Res<crate::car::Away>>,
    cameras: Query<&crate::camera::ChaseCamera>,
    mut rains: Query<(
        Entity,
        &mut Rain,
        Option<&mut Mesh3d>,
        &MeshMaterial3d<RainMaterial>,
        &mut Visibility,
    )>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<RainMaterial>>,
) {
    let Ok((entity, mut rain, mesh3d, material, mut visibility)) = rains.single_mut() else {
        return;
    };
    let drops = DROPS[match graphics.particles {
        Particles::Off => 0,
        Particles::Low => 1,
        Particles::High => 2,
    }];
    if rain.drops != drops {
        rain.drops = drops;
        if drops == 0 {
            commands.entity(entity).remove::<Mesh3d>();
        } else {
            let handle = meshes.add(mesh(drops));
            match mesh3d {
                Some(mut mesh3d) => mesh3d.0 = handle,
                None => {
                    commands.entity(entity).insert(Mesh3d(handle));
                }
            }
        }
    }
    let away = away.is_some_and(|away| away.0);
    let now = time.elapsed_secs_wrapped();
    let wanted = if away { 0.0 } else { amount(shown.0.rain) };
    let dark = darkness.map_or(0.0, |d| d.0);
    let color = DAY.lerp(NIGHT, dark).extend(OPACITY);
    let driver = cameras.iter().any(|camera| camera.driver());
    let room = if driver { ROOM.1 } else { ROOM.0 };
    let Some(current) = materials.get(&material.0) else {
        return;
    };
    let told = current.extension.uniforms;
    let told_amount = Eased::from_vec4(told.amount);
    let eased = told_amount.after_wrap(now);
    let wrapped = eased != told_amount;
    let fresh = told.space.x == 0.0;
    let amount_moved = (eased.to - wanted).abs() >= STEP || (wanted == 0.0) != (eased.to == 0.0);
    let color_moved = (told.color - color).abs().max_element() >= STEP;
    let room_moved = told.drift.z != room;
    // Away: at once (the shop's scene is elsewhere).
    let shows = !away && drops > 0 && (eased.to > 0.0 || eased.at(now) > 0.0);
    visibility.set_if_neq(if shows {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !(fresh || amount_moved || color_moved || room_moved || wrapped) {
        return;
    }
    let amount = if fresh {
        Eased::held(wanted, now)
    } else if amount_moved {
        Eased {
            from: eased.at(now),
            to: wanted,
            start: now,
            end: now + EASE,
        }
    } else {
        eased
    };
    let toward = crate::wind::Wind::toward() * DRIFT;
    let uniforms = RainUniforms {
        space: Vec4::new(SIDE, HEIGHT, FALL, STREAK),
        drift: Vec4::new(toward.x, toward.y, room, WIDTH),
        amount: amount.to_vec4(),
        color,
        least: Vec4::new(LEAST, 0.0, 0.0, 0.0),
    };
    if let Some(mut material) = materials.get_mut(&material.0) {
        material.extension.uniforms = uniforms;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rain_shows_more_drops_the_harder_it_rains() {
        assert_eq!(amount(0.0), 0.0);
        assert!(amount(0.05) > 0.1 && amount(0.05) < 0.3);
        assert!(amount(0.4) > amount(0.1));
        assert_eq!(amount(1.0), 1.0);
        let m = mesh(10);
        assert_eq!(m.count_vertices(), 40);
    }

    /// When bevy's time wraps, the rain goes on as told, not back to what it eased from.
    #[test]
    fn it_rains_on_when_the_time_wraps() {
        use std::time::Duration;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_secs_f32(0.1),
            ))
            .init_asset::<Mesh>()
            .init_asset::<RainMaterial>()
            .init_resource::<Graphics>()
            .insert_resource(Shown(crate::weather::Conditions {
                rain: 1.0,
                ..default()
            }))
            .add_systems(Startup, spawn)
            .add_systems(PostUpdate, tell);
        let before = app.world().resource::<Time>().wrap_period() - Duration::from_secs(60);
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .advance_by(before);
        app.world_mut().resource_mut::<Shown>().0.rain = 0.0;
        app.update();
        app.world_mut().resource_mut::<Shown>().0.rain = 1.0;
        let mut told = Vec::new();
        for _ in 0..1200 {
            app.update();
            let now = app.world().resource::<Time>().elapsed_secs_wrapped();
            let materials = app.world().resource::<Assets<RainMaterial>>();
            let amount = materials.iter().next().unwrap().1.extension.uniforms.amount;
            told.push((now, Eased::from_vec4(amount).at(now)));
        }
        assert!(told.iter().any(|&(now, _)| now < 60.0), "wrapped");
        assert!(told[100..].iter().all(|&(_, shown)| shown == 1.0));
    }
}
