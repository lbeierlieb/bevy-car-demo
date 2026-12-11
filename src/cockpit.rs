//! Low-poly interior for the driver view: dashboard, a steering wheel that turns with the
//! front wheels, and a rev counter and speedometer with live needles, all placed by the
//! driver's eyes; under a roof, its lining and a mirror. It sits inside the opaque body,
//! so it's only seen from the driver's seat (as are the body's pillars).

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::body::{Body, Wheels};
use crate::car::Car;

/// Gauge faces lean back towards the driver; the speedometer reads up to 260 km/h.
const GAUGE_TILT: f32 = 0.35;
const GAUGE_RADIUS: f32 = 0.045;
const SPEEDO_TOP: f32 = 260.0;
/// How far ahead of the eye the dashboard's rear face is (it's 0.35 m deep); the gauges
/// and the steering wheel stand nearer.
pub(crate) const DASH_REACH: f32 = 0.43;
/// The least gap between a gauge's layers (rim, face, ticks, needle). Far out on the map
/// an f32 world position resolves only about a millimetre, so every vertex is that much
/// off, each its own way: layers nearer than a few of those cross and flicker through
/// each other (the depth buffer isn't the limit here).
pub(crate) const LAYER: f32 = 0.004;
/// How thick the ticks and needles are.
const THIN: f32 = 0.001;

pub struct CockpitPlugin;

impl Plugin for CockpitPlugin {
    fn build(&self, app: &mut App) {
        // After the client's despawns (in `car::Placed`): `add_interior` adds to our car.
        app.add_systems(Update, (add_interior.after(crate::car::Placed), move_dials));
    }
}

#[derive(Clone, Copy)]
enum Dial {
    Tach,
    Speedo,
    Steering,
}

/// A part that turns with a dial: posed as `mount * turn * local` in the chassis frame.
#[derive(Component)]
struct DialPart {
    dial: Dial,
    mount: Transform,
    local: Transform,
}

/// The rev counter and the speedometer, either side of the steering column, a little
/// below and ahead of the driver's `eye`.
fn gauge_mount(eye: Vec3, x: f32) -> Transform {
    Transform::from_translation(eye + Vec3::new(x, -0.155, -0.392))
        .with_rotation(Quat::from_rotation_x(-GAUGE_TILT))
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
/// roof) and where the rear-view mirror hangs, in the car's frame (`offset`: the body's);
/// none on an open car.
fn lining(body: &Body, wheels: &Wheels, offset: Vec3) -> Option<(Mesh, Vec3)> {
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
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices));
    Some((mesh, at(roof[0]) + Vec3::new(0.0, -0.05, 0.08)))
}
/// Needle angle for a reading from 0 to 1: 270° clockwise from the lower left, like the HUD.
fn needle_angle(fraction: f32) -> f32 {
    1.25 * PI - 1.5 * PI * fraction.clamp(0.0, 1.0)
}

fn add_interior(
    mut commands: Commands,
    cars: Query<(Entity, &Car), Added<Car>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut lit = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.8,
            ..default()
        })
    };
    let trim = lit(Color::srgb(0.07, 0.07, 0.08));
    let plastic = lit(Color::srgb(0.13, 0.13, 0.14));
    let mirror = lit(Color::srgb(0.5, 0.55, 0.6));
    let headliner = lit(Color::srgb(0.45, 0.45, 0.43));
    // Gauges are unlit, so they stay readable in the cabin's shadow.
    let mut unlit = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            unlit: true,
            ..default()
        })
    };
    let face = unlit(Color::srgb(0.03, 0.03, 0.04));
    let bezel = unlit(Color::srgb(0.35, 0.36, 0.38));
    let mark = unlit(Color::srgb(0.9, 0.9, 0.88));
    let red = unlit(Color::srgb(0.9, 0.15, 0.1));
    let needle = unlit(Color::srgb(1.0, 0.45, 0.1));

    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let disc = meshes.add(Circle::new(1.0).mesh().resolution(24));
    // The rim: a ring behind the face, reaching in under its edge so no gap shows.
    let bezel_ring = meshes.add(
        Annulus::new(GAUGE_RADIUS - LAYER, GAUGE_RADIUS + 0.004)
            .mesh()
            .resolution(24),
    );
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
            .map(|(mesh, mirror_at)| (meshes.add(mesh), mirror_at));
        commands.entity(entity).with_children(|parent| {
            let mut fixed = |transform: Transform, mesh: &Handle<Mesh>, material: &Handle<_>| {
                parent.spawn((
                    transform,
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    NotShadowCaster,
                ));
            };
            let block =
                |center: Vec3, size: Vec3| Transform::from_translation(center).with_scale(size);
            // Dashboard across the cabin, with the instrument binnacle on top (a formula
            // car's tub is its dash: only the gauges and the wheel).
            let eye = car.setup.eye;
            let chassis = car.setup.build.chassis();
            let body = &chassis.body;
            let width = 2.0 * body.cabin_half_width(chassis.eye[0]);
            let mut fixed_dash =
                |transform: Transform, mesh: &Handle<Mesh>, material: &Handle<_>| {
                    if !body.open_wheels {
                        fixed(transform, mesh, material);
                    }
                };
            fixed_dash(
                block(
                    Vec3::new(0.0, eye.y - 0.22, eye.z - DASH_REACH - 0.175),
                    Vec3::new(width, 0.1, 0.35),
                ),
                &cube,
                &plastic,
            );
            fixed_dash(
                block(
                    eye + Vec3::new(0.0, -0.155, -0.46),
                    Vec3::new(0.24, 0.07, 0.08),
                ),
                &cube,
                &plastic,
            );
            // Under a roof: its lining and the rear-view mirror.
            if let Some((lining, mirror_at)) = &roof {
                fixed(Transform::IDENTITY, lining, &headliner);
                fixed(
                    block(*mirror_at, Vec3::new(0.12, 0.035, 0.012)),
                    &cube,
                    &mirror,
                );
            }

            // Gauge faces with a tick every thousand rpm and every 20 km/h.
            let redline = car.setup.engine.redline_rpm();
            let tach_top = car.setup.engine.rev_scale();
            for (mount, ticks, red_from) in [
                (
                    gauge_mount(eye, -0.055),
                    (tach_top / 1000.0) as usize,
                    redline / tach_top,
                ),
                (gauge_mount(eye, 0.055), (SPEEDO_TOP / 20.0) as usize, 2.0),
            ] {
                let on_face =
                    |z: f32, size: Vec3| mount * Transform::from_xyz(0.0, 0.0, z).with_scale(size);
                fixed(on_face(-LAYER, Vec3::ONE), &bezel_ring, &bezel);
                fixed(on_face(0.0, Vec3::splat(GAUGE_RADIUS)), &disc, &face);
                for k in 0..=ticks {
                    let fraction = k as f32 / ticks as f32;
                    let angle = needle_angle(fraction);
                    let tick = mount
                        * Transform::from_rotation(Quat::from_rotation_z(angle))
                        * Transform::from_xyz(GAUGE_RADIUS - 0.007, 0.0, LAYER + THIN / 2.0)
                            .with_scale(Vec3::new(0.008, 0.0025, THIN));
                    let color = if fraction >= red_from - 1e-3 {
                        &red
                    } else {
                        &mark
                    };
                    fixed(tick, &cube, color);
                }
            }

            let mut dial = |dial: Dial,
                            mount: Transform,
                            local: Transform,
                            mesh: &Handle<Mesh>,
                            material: &Handle<_>| {
                parent.spawn((
                    DialPart { dial, mount, local },
                    mount * local,
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    NotShadowCaster,
                ));
            };
            // A layer above the ticks.
            for (kind, mount) in [
                (Dial::Tach, gauge_mount(eye, -0.055)),
                (Dial::Speedo, gauge_mount(eye, 0.055)),
            ] {
                let local = Transform::from_xyz(0.014, 0.0, 2.0 * LAYER + 1.5 * THIN)
                    .with_scale(Vec3::new(0.042, 0.003, THIN));
                dial(kind, mount, local, &cube, &needle);
            }
            // Steering wheel: rim, hub, and three spokes.
            let wheel = wheel_mount(eye);
            dial(Dial::Steering, wheel, Transform::IDENTITY, &rim, &trim);
            dial(Dial::Steering, wheel, Transform::IDENTITY, &hub, &plastic);
            for local in [
                block(Vec3::ZERO, Vec3::new(0.25, 0.012, 0.025)),
                block(Vec3::new(0.0, 0.0, 0.065), Vec3::new(0.025, 0.012, 0.12)),
            ] {
                dial(Dial::Steering, wheel, local, &cube, &plastic);
            }
        });
    }
}

fn move_dials(cars: Query<&Car>, mut parts: Query<(&DialPart, &ChildOf, &mut Transform)>) {
    for (part, child_of, mut transform) in &mut parts {
        let Ok(car) = cars.get(child_of.parent()) else {
            continue;
        };
        let turn = match part.dial {
            Dial::Tach => {
                let top = car.setup.engine.rev_scale();
                Quat::from_rotation_z(needle_angle(car.drivetrain.rpm / top))
            }
            Dial::Speedo => {
                let kmh = car.shaft_speed().abs() * 3.6;
                Quat::from_rotation_z(needle_angle(kmh / SPEEDO_TOP))
            }
            // Turned as far as the car's rotation range: half of it at full lock.
            Dial::Steering => Quat::from_rotation_y(
                car.controls.steer * (car.setup.build.chassis().wheel_range / 2.0).to_radians(),
            ),
        };
        *transform = part.mount * Transform::from_rotation(turn) * part.local;
    }
}
