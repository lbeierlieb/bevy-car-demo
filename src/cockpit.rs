//! Low-poly interior for the driver view: dashboard, a steering wheel that turns with the
//! front wheels, and the instrument cluster fitted (`cluster.rs`: a part, drawn by
//! `cockpit::cluster` from its look) in the standard slot (`SLOT`), all placed by the
//! driver's eyes; under a roof, its lining (the rear-view
//! mirror is the model's: `mirrors`). It sits inside the opaque body, so it's only seen
//! from the driver's seat (as are the body's pillars).

use std::f32::consts::FRAC_PI_2;

mod cluster;

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::body::{Body, Wheels};
use crate::camera::ChaseCamera;
use crate::car::{Car, Spectating};
use crate::cluster::{SLOT_HEIGHT, SLOT_WIDTH};

/// The cluster's face leans back towards the driver.
const GAUGE_TILT: f32 = 0.35;
/// How far ahead of the eye the dashboard's rear face is (it's `DASH_DEPTH` deep); the cluster
/// and the steering wheel stand nearer.
pub(crate) const DASH_REACH: f32 = 0.43;
/// How deep the dashboard is, where a body doesn't say (`Body::dash_depth`).
const DASH_DEPTH: f32 = 0.35;
/// The standard slot every cluster fits (`cluster::SLOT_WIDTH` by `SLOT_HEIGHT`, any
/// car's): its face's middle from the driver's eye, a little below and ahead of it, behind
/// the steering wheel, leaning back by `GAUGE_TILT`. The dashboard has a hood over it.
pub(crate) const SLOT: Vec3 = Vec3::new(0.0, -0.155, -0.392);
/// The least gap between the interior's layers. Far out on the map
/// an f32 world position resolves only about a millimetre, so every vertex is that much
/// off, each its own way: layers nearer than a few of those cross and flicker through
/// each other (the depth buffer isn't the limit here).
pub(crate) const LAYER: f32 = 0.004;

pub struct CockpitPlugin;

impl Plugin for CockpitPlugin {
    fn build(&self, app: &mut App) {
        // After the client's despawns (in `car::Placed`): `add_interior` adds to our car.
        app.add_plugins(cluster::ClusterPlugin).add_systems(
            Update,
            (add_interior.after(crate::car::Placed), turn_wheel, show),
        );
    }
}

/// What the interior is made of, each a child of the car it's in.
#[derive(Component)]
struct Interior;

/// Carried by the server (`net::client::spectate`), our car is hidden and the server's copy
/// drawn in its place, which has no interior: from the driver's seat ours is shown all the
/// same (its instruments are the server's car's).
fn show(
    spectating: Option<Res<Spectating>>,
    cameras: Query<&ChaseCamera>,
    mut parts: Query<&mut Visibility, With<Interior>>,
) {
    let carried = spectating.is_some_and(|s| s.notice().is_some());
    let wanted = if carried && cameras.iter().any(ChaseCamera::driver) {
        Visibility::Visible
    } else {
        Visibility::Inherited
    };
    for mut visibility in &mut parts {
        visibility.set_if_neq(wanted);
    }
}

/// A part of the steering wheel of the car `car`: posed as `mount * turn * local` in the
/// car's frame.
#[derive(Component)]
struct WheelPart {
    car: Entity,
    mount: Transform,
    local: Transform,
}

/// The standard slot's face in the car's frame, by the driver's `eye`.
fn slot_mount(eye: Vec3) -> Transform {
    Transform::from_translation(eye + SLOT).with_rotation(Quat::from_rotation_x(-GAUGE_TILT))
}

/// The steering wheel's hub; the wheel turns about its local y axis, which points at
/// the driver, and its local +z points down.
fn wheel_mount(eye: Vec3) -> Transform {
    Transform::from_translation(eye + Vec3::new(0.0, -0.16, -0.26))
        .with_rotation(Quat::from_rotation_x(-GAUGE_TILT) * Quat::from_rotation_x(FRAC_PI_2))
}

/// How far the roof lining hangs below the roof's outline.
const LINING_DROP: f32 = 0.045;

/// The roof lining (a strip following the roof's outline just under it, as wide as the
/// roof), in the car's frame (`offset`: the body's); none on an open car.
fn lining(body: &Body, wheels: &Wheels, offset: Vec3) -> Option<Mesh> {
    let roof = body.roof()?;
    let at = |p: [f32; 2]| offset + Vec3::new(0.0, p[1] - LINING_DROP, body.z(p[0], wheels));
    let (mut positions, mut normals) = (Vec::new(), Vec::new());
    for (i, &point) in roof.iter().enumerate() {
        let middle = at(point);
        let along = at(roof[(i + 1).min(roof.len() - 1)]) - at(roof[i.saturating_sub(1)]);
        let normal = Vec3::new(0.0, -along.z, along.y).normalize();
        let half = 0.95 * body.tumblehome * body.cabin_half_width(point[0]);
        for side in [-1.0, 1.0] {
            positions.push(middle + Vec3::X * side * half);
            normals.push(normal);
        }
    }
    // Facing down, at the driver.
    let indices = (0..roof.len() as u32 - 1)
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
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_indices(Indices::U32(indices)),
    )
}

fn add_interior(
    mut commands: Commands,
    cars: Query<(Entity, &Car), Added<Car>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if cars.is_empty() {
        return;
    }
    let mut lit = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.8,
            ..default()
        })
    };
    let trim = lit(Color::srgb(0.07, 0.07, 0.08));
    let plastic = lit(Color::srgb(0.13, 0.13, 0.14));
    let headliner = lit(Color::srgb(0.45, 0.45, 0.43));

    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let rim = meshes.add(
        Torus::new(0.118, 0.142)
            .mesh()
            .minor_resolution(6)
            .major_resolution(24),
    );
    let hub = meshes.add(Cylinder::new(0.03, 0.03).mesh().resolution(10));

    for (entity, car) in &cars {
        let chassis = car.setup.build.chassis();
        let roof = lining(&chassis.body, &chassis.wheels(), car.setup.body_offset)
            .map(|mesh| meshes.add(mesh));
        commands.entity(entity).with_children(|parent| {
            let mut fixed = |transform: Transform, mesh: &Handle<Mesh>, material: &Handle<_>| {
                parent.spawn((
                    Interior,
                    transform,
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    NotShadowCaster,
                ));
            };
            let block =
                |center: Vec3, size: Vec3| Transform::from_translation(center).with_scale(size);
            // Dashboard across the cabin, the binnacle behind the cluster's slot and a hood
            // over it (a formula car's tub is its dash: only the cluster and the wheel).
            let eye = car.setup.eye;
            let body = &chassis.body;
            // (Its top 0.17 m under the eye, or lower where an open car's doors are.)
            let [eye_x, eye_y, _] = chassis.eye;
            let [half, low] = match body.low_dash(eye_x - DASH_REACH, eye_y - 0.17) {
                Some([half, top]) => [half, eye_y - 0.17 - top],
                None => [body.cabin_half_width(eye_x), 0.0],
            };
            let width = 2.0 * half;
            let depth = body.dash_depth.unwrap_or(DASH_DEPTH);
            let mut fixed_dash =
                |transform: Transform, mesh: &Handle<Mesh>, material: &Handle<_>| {
                    if !body.open_wheels {
                        fixed(transform, mesh, material);
                    }
                };
            fixed_dash(
                block(
                    Vec3::new(
                        0.0,
                        eye.y - 0.22 - low / 2.0,
                        eye.z - DASH_REACH - depth / 2.0,
                    ),
                    Vec3::new(width, 0.1 - low, depth),
                ),
                &cube,
                &plastic,
            );
            // Behind the slot's face, its top half's height over the dash.
            fixed_dash(
                block(
                    eye + Vec3::new(0.0, SLOT.y + 0.005, -0.465),
                    Vec3::new(SLOT_WIDTH + 0.03, SLOT_HEIGHT - 0.01, 0.08),
                ),
                &cube,
                &plastic,
            );
            // The hood: over the slot's top edge, reaching back to the binnacle.
            fixed_dash(
                block(
                    eye + Vec3::new(0.0, SLOT.y + SLOT_HEIGHT / 2.0 + 0.012, -0.43),
                    Vec3::new(SLOT_WIDTH + 0.03, 0.012, 0.13),
                ),
                &cube,
                &plastic,
            );
            if let Some(lining) = &roof {
                fixed(Transform::IDENTITY, lining, &headliner);
            }
            // Steering wheel: rim, hub, and three spokes.
            let wheel = wheel_mount(eye);
            let mut part = |local: Transform, mesh: &Handle<Mesh>, material: &Handle<_>| {
                parent.spawn((
                    Interior,
                    WheelPart {
                        car: entity,
                        mount: wheel,
                        local,
                    },
                    wheel * local,
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    NotShadowCaster,
                ));
            };
            part(Transform::IDENTITY, &rim, &trim);
            part(Transform::IDENTITY, &hub, &plastic);
            for local in [
                block(Vec3::ZERO, Vec3::new(0.25, 0.012, 0.025)),
                block(Vec3::new(0.0, 0.0, 0.065), Vec3::new(0.025, 0.012, 0.12)),
            ] {
                part(local, &cube, &plastic);
            }
        });
    }
}

/// Turns the steering wheel as far as the car's rotation range: half of it at full lock.
fn turn_wheel(cars: Query<&Car>, mut parts: Query<(&WheelPart, &mut Transform)>) {
    for (part, mut transform) in &mut parts {
        let Ok(car) = cars.get(part.car) else {
            continue;
        };
        let turn = Quat::from_rotation_y(
            car.controls.steer * (car.setup.build.chassis().wheel_range / 2.0).to_radians(),
        );
        transform.set_if_neq(part.mount * Transform::from_rotation(turn) * part.local);
    }
}
