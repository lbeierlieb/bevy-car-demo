//! Low-poly interior for the driver view: dashboard, a steering wheel that turns with the
//! front wheels, and the instrument cluster fitted (`cluster.rs`: a part, drawn here from
//! its look) in the standard slot (`SLOT`), its needles live and its indicator arrows
//! blinking, all placed by the driver's eyes; under a roof, its lining and a stand-in
//! rear-view mirror (a block, hidden once the car's model shows it has one of its own:
//! `mirrors`). It sits inside the opaque body, so it's only seen from the driver's seat
//! (as are the body's pillars).

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::body::{Body, Wheels};
use crate::car::Car;
use crate::cluster::{Cluster, Dials, Look, Rgb, SLOT_HEIGHT, SLOT_WIDTH};
use crate::looks::Motion;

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
        // After the client's despawns (in `car::Placed`): `add_interior` and `fit_cluster`
        // add to our car.
        app.add_systems(
            Update,
            (
                add_interior.after(crate::car::Placed),
                fit_cluster.after(crate::car::Placed),
                // (After the stand-in is spawned.)
                hide_stand_in.after(add_interior),
                (move_dials, light_arrows),
            ),
        );
    }
}

#[derive(Clone, Copy)]
enum Dial {
    /// A cluster's rev counter or speedometer: the needle's sweep (rad).
    Tach(f32),
    Speedo(f32),
    Steering,
}

/// A part that turns with a dial of the car `car`: posed as `mount * turn * local` in its
/// parent's frame (the car's, or the cluster's slot).
#[derive(Component)]
struct DialPart {
    car: Entity,
    dial: Dial,
    mount: Transform,
    local: Transform,
}

/// An indicator arrow lit (shown while its side blinks lit): the car, and its side (0
/// left).
#[derive(Component)]
struct Arrow {
    car: Entity,
    side: usize,
}

/// The stand-in rear-view mirror of the car `0` (for a model without one of its own).
#[derive(Component)]
struct StandIn(Entity);

/// Our car's model has been looked at for a rear-view mirror of its own.
#[derive(Component)]
struct ModelLooked;

/// Hides the stand-in rear-view mirror of a car whose model has one of its own, once its
/// model has come (looked at once a car).
fn hide_stand_in(
    mut commands: Commands,
    cars: Query<(Entity, &Car), Without<ModelLooked>>,
    mut stand_ins: Query<(&StandIn, &mut Visibility)>,
) {
    for (entity, car) in &cars {
        let fingerprint = car.setup.build.chassis().body.model;
        let Some(model) = crate::body::model::Model::get(fingerprint) else {
            continue;
        };
        if model.has_interior_mirror() {
            for (stand_in, mut visibility) in &mut stand_ins {
                if stand_in.0 == entity {
                    visibility.set_if_neq(Visibility::Hidden);
                }
            }
        }
        commands.entity(entity).try_insert(ModelLooked);
    }
}

/// The cluster drawn in a car's slot: its part's definition (none: the slot is empty) and
/// the entity its pieces hang from.
#[derive(Component)]
struct ClusterShown {
    def: Option<usize>,
    root: Entity,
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

/// A needle's angle (rad, counter-clockwise from the face's +x) for a reading from 0 to
/// 1 on a dial sweeping `sweep` (rad) clockwise, the middle of its sweep straight up.
fn needle_angle(fraction: f32, sweep: f32) -> f32 {
    FRAC_PI_2 + sweep / 2.0 - sweep * fraction.clamp(0.0, 1.0)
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
    let mirror = lit(Color::srgb(0.5, 0.55, 0.6));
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
            // Under a roof: its lining and the stand-in rear-view mirror.
            if let Some((lining, mirror_at)) = &roof {
                fixed(Transform::IDENTITY, lining, &headliner);
                parent.spawn((
                    block(*mirror_at, Vec3::new(0.12, 0.035, 0.012)),
                    Mesh3d(cube.clone()),
                    MeshMaterial3d(mirror.clone()),
                    NotShadowCaster,
                    StandIn(entity),
                ));
            }
            // Steering wheel: rim, hub, and three spokes.
            let wheel = wheel_mount(eye);
            let mut dial = |local: Transform, mesh: &Handle<Mesh>, material: &Handle<_>| {
                parent.spawn((
                    DialPart {
                        car: entity,
                        dial: Dial::Steering,
                        mount: wheel,
                        local,
                    },
                    wheel * local,
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    NotShadowCaster,
                ));
            };
            dial(Transform::IDENTITY, &rim, &trim);
            dial(Transform::IDENTITY, &hub, &plastic);
            for local in [
                block(Vec3::ZERO, Vec3::new(0.25, 0.012, 0.025)),
                block(Vec3::new(0.0, 0.0, 0.065), Vec3::new(0.025, 0.012, 0.12)),
            ] {
                dial(local, &cube, &plastic);
            }
        });
    }
}

/// Draws the cluster fitted to our car in its slot, again whenever another is fitted (a
/// shop's work rebuilds the car in place unless its `CarBuild` changes), none while the
/// slot is empty (the slot's face shows then).
fn fit_cluster(
    mut commands: Commands,
    cars: Query<(Entity, &Car, Option<&ClusterShown>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, car, shown) in &cars {
        let catalogue = &car.setup.build.catalogue;
        let item = car
            .setup
            .car
            .fitted(catalogue, crate::items::Kind::Cluster)
            .next();
        let def = item.map(|item| item.def);
        if shown.is_some_and(|shown| shown.def == def) {
            continue;
        }
        if let Some(shown) = shown {
            commands.entity(shown.root).try_despawn();
        }
        let cluster = Cluster::of(catalogue, &car.setup.car);
        let mount = slot_mount(car.setup.eye);
        let mut root = Entity::PLACEHOLDER;
        commands.entity(entity).with_children(|parent| {
            let mut slot = parent.spawn((mount, Visibility::default()));
            root = slot.id();
            slot.with_children(|slot| match cluster {
                Some(cluster) => {
                    draw(slot, entity, cluster, &mut meshes, &mut materials);
                }
                // An empty slot: its dark face.
                None => {
                    let face = unlit(&mut materials, [10, 10, 11]);
                    slot.spawn(piece(
                        panel(&mut meshes),
                        face,
                        Transform::from_xyz(0.0, 0.0, -2.0 * LAYER),
                    ));
                }
            });
        });
        commands
            .entity(entity)
            .try_insert(ClusterShown { def, root });
    }
}

/// A gauge's piece: unlit, so it stays readable in the cabin's shadow.
fn unlit(materials: &mut Assets<StandardMaterial>, [r, g, b]: Rgb) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::srgb_u8(r, g, b),
        unlit: true,
        ..default()
    })
}

fn piece(
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    transform: Transform,
) -> impl Bundle {
    (
        transform,
        Mesh3d(mesh),
        MeshMaterial3d(material),
        NotShadowCaster,
    )
}

/// The slot's face, a thin plate.
fn panel(meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
    meshes.add(Cuboid::new(SLOT_WIDTH, SLOT_HEIGHT, THIN))
}

/// `cluster`'s pieces in its slot (`slot`'s frame: x right, y up, +z at the driver).
fn draw(
    slot: &mut ChildSpawnerCommands,
    car: Entity,
    cluster: &Cluster,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let Look::Dials(dials) = &cluster.look;
    let dials = dials.clone().within_slot();
    let mut paint = |rgb: Rgb| unlit(materials, rgb);
    let (panel_paint, bezel, inner, face, marks, red, needle, cap, arrow) = (
        paint(dials.panel),
        paint(dials.bezel),
        paint(dials.bezel_inner),
        paint(dials.face),
        paint(dials.marks),
        paint(dials.red),
        paint(dials.needle),
        paint(dials.cap),
        paint(dials.arrow),
    );
    // An arrow unlit: its colour three quarters of the way to the panel's.
    let dark = paint(std::array::from_fn(|i| {
        ((u16::from(dials.arrow[i]) + 3 * u16::from(dials.panel[i])) / 4) as u8
    }));
    let at = |x: f32, y: f32, z: f32| Transform::from_xyz(x, y, z);
    slot.spawn(piece(
        panel(meshes),
        panel_paint,
        at(0.0, 0.0, -2.0 * LAYER - THIN / 2.0),
    ));

    let sweep = dials.sweep.to_radians();
    let cap_disc = meshes.add(
        Circle::new((2.0 * dials.needle_width).max(0.004))
            .mesh()
            .resolution(12),
    );
    for speedo in [false, true] {
        let [x, radius] = if speedo {
            dials.speed_dial
        } else {
            dials.rev_dial
        };
        let split = radius + 0.45 * dials.bezel_width;
        let inner_ring = Annulus::new(radius - 0.002, split).mesh().resolution(32);
        let outer_ring = (Annulus::new(split, radius + dials.bezel_width.max(0.001)))
            .mesh()
            .resolution(32);
        let disc = Circle::new(radius).mesh().resolution(32);
        slot.spawn(piece(
            meshes.add(outer_ring),
            bezel.clone(),
            at(x, 0.0, -LAYER),
        ));
        slot.spawn(piece(
            meshes.add(inner_ring),
            inner.clone(),
            at(x, 0.0, -LAYER),
        ));
        slot.spawn(piece(meshes.add(disc), face.clone(), at(x, 0.0, 0.0)));
        let (white, reds) = scale(&dials, cluster, speedo, radius);
        slot.spawn(piece(meshes.add(white), marks.clone(), at(x, 0.0, LAYER)));
        slot.spawn(piece(meshes.add(reds), red.clone(), at(x, 0.0, LAYER)));
        // The needle, from behind the hub (its tail) to near the scale.
        let (length, tail) = (0.9 * radius, dials.needle_tail * radius);
        let local = Transform::from_xyz((length - tail) / 2.0, 0.0, 2.0 * LAYER + THIN)
            .with_scale(Vec3::new(length + tail, dials.needle_width, THIN));
        let mount = at(x, 0.0, 0.0);
        let dial = if speedo {
            Dial::Speedo(sweep)
        } else {
            Dial::Tach(sweep)
        };
        slot.spawn((
            DialPart {
                car,
                dial,
                mount,
                local,
            },
            piece(
                meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
                needle.clone(),
                mount
                    * Transform::from_rotation(Quat::from_rotation_z(needle_angle(0.0, sweep)))
                    * local,
            ),
        ));
        slot.spawn(piece(
            cap_disc.clone(),
            cap.clone(),
            at(x, 0.0, 3.0 * LAYER),
        ));
    }
    // The indicator arrows: each dark on the panel, and lit over it while it blinks.
    for side in 0..2 {
        let mirror = if side == 0 { -1.0 } else { 1.0 };
        let shape = meshes.add(arrow_mesh(dials.arrow_size, mirror));
        let (x, y) = (mirror * dials.arrows[0], dials.arrows[1]);
        slot.spawn(piece(shape.clone(), dark.clone(), at(x, y, -LAYER)));
        slot.spawn((
            Arrow { car, side },
            piece(shape, arrow.clone(), at(x, y, 0.0)),
            Visibility::Hidden,
        ));
    }
}

/// A flat mesh facing +z of `quads` (each four corners round its edge, either way; a
/// triangle's last corner twice).
fn flat_mesh(quads: &[[Vec2; 4]]) -> Mesh {
    let positions: Vec<Vec3> = (quads.iter())
        .flat_map(|quad| {
            // Counter-clockwise seen from +z (the shoelace's sign).
            let area: f32 = (0..4).map(|i| quad[i].perp_dot(quad[(i + 1) % 4])).sum();
            let mut quad = *quad;
            if area < 0.0 {
                quad.reverse();
            }
            quad
        })
        .map(|p| p.extend(0.0))
        .collect();
    let normals = vec![Vec3::Z; positions.len()];
    let indices = (0..quads.len() as u32)
        .flat_map(|q| [4 * q, 4 * q + 1, 4 * q + 2, 4 * q, 4 * q + 2, 4 * q + 3])
        .collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices))
}

/// A stroke from `a` to `b`, `width` wide, reaching half its width past both ends (so
/// strokes meeting at a corner join).
fn stroke(a: Vec2, b: Vec2, width: f32) -> [Vec2; 4] {
    let along = (b - a).normalize_or_zero() * width / 2.0;
    let side = along.perp();
    let (a, b) = (a - along, b + along);
    [a - side, b - side, b + side, a + side]
}

/// An arrow pointing right (`mirror` 1) or left (-1), `size` long: a head and a shaft.
fn arrow_mesh(size: f32, mirror: f32) -> Mesh {
    let p = |x: f32, y: f32| Vec2::new(mirror * x * size, y * size);
    let head = [p(0.5, 0.0), p(0.0, 0.45), p(0.0, -0.45), p(0.0, -0.45)];
    let shaft = [p(-0.5, -0.17), p(0.02, -0.17), p(0.02, 0.17), p(-0.5, 0.17)];
    flat_mesh(&[head, shaft])
}

/// A dial's ticks and numerals (in its marks' colour) and its red band with the ticks in
/// it (red), about its centre: the speedometer's (`speedo`) or the rev counter's, of
/// `radius`.
fn scale(dials: &Dials, cluster: &Cluster, speedo: bool, radius: f32) -> (Mesh, Mesh) {
    let sweep = dials.sweep.to_radians();
    // The steps: ticks, numerals, the top; the red band's start (a share).
    let (tick, number, top, red) = if speedo {
        let top = f32::from(cluster.speedo);
        (
            f32::from(dials.speedo_ticks),
            f32::from(dials.speedo_numbers),
            top,
            2.0,
        )
    } else {
        (
            1000.0,
            1000.0,
            f32::from(cluster.revs),
            cluster.red_reading(),
        )
    };
    let label = |value: f32| {
        if speedo {
            format!("{}", value.round() as u32)
        } else {
            format!("{}", (value / 1000.0).round() as u32)
        }
    };
    let steps = if dials.minor_ticks { 2.0 } else { 1.0 };
    let (mut white, mut reds) = (Vec::new(), Vec::new());
    let ticks = (top / tick * steps).round() as u32;
    for k in 0..=ticks {
        let value = k as f32 * tick / steps;
        let fraction = value / top;
        let (sin, cos) = crate::maths::sin_cos(needle_angle(fraction, sweep));
        let out = Vec2::new(cos, sin);
        let major = k % steps as u32 == 0;
        let (length, width) = if major {
            (0.18 * radius, 0.05 * radius)
        } else {
            (0.09 * radius, 0.035 * radius)
        };
        let quad = stroke(out * (0.92 * radius - length), out * (0.92 * radius), width);
        if fraction >= red - 1e-3 {
            reds.push(quad);
        } else {
            white.push(quad);
        }
    }
    // The red band, round the scale's edge from the red's start to the top.
    if red < 1.0 {
        let (from, to) = (needle_angle(1.0, sweep), needle_angle(red, sweep));
        let n = ((to - from) / 0.08).ceil().max(1.0) as u32;
        let (r0, r1) = (0.93 * radius, 0.99 * radius);
        for i in 0..n {
            let a = from + (to - from) * i as f32 / n as f32;
            let b = from + (to - from) * (i + 1) as f32 / n as f32;
            let (sa, ca) = crate::maths::sin_cos(a);
            let (sb, cb) = crate::maths::sin_cos(b);
            let (ua, ub) = (Vec2::new(ca, sa), Vec2::new(cb, sb));
            reds.push([ua * r0, ua * r1, ub * r1, ub * r0]);
        }
    }
    // The numerals upright, inside the ticks, as tall as the room between them allows.
    let count = (top / number).floor() as u32;
    let widest = label(count as f32 * number).len() as f32;
    let room = 0.6 * radius * sweep * number / top;
    let height = (0.15 * radius).min(room / (0.75 * widest));
    let place = 0.92 * radius - 0.18 * radius - 0.8 * height - 0.04 * radius;
    for k in 0..=count {
        let value = k as f32 * number;
        let (sin, cos) = crate::maths::sin_cos(needle_angle(value / top, sweep));
        // Pulled in further where the numeral lies across the radius.
        let text = label(value);
        let half = Vec2::new(0.5 * text_width(&text) * height, 0.5 * height);
        let reach = place - (half.x * cos.abs() + half.y * sin.abs()) + 0.5 * height;
        white.extend(numerals(&text, Vec2::new(cos, sin) * reach, height));
    }
    (flat_mesh(&white), flat_mesh(&reds))
}

/// How wide `text` is in the stroke font, in numerals' heights.
fn text_width(text: &str) -> f32 {
    let n = text.chars().count() as f32;
    0.55 * n + 0.2 * (n - 1.0).max(0.0)
}

/// The strokes of `text` (digits) `height` tall, centred on `centre`.
fn numerals(text: &str, centre: Vec2, height: f32) -> Vec<[Vec2; 4]> {
    let width = 0.12 * height;
    let mut quads = Vec::new();
    let start = centre - Vec2::new(text_width(text) * height, height) / 2.0;
    for (i, c) in text.chars().enumerate() {
        let origin = start + Vec2::X * (i as f32 * 0.75 * height);
        for line in glyph(c) {
            for pair in line.windows(2) {
                let p = |q: [f32; 2]| origin + Vec2::new(q[0] * 0.55 / 0.6, q[1]) * height;
                quads.push(stroke(p(pair[0]), p(pair[1]), width));
            }
        }
    }
    quads
}

/// A digit's strokes (polylines in a box 0.6 wide and 1 tall, y up): a small stroke
/// font, so numerals are meshes like the ticks (no text rendering in the scene).
fn glyph(c: char) -> Vec<Vec<[f32; 2]>> {
    let ring = |cx: f32, cy: f32, rx: f32, ry: f32| {
        (0..=16)
            .map(|k| {
                let (s, co) = crate::maths::sin_cos(k as f32 / 16.0 * 2.0 * PI);
                [cx + rx * co, cy + ry * s]
            })
            .collect::<Vec<_>>()
    };
    let six = vec![vec![
        [0.52, 0.92],
        [0.32, 1.0],
        [0.14, 0.9],
        [0.03, 0.6],
        [0.03, 0.3],
        [0.12, 0.06],
        [0.3, 0.0],
        [0.5, 0.08],
        [0.58, 0.28],
        [0.5, 0.5],
        [0.3, 0.57],
        [0.1, 0.48],
        [0.03, 0.3],
    ]];
    match c {
        '0' => vec![ring(0.3, 0.5, 0.28, 0.5)],
        '1' => vec![vec![[0.12, 0.78], [0.36, 1.0], [0.36, 0.0]]],
        '2' => vec![vec![
            [0.04, 0.78],
            [0.14, 0.95],
            [0.32, 1.0],
            [0.5, 0.93],
            [0.57, 0.75],
            [0.5, 0.56],
            [0.03, 0.0],
            [0.6, 0.0],
        ]],
        '3' => vec![vec![
            [0.04, 0.9],
            [0.3, 1.0],
            [0.52, 0.9],
            [0.54, 0.68],
            [0.3, 0.55],
            [0.56, 0.42],
            [0.58, 0.16],
            [0.32, 0.0],
            [0.03, 0.1],
        ]],
        '4' => vec![vec![[0.46, 0.0], [0.46, 1.0], [0.02, 0.3], [0.6, 0.3]]],
        '5' => vec![vec![
            [0.56, 1.0],
            [0.1, 1.0],
            [0.06, 0.56],
            [0.3, 0.62],
            [0.52, 0.52],
            [0.58, 0.28],
            [0.48, 0.06],
            [0.28, 0.0],
            [0.03, 0.1],
        ]],
        '6' => six,
        '7' => vec![vec![[0.0, 1.0], [0.6, 1.0], [0.2, 0.0]]],
        '8' => vec![ring(0.3, 0.76, 0.22, 0.24), ring(0.3, 0.27, 0.27, 0.27)],
        // A six turned over.
        '9' => six
            .into_iter()
            .map(|line| line.into_iter().map(|[x, y]| [0.6 - x, 1.0 - y]).collect())
            .collect(),
        _ => Vec::new(),
    }
}

fn move_dials(cars: Query<&Car>, mut parts: Query<(&DialPart, &mut Transform)>) {
    for (part, mut transform) in &mut parts {
        let Ok(car) = cars.get(part.car) else {
            continue;
        };
        let cluster = || Cluster::of(&car.setup.build.catalogue, &car.setup.car);
        let turn = match part.dial {
            Dial::Tach(sweep) => {
                let reading = cluster().map_or(0.0, |c| c.rev_reading(car.drivetrain.rpm));
                Quat::from_rotation_z(needle_angle(reading, sweep))
            }
            Dial::Speedo(sweep) => {
                let kmh = car.shaft_speed().abs() * 3.6;
                let reading = cluster().map_or(0.0, |c| c.speed_reading(kmh));
                Quat::from_rotation_z(needle_angle(reading, sweep))
            }
            // Turned as far as the car's rotation range: half of it at full lock.
            Dial::Steering => Quat::from_rotation_y(
                car.controls.steer * (car.setup.build.chassis().wheel_range / 2.0).to_radians(),
            ),
        };
        transform.set_if_neq(part.mount * Transform::from_rotation(turn) * part.local);
    }
}

/// Shows each indicator arrow while its side's indicator is on and lit in its blink (as
/// `night` lights the lamps).
fn light_arrows(
    time: Res<Time>,
    cars: Query<&Motion>,
    mut arrows: Query<(&Arrow, &mut Visibility)>,
) {
    let now = time.elapsed_secs_wrapped();
    for (arrow, mut visibility) in &mut arrows {
        let lit = cars.get(arrow.car).is_ok_and(|motion| {
            motion.lamps.indicators[arrow.side] && crate::night::blink_lit(now, arrow.car)
        });
        visibility.set_if_neq(if lit {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every digit has strokes, inside its box.
    #[test]
    fn the_numerals_are_drawn_in_their_box() {
        for c in "0123456789".chars() {
            let lines = glyph(c);
            assert!(!lines.is_empty(), "{c}");
            for [x, y] in lines.into_iter().flatten() {
                assert!(
                    (-0.01..=0.61).contains(&x) && (-0.01..=1.01).contains(&y),
                    "{c}"
                );
            }
        }
    }

    /// A needle sweeps clockwise from its lowest reading, the middle straight up.
    #[test]
    fn needles_sweep_clockwise_about_the_top() {
        let sweep = 270f32.to_radians();
        assert!((needle_angle(0.5, sweep) - FRAC_PI_2).abs() < 1e-6);
        assert!(needle_angle(0.0, sweep) > needle_angle(1.0, sweep));
        assert_eq!(needle_angle(2.0, sweep), needle_angle(1.0, sweep));
    }
}
