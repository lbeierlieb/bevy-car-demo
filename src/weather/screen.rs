//! Raindrops on our car's windscreen, seen from the driver's seat (cosmetic, local): a
//! strip just inside the glass, following the cabin's outline from the windscreen's foot
//! to its top (`Body::cabin`), drawn by `shaders/drops.wesl` (drops landing and drying
//! away by bevy's `globals.time`). Shown only from the driver's view while the rain shows;
//! the material is told the rain's amount (eased in the shader) and the drops' colour only
//! when they change. No wipers move over it (the models' are part of the shell).

use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use super::look::Shown;
use crate::body::{Body, Wheels};
use crate::car::Car;
use crate::wind::Eased;

/// How far inside the glass the strip lies (m), and the share of the glass's width it
/// covers (the pillars' edges stay clear).
const INSIDE: f32 = 0.02;
const WIDTH: f32 = 0.92;
/// The drops' colour by day and at night (linear) and their opacity.
const DAY: Vec3 = Vec3::new(0.75, 0.78, 0.82);
const NIGHT: Vec3 = Vec3::new(0.05, 0.055, 0.065);
const OPACITY: f32 = 0.55;
/// How long the drops take to follow the rain (s), and the step it moves before told.
const EASE: f32 = 3.0;
const STEP: f32 = 0.03;

pub struct ScreenPlugin;

impl Plugin for ScreenPlugin {
    fn build(&self, app: &mut App) {
        // (As `embedded_asset!` would from a file in `src/`.)
        app.world_mut()
            .resource_mut::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
            .insert_asset(
                std::path::PathBuf::new(),
                std::path::Path::new("car_sim/shaders/drops.wesl"),
                include_bytes!("../shaders/drops.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<DropsMaterial>::default())
            .add_systems(Startup, setup)
            // After the client's despawns (in `car::Placed`): it adds to our car.
            .add_systems(Update, add_screen.after(crate::car::Placed))
            .add_systems(PostUpdate, tell);
    }
}

pub type DropsMaterial = ExtendedMaterial<StandardMaterial, DropsLook>;

/// As `shaders/drops.wesl`'s `Drops`.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct DropsUniforms {
    /// The amount as told (`Eased::to_vec4`).
    pub amount: Vec4,
    /// The drops' colour (linear) and opacity.
    pub color: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct DropsLook {
    #[uniform(100)]
    #[reflect(ignore)]
    pub uniforms: DropsUniforms,
}

impl MaterialExtension for DropsLook {
    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/drops.wesl".into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// The drops' one material.
#[derive(Resource)]
struct Drops(Handle<DropsMaterial>);

/// Our car's windscreen strip.
#[derive(Component)]
struct Screen;

fn setup(mut commands: Commands, mut materials: ResMut<Assets<DropsMaterial>>) {
    let material = materials.add(ExtendedMaterial {
        base: StandardMaterial {
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            ..default()
        },
        extension: DropsLook::default(),
    });
    commands.insert_resource(Drops(material));
}

/// The strip just inside the windscreen, in the car's frame (`offset`: the body's): the
/// cabin's outline from the glass's foot to its top (where the roof starts; an open car's
/// two points), as wide as the glass there; none without a windscreen. Its first UV is
/// across and along it (m).
pub(crate) fn strip(body: &Body, wheels: &Wheels, offset: Vec3) -> Option<Mesh> {
    let glass: &[[f32; 2]] = match body.roof() {
        Some(roof) => {
            let top = body.cabin.iter().position(|p| p == &roof[0])?;
            &body.cabin[..=top]
        }
        None if body.cabin.len() == 2 => &body.cabin,
        None => return None,
    };
    if glass.len() < 2 {
        return None;
    }
    let at = |p: [f32; 2]| offset + Vec3::new(0.0, p[1], body.z(p[0], wheels));
    let (mut positions, mut uvs) = (Vec::new(), Vec::new());
    let mut along = 0.0;
    let last = glass.len() - 1;
    for (i, &point) in glass.iter().enumerate() {
        if i > 0 {
            along += at(point).distance(at(glass[i - 1]));
        }
        let towards = at(glass[(i + 1).min(last)]) - at(glass[i.saturating_sub(1)]);
        // Into the cabin: down and back from the glass.
        let inward = Vec3::new(0.0, -towards.z, towards.y).normalize_or_zero();
        let middle = at(point) + inward * INSIDE;
        let share = i as f32 / last as f32;
        let narrowing = 1.0 + (body.tumblehome - 1.0) * share;
        let half = WIDTH * body.cabin_half_width(point[0]) * narrowing;
        for side in [-1.0, 1.0] {
            positions.push(middle + Vec3::X * side * half);
            uvs.push([side * half, along]);
        }
    }
    let indices = (0..last as u32)
        .flat_map(|i| {
            let [l, r] = [2 * i, 2 * i + 1];
            [l, r, l + 2, r, r + 2, l + 2]
        })
        .collect();
    Some(
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices)),
    )
}

fn add_screen(
    mut commands: Commands,
    cars: Query<(Entity, &Car), Added<Car>>,
    drops: Option<Res<Drops>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Some(drops) = drops else {
        return;
    };
    for (entity, car) in &cars {
        let chassis = car.setup.build.chassis();
        let Some(mesh) = strip(&chassis.body, &chassis.wheels(), car.setup.body_offset) else {
            continue;
        };
        let mesh = meshes.add(mesh);
        commands.entity(entity).with_children(|parent| {
            parent.spawn((
                Screen,
                Mesh3d(mesh),
                MeshMaterial3d(drops.0.clone()),
                Transform::IDENTITY,
                Visibility::Hidden,
                NotShadowCaster,
                NotShadowReceiver,
            ));
        });
    }
}

/// Shows the drops from the driver's seat while it rains; tells their material the rain
/// and the light when they change.
fn tell(
    time: Res<Time>,
    shown: Res<Shown>,
    darkness: Option<Res<crate::grade::Darkness>>,
    drops: Option<Res<Drops>>,
    cameras: Query<&crate::camera::ChaseCamera>,
    mut screens: Query<&mut Visibility, With<Screen>>,
    mut materials: ResMut<Assets<DropsMaterial>>,
) {
    let Some(drops) = drops else {
        return;
    };
    let now = time.elapsed_secs_wrapped();
    let wanted = super::rain::amount(shown.0.rain);
    let dark = darkness.map_or(0.0, |d| d.0);
    let color = DAY.lerp(NIGHT, dark).extend(OPACITY);
    let Some(told) = materials.get(&drops.0).map(|m| m.extension.uniforms) else {
        return;
    };
    let told_amount = Eased::from_vec4(told.amount);
    let eased = told_amount.after_wrap(now);
    let wrapped = eased != told_amount;
    let driver = cameras.iter().any(|camera| camera.driver());
    let shows = driver && (eased.to > 0.0 || eased.at(now) > 0.0);
    for mut visibility in &mut screens {
        visibility.set_if_neq(if shows {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    let fresh = told.color == Vec4::ZERO;
    let moved = (eased.to - wanted).abs() >= STEP || (wanted == 0.0) != (eased.to == 0.0);
    let lit = (told.color - color).abs().max_element() >= STEP;
    if !(fresh || moved || lit || wrapped) {
        return;
    }
    let amount = if fresh {
        Eased::held(wanted, now)
    } else if moved {
        Eased {
            from: eased.at(now),
            to: wanted,
            start: now,
            end: now + EASE,
        }
    } else {
        eased
    };
    if let Some(mut material) = materials.get_mut(&drops.0) {
        material.extension.uniforms = DropsUniforms {
            amount: amount.to_vec4(),
            color,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When bevy's time wraps, the drops stay as told, not back to what they eased from.
    #[test]
    fn the_drops_stay_when_the_time_wraps() {
        use std::time::Duration;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_secs_f32(0.1),
            ))
            .init_asset::<DropsMaterial>()
            .insert_resource(Shown(default()))
            .add_systems(Startup, setup)
            .add_systems(PostUpdate, tell);
        let before = app.world().resource::<Time>().wrap_period() - Duration::from_secs(60);
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .advance_by(before);
        app.update();
        app.world_mut().resource_mut::<Shown>().0.rain = 1.0;
        let mut told = Vec::new();
        for _ in 0..1200 {
            app.update();
            let now = app.world().resource::<Time>().elapsed_secs_wrapped();
            let materials = app.world().resource::<Assets<DropsMaterial>>();
            let amount = materials.iter().next().unwrap().1.extension.uniforms.amount;
            told.push((now, Eased::from_vec4(amount).at(now)));
        }
        assert!(told.iter().any(|&(now, _)| now < 60.0), "wrapped");
        assert!(told[100..].iter().all(|&(_, shown)| shown == 1.0));
    }
}
