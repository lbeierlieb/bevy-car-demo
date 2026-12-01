//! The parents' gift: a player in the garage park's hall with no car at all (busted in a
//! heist, nothing in the garage) gets the server's start car from their parents. "Get a
//! free car" in the hall opens this scene: the parents' house, the car on its drive with
//! a big red bow on it and a card, "From Mum and Dad". "Drive it" asks the server
//! (`Stash::FreeCar`), which puts the car at the garage park's marker; once it's ours the
//! scene and the hall close and we're out in it.
//!
//! Like the other scenes it's high over the land (here 600 m over the garage park, on a
//! meadow of its own) and drawn from looks; there are no people in it (the game has none).

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, Stroke};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::body::Body;
use crate::camera::ChaseCamera;
use crate::car::{ActiveCar, Car, CarSetup};
use crate::catalogue::Current;
use crate::looks::{Looks, Motion};
use crate::menu::kit::{self, Panel, Place};
use crate::net::Connection;
use crate::net::protocol::ToServer;
use crate::owned::Stash;
use crate::shops::{AtShop, SceneBack, Shops};
use crate::terrain::Terrain;
use crate::trunk::car_name;

/// How far over the ground at the garage park the parents' house is (m).
const ABOVE: f32 = 600.0;
/// Where the camera looks (the car's middle) and from where (in front of it, to its left;
/// the house behind it), how far it swings and zooms.
const LOOK_AT: Vec3 = Vec3::new(0.3, 0.8, -0.3);
const EYE: Vec3 = Vec3::new(-3.6, 1.0, -5.6);
const VIEW_SWING: f32 = 1.3;
const ZOOM: std::ops::RangeInclusive<f32> = 0.45..=1.6;
/// The card: its size (m), how high its middle stands, and where (beside the car's right
/// front corner, out of its way).
const CARD: Vec2 = Vec2::new(0.56, 0.4);
const CARD_UP: f32 = 0.95;
const CARD_OUT: f32 = 0.7;
/// The ribbon's width and how far it stands off the body (m).
const RIBBON: f32 = 0.11;
const RIBBON_OFF: f32 = 0.012;
/// The house: its front (z), the garage behind the car, the house beside it (x), their
/// heights; the street's kerb (z).
const FRONT: f32 = 6.0;
const GARAGE: (f32, f32) = (-2.0, 2.2);
const HOUSE: (f32, f32) = (2.2, 12.2);
const STOREYS: f32 = 5.6;
const KERB: f32 = -10.0;

pub struct GiftPlugin;

impl Plugin for GiftPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Gift>()
            .add_systems(
                Update,
                (
                    enter,
                    (done, look.after(crate::camera::follow)).run_if(inside),
                )
                    .chain(),
            )
            .add_systems(EguiPrimaryContextPass, (card, window).run_if(inside));
    }
}

/// The scene, while it's up: asked for from the hall (`wanted`), where it is, the
/// camera's swing and zoom, the card's middle, right and up in the world, whether the car
/// was asked for, and (`out`) that it came: the hall is to let us out to it.
#[derive(Resource, Default)]
pub struct Gift {
    pub wanted: bool,
    pub inside: bool,
    pub out: bool,
    origin: Vec3,
    swing: f32,
    zoom: f32,
    eye: Option<Vec3>,
    card: [Vec3; 3],
    asked: bool,
}

fn inside(gift: Res<Gift>) -> bool {
    gift.inside
}

/// Everything in the scene, which goes when it closes.
#[derive(Component)]
struct AtParents;

/// The start car to look at (blank engine maps: the game never bakes in a scene).
fn start_car(catalogue: &Current) -> CarSetup {
    CarSetup::to_look_at(&catalogue.0, catalogue.start, 0)
}

/// Into the scene when the hall asks for it, at the garage park we're at.
fn enter(
    mut commands: Commands,
    mut gift: ResMut<Gift>,
    (shops, at): (Res<Shops>, Res<AtShop>),
    terrain: Res<Terrain>,
    catalogue: Option<Res<Current>>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) {
    if !std::mem::take(&mut gift.wanted) || gift.inside {
        return;
    }
    let (Some(catalogue), Some(marker)) = (
        catalogue,
        at.shop.and_then(|i| shops.list.get(i)).map(|p| p.marker),
    ) else {
        return;
    };
    let ground = terrain.sample(marker.x, marker.y).0;
    let setup = start_car(&catalogue);
    *gift = Gift {
        inside: true,
        origin: Vec3::new(marker.x, ground + ABOVE, marker.y),
        zoom: 1.0,
        ..default()
    };
    build(
        &mut commands,
        &mut gift,
        &setup,
        &mut meshes,
        &mut materials,
    );
}

/// Out of the scene, back to the hall (the car didn't come: back, or the server's gone).
fn close(commands: &mut Commands, gift: &mut Gift, things: &Query<Entity, With<AtParents>>) {
    for entity in things {
        commands.entity(entity).despawn();
    }
    *gift = Gift::default();
}

/// The car came (it's ours, built): out of the scene, and the hall lets us out to it. Or
/// we left the garage park (the server went): out.
fn done(
    mut commands: Commands,
    mut gift: ResMut<Gift>,
    things: Query<Entity, With<AtParents>>,
    at: Res<AtShop>,
    active: Res<ActiveCar>,
    cars: Query<&Car>,
) {
    let came = gift.asked && cars.iter().any(|car| car.index == active.0);
    if came || at.shop.is_none() {
        close(&mut commands, &mut gift, &things);
        gift.out = came;
    }
}

/// The camera looks at the car from in front of it, the house behind; drag swings it round
/// (within reason), the wheel zooms.
fn look(
    time: Res<Time>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut gift: ResMut<Gift>,
    mut cameras: Query<&mut Transform, With<ChaseCamera>>,
) {
    if buttons.pressed(MouseButton::Left) {
        let swing = gift.swing - motion.delta.x * 0.005;
        gift.swing = swing.clamp(-VIEW_SWING, VIEW_SWING);
    }
    let zoom = gift.zoom * (1.0 - 0.1 * scroll.delta.y.clamp(-3.0, 3.0));
    gift.zoom = zoom.clamp(*ZOOM.start(), *ZOOM.end());
    let target = gift.origin + LOOK_AT;
    let eye = target + Quat::from_rotation_y(gift.swing) * EYE * gift.zoom;
    let eye = eye.max(Vec3::new(f32::MIN, gift.origin.y + 0.3, f32::MIN));
    let ease = 1.0 - (-6.0 * time.delta_secs()).exp();
    let now = gift.eye.map_or(eye, |was| was.lerp(eye, ease));
    gift.eye = Some(now);
    for mut transform in &mut cameras {
        *transform = Transform::from_translation(now).looking_at(target, Vec3::Y);
    }
}

/// The top of the body at `x` behind the nose: the deck, or the cabin over it (m).
fn top(body: &Body, x: f32) -> f32 {
    let cabin = body.cabin.windows(2).find_map(|pair| {
        let ([x0, y0], [x1, y1]) = (pair[0], pair[1]);
        let (lo, hi) = (x0.min(x1), x0.max(x1));
        (x >= lo && x <= hi && hi > lo).then(|| y0 + (y1 - y0) * (x - x0) / (x1 - x0))
    });
    body.deck_height(x).max(cabin.unwrap_or(0.0))
}

/// The roof's middle (behind the nose), and how high it is there (m).
fn roof(body: &Body) -> (f32, f32) {
    let (first, last) = match (body.cabin.first(), body.cabin.last()) {
        (Some(a), Some(b)) if body.cabin.len() > 2 => (a[0], b[0]),
        _ => (body.length * 0.4, body.length * 0.6),
    };
    let x = (first + last) / 2.0;
    (x, top(body, x))
}

/// Spawns the scene's boxes and meshes, in its frame.
struct Builder<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    origin: Vec3,
    cube: Handle<Mesh>,
}

impl Builder<'_, '_, '_> {
    /// A box of `size` with its middle at `at`.
    fn block(&mut self, at: Vec3, size: Vec3, material: &Handle<StandardMaterial>) {
        let transform = Transform::from_translation(at).with_scale(size);
        self.put(&self.cube.clone(), material, transform);
    }

    /// A flat strip from `a` to `b`, `width` across (along `across`), `thick` thick.
    fn strip(
        &mut self,
        (a, b): (Vec3, Vec3),
        across: Vec3,
        (width, thick): (f32, f32),
        material: &Handle<StandardMaterial>,
    ) {
        let along = b - a;
        let length = along.length();
        if length < 1e-4 {
            return;
        }
        let x = along / length;
        let z = across.reject_from(x).normalize_or(Vec3::Z);
        let y = z.cross(x);
        let rotation = Quat::from_mat3(&Mat3::from_cols(x, y, z));
        let transform = Transform::from_translation((a + b) / 2.0)
            .with_rotation(rotation)
            .with_scale(Vec3::new(length + 0.004, thick, width));
        self.put(&self.cube.clone(), material, transform);
    }

    /// `mesh` where `transform` (in the scene's frame) puts it.
    fn put(
        &mut self,
        mesh: &Handle<Mesh>,
        material: &Handle<StandardMaterial>,
        mut transform: Transform,
    ) {
        transform.translation += self.origin;
        self.commands.spawn((
            AtParents,
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            transform,
        ));
    }
}

/// The scene: a meadow out to the haze, a street along the front with a pavement, a
/// picket fence with a gap for the drive, the parents' house (a garage behind the car, the
/// house beside it with windows, a door and a tiled roof), hedges, trees, flowers, two
/// neighbours' houses; the car on the drive with the ribbon and bow, and the card on a
/// stand beside it.
fn build(
    commands: &mut Commands,
    gift: &mut Gift,
    setup: &CarSetup,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mut material = |color: Color, roughness: f32| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: roughness,
            ..default()
        })
    };
    let grass = material(Color::srgb(0.27, 0.42, 0.15), 1.0);
    let lawn = material(Color::srgb(0.30, 0.48, 0.17), 1.0);
    let asphalt = material(Color::srgb(0.18, 0.18, 0.19), 0.9);
    let paving = material(Color::srgb(0.60, 0.55, 0.50), 0.85);
    let kerb = material(Color::srgb(0.70, 0.70, 0.68), 0.8);
    let line = material(Color::srgb(0.92, 0.92, 0.88), 0.8);
    let render = material(Color::srgb(0.93, 0.88, 0.76), 0.9);
    let neighbour = material(Color::srgb(0.82, 0.84, 0.86), 0.9);
    let tiles = material(Color::srgb(0.62, 0.22, 0.15), 0.8);
    let frame = material(Color::srgb(0.96, 0.96, 0.95), 0.5);
    let glass = material(Color::srgb(0.10, 0.14, 0.18), 0.1);
    let door = material(Color::srgb(0.20, 0.32, 0.22), 0.6);
    let garage_door = material(Color::srgb(0.85, 0.86, 0.87), 0.5);
    let picket = material(Color::srgb(0.97, 0.97, 0.96), 0.7);
    let hedge = material(Color::srgb(0.13, 0.28, 0.10), 1.0);
    let bark = material(Color::srgb(0.30, 0.22, 0.15), 1.0);
    let leaves = material(Color::srgb(0.18, 0.34, 0.12), 1.0);
    let ribbon = material(Color::srgb(0.80, 0.03, 0.05), 0.35);
    let card = material(Color::srgb(0.98, 0.97, 0.93), 0.9);
    let wood = material(Color::srgb(0.45, 0.32, 0.20), 0.8);
    let blooms = [
        material(Color::srgb(0.85, 0.20, 0.30), 0.8),
        material(Color::srgb(0.95, 0.80, 0.20), 0.8),
        material(Color::srgb(0.70, 0.45, 0.85), 0.8),
    ];
    let lamp = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        emissive: LinearRgba::rgb(3.0, 2.6, 1.8),
        unlit: true,
        ..default()
    });
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let mut b = Builder {
        commands,
        origin: gift.origin,
        cube,
    };

    // The ground: a meadow out to the haze, the lawn, the drive up to the garage and a
    // path to the door.
    b.block(
        Vec3::new(0.0, -0.06, 0.0),
        Vec3::new(2400.0, 0.1, 2400.0),
        &grass,
    );
    b.block(
        Vec3::new(-1.0, -0.005, (KERB + FRONT + 9.0) / 2.0),
        Vec3::new(30.0, 0.01, FRONT + 9.0 - KERB),
        &lawn,
    );
    let drive = (GARAGE.0 + 0.2, GARAGE.1 - 0.2);
    b.block(
        Vec3::new((drive.0 + drive.1) / 2.0, 0.0, (KERB + FRONT) / 2.0),
        Vec3::new(drive.1 - drive.0, 0.02, FRONT - KERB),
        &paving,
    );
    let door_x = (HOUSE.0 + HOUSE.1) / 2.0 + 1.5;
    b.block(
        Vec3::new(door_x, 0.0, (KERB + FRONT) / 2.0),
        Vec3::new(1.2, 0.02, FRONT - KERB),
        &paving,
    );
    // The street: a pavement, the kerb, the road with a dashed line.
    b.block(
        Vec3::new(0.0, 0.0, KERB - 1.2),
        Vec3::new(120.0, 0.04, 2.4),
        &paving,
    );
    b.block(
        Vec3::new(0.0, 0.0, KERB - 2.45),
        Vec3::new(120.0, 0.08, 0.15),
        &kerb,
    );
    b.block(
        Vec3::new(0.0, -0.04, KERB - 6.0),
        Vec3::new(120.0, 0.06, 7.0),
        &asphalt,
    );
    for k in 0..20 {
        let at = Vec3::new(-57.0 + 6.0 * k as f32, -0.005, KERB - 6.0);
        b.block(at, Vec3::new(3.0, 0.01, 0.12), &line);
    }

    // The fence along the pavement, a gap for the drive and the path.
    for (from, to) in [
        (-15.0, door_x - 0.8),
        (door_x + 0.8, drive.0 - 0.1),
        (drive.1 + 0.1, 13.0),
    ] {
        let n = ((to - from) / 0.16f32) as usize;
        for k in 0..=n {
            let x = from + (to - from) * k as f32 / n.max(1) as f32;
            b.block(
                Vec3::new(x, 0.45, KERB),
                Vec3::new(0.07, 0.9, 0.03),
                &picket,
            );
        }
        for y in [0.25, 0.7] {
            b.block(
                Vec3::new((from + to) / 2.0, y, KERB + 0.03),
                Vec3::new(to - from, 0.07, 0.03),
                &picket,
            );
        }
    }
    // Hedges along the sides.
    for x in [-15.5, 13.5] {
        b.block(
            Vec3::new(x, 0.7, (KERB + FRONT + 9.0) / 2.0),
            Vec3::new(0.9, 1.4, FRONT + 9.0 - KERB),
            &hedge,
        );
    }

    // The garage behind the car: walls, a flat roof, its door.
    let garage_mid = (GARAGE.0 + GARAGE.1) / 2.0;
    let garage_w = GARAGE.1 - GARAGE.0;
    b.block(
        Vec3::new(garage_mid, 1.45, FRONT + 3.0),
        Vec3::new(garage_w, 2.9, 6.0),
        &render,
    );
    b.block(
        Vec3::new(garage_mid, 2.95, FRONT + 3.0),
        Vec3::new(garage_w + 0.3, 0.12, 6.3),
        &frame,
    );
    b.block(
        Vec3::new(garage_mid, 1.1, FRONT - 0.02),
        Vec3::new(garage_w - 0.8, 2.2, 0.05),
        &garage_door,
    );
    for k in 0..6 {
        b.block(
            Vec3::new(garage_mid, 0.2 + 0.37 * k as f32, FRONT - 0.05),
            Vec3::new(garage_w - 0.8, 0.02, 0.02),
            &frame,
        );
    }
    // The house: two storeys, a roof of tiles (two slopes, the ridge along the front),
    // windows with white frames, the door with a lamp, flowers under the windows.
    let house_mid = (HOUSE.0 + HOUSE.1) / 2.0;
    let house_w = HOUSE.1 - HOUSE.0;
    let depth = 9.0;
    b.block(
        Vec3::new(house_mid, STOREYS / 2.0, FRONT + depth / 2.0),
        Vec3::new(house_w, STOREYS, depth),
        &render,
    );
    let pitch = 0.65f32;
    let slope = (depth / 2.0 + 0.5) / pitch.cos();
    for side in [-1.0f32, 1.0] {
        let tilt = Quat::from_rotation_x(side * pitch);
        let middle = Vec3::new(
            house_mid,
            STOREYS + (depth / 4.0 + 0.25) * pitch.tan(),
            FRONT + depth / 2.0 - side * (depth / 4.0 + 0.25),
        );
        b.put(
            &b.cube.clone(),
            &tiles,
            Transform::from_translation(middle)
                .with_rotation(tilt)
                .with_scale(Vec3::new(house_w + 0.6, 0.18, slope)),
        );
    }
    // The gables, filled under the roof.
    let ridge = (depth / 2.0) * pitch.tan();
    for x in [HOUSE.0 + 0.05, HOUSE.1 - 0.05] {
        for k in 0..6 {
            let h = ridge * (1.0 - k as f32 / 6.0);
            b.block(
                Vec3::new(x, STOREYS + h / 2.0, FRONT + depth / 2.0),
                Vec3::new(0.1, h, depth * (k as f32 + 1.0) / 6.0),
                &render,
            );
        }
    }
    let windows = [1.8, 4.4, 7.8].map(|x| HOUSE.0 + x);
    for storey in 0..2 {
        let y = 1.5 + 2.8 * storey as f32;
        for &x in &windows {
            if storey == 0 && (x - door_x).abs() < 1.0 {
                continue;
            }
            b.block(
                Vec3::new(x, y, FRONT - 0.03),
                Vec3::new(1.2, 1.3, 0.06),
                &frame,
            );
            b.block(
                Vec3::new(x, y, FRONT - 0.07),
                Vec3::new(1.0, 1.1, 0.04),
                &glass,
            );
            b.block(
                Vec3::new(x, y, FRONT - 0.09),
                Vec3::new(0.06, 1.1, 0.02),
                &frame,
            );
        }
    }
    b.block(
        Vec3::new(door_x, 1.1, FRONT - 0.03),
        Vec3::new(1.15, 2.25, 0.06),
        &frame,
    );
    b.block(
        Vec3::new(door_x, 1.05, FRONT - 0.07),
        Vec3::new(0.95, 2.1, 0.05),
        &door,
    );
    b.block(
        Vec3::new(door_x, 0.08, FRONT - 0.5),
        Vec3::new(1.6, 0.16, 0.9),
        &paving,
    );
    b.block(
        Vec3::new(door_x + 0.85, 2.0, FRONT - 0.08),
        Vec3::new(0.14, 0.22, 0.12),
        &lamp,
    );
    let bloom = meshes.add(Sphere::new(0.13));
    for k in 0..18 {
        let x = HOUSE.0 + 0.5 + 0.5 * k as f32;
        if (x - door_x).abs() < 1.1 {
            continue;
        }
        let at = Vec3::new(x, 0.16, FRONT - 0.45 - 0.12 * (k % 2) as f32);
        b.put(&bloom, &blooms[k % 3], Transform::from_translation(at));
    }

    // The neighbours' houses, past the hedges.
    for (x, w) in [(-27.0, 10.0), (24.0, 11.0)] {
        b.block(
            Vec3::new(x, STOREYS / 2.0, FRONT + 4.5),
            Vec3::new(w, STOREYS, 9.0),
            &neighbour,
        );
        b.block(
            Vec3::new(x, STOREYS + 0.9, FRONT + 4.5),
            Vec3::new(w + 0.5, 1.8, 7.0),
            &tiles,
        );
    }

    // Trees in the garden and round the meadow.
    let trunk = meshes.add(Cylinder::new(0.18, 3.0));
    let crown = meshes.add(Sphere::new(2.0));
    let trees = [
        (-12.5, -6.0, 1.0),
        (9.0, -5.0, 1.2),
        (-9.0, 2.0, 0.9),
        (-30.0, -25.0, 1.3),
        (-14.0, -32.0, 1.1),
        (20.0, -30.0, 1.0),
        (34.0, -14.0, 1.2),
        (-38.0, 4.0, 1.0),
        (40.0, 22.0, 1.3),
        (0.0, 30.0, 1.4),
    ];
    for (x, z, size) in trees {
        let at = Vec3::new(x, 0.0, z);
        b.put(
            &trunk,
            &bark,
            Transform::from_translation(at + Vec3::Y * 1.5 * size).with_scale(Vec3::splat(size)),
        );
        b.put(
            &crown,
            &leaves,
            Transform::from_translation(at + Vec3::Y * 4.2 * size)
                .with_scale(Vec3::new(1.0, 1.2, 1.0) * size),
        );
    }

    // The car, its engine off, and the ribbon round it: along the middle from nose to
    // tail and across the roof down both sides, a bow on the roof.
    let looks = Looks::of(setup);
    let mut motion = Motion::default();
    for (corner, wheel) in motion.wheels.iter_mut().enumerate() {
        wheel.theta = looks.axles[corner / 2].geometry.design_angle();
    }
    b.commands.spawn((
        AtParents,
        Transform::from_translation(gift.origin - looks.body_offset),
        looks,
        motion,
    ));
    let chassis = setup.build.chassis();
    let (body, wheels) = (&chassis.body, chassis.wheels());
    let z = |x: f32| body.z(x, &wheels);
    let n = 40;
    let along: Vec<Vec3> = (0..=n)
        .map(|k| {
            let x = (0.08 + (body.length - 0.16) * k as f32 / n as f32).clamp(0.0, body.length);
            Vec3::new(0.0, top(body, x) + RIBBON_OFF, z(x))
        })
        .collect();
    for pair in along.windows(2) {
        b.strip((pair[0], pair[1]), Vec3::X, (RIBBON, 0.006), &ribbon);
    }
    let (roof_x, roof_y) = roof(body);
    let roof_z = z(roof_x);
    let side = body.half_width(roof_x) + RIBBON_OFF;
    let up = body.cabin_half_width(roof_x).min(side) * body.tumblehome.clamp(0.5, 1.0);
    let deck = body.deck_height(roof_x);
    let low = body.floor + 0.12;
    let across = [
        Vec3::new(-side, low, roof_z),
        Vec3::new(-side, deck, roof_z),
        Vec3::new(-up, roof_y + RIBBON_OFF, roof_z),
        Vec3::new(up, roof_y + RIBBON_OFF, roof_z),
        Vec3::new(side, deck, roof_z),
        Vec3::new(side, low, roof_z),
    ];
    for pair in across.windows(2) {
        b.strip((pair[0], pair[1]), Vec3::Z, (RIBBON, 0.006), &ribbon);
    }
    // The bow: two loops leaning out, the knot, two tails lying on the roof.
    let knot = Vec3::new(0.0, roof_y + 0.06, roof_z);
    let loop_mesh = meshes.add(Torus::new(0.13, 0.22));
    for s in [-1.0f32, 1.0] {
        let turn =
            Quat::from_rotation_z(s * 0.5) * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        b.put(
            &loop_mesh,
            &ribbon,
            Transform::from_translation(knot + Vec3::new(s * 0.24, 0.15, 0.0))
                .with_rotation(turn)
                .with_scale(Vec3::new(1.15, 0.5, 0.85)),
        );
        b.strip(
            (
                knot + Vec3::new(s * 0.03, -0.03, 0.0),
                knot + Vec3::new(s * 0.22, -0.05, 0.28),
            ),
            Vec3::Z.cross(Vec3::Y),
            (0.09, 0.006),
            &ribbon,
        );
    }
    b.put(
        &meshes.add(Sphere::new(0.07)),
        &ribbon,
        Transform::from_translation(knot + Vec3::Y * 0.03).with_scale(Vec3::new(1.0, 0.8, 1.0)),
    );

    // The card on a little wooden stand beside the right front corner, turned towards the
    // camera.
    let nose = z(0.0);
    let at = Vec3::new(body.width / 2.0 + CARD_OUT, 0.0, nose - 0.2);
    let eye = LOOK_AT + EYE;
    let facing = Vec3::new(eye.x - at.x, 0.0, eye.z - at.z).normalize_or(Vec3::NEG_Z);
    let yaw = Quat::from_rotation_arc(Vec3::NEG_Z, facing);
    let lean = Quat::from_rotation_x(0.2);
    let middle = at + Vec3::Y * CARD_UP;
    b.put(
        &b.cube.clone(),
        &wood,
        Transform::from_translation(at + Vec3::Y * (CARD_UP - 0.1) / 2.0).with_scale(Vec3::new(
            0.04,
            CARD_UP - 0.1,
            0.04,
        )),
    );
    b.put(
        &b.cube.clone(),
        &wood,
        Transform::from_translation(middle - yaw * Vec3::Y * (CARD.y / 2.0 + 0.01))
            .with_rotation(yaw)
            .with_scale(Vec3::new(CARD.x + 0.04, 0.03, 0.06)),
    );
    b.put(
        &b.cube.clone(),
        &card,
        Transform::from_translation(middle)
            .with_rotation(yaw * lean)
            .with_scale(Vec3::new(CARD.x, CARD.y, 0.01)),
    );
    let right = yaw * Vec3::NEG_X;
    let face = yaw * lean;
    gift.card = [
        gift.origin + middle + face * Vec3::NEG_Z * 0.006,
        right,
        face * Vec3::Y,
    ];
    b.commands.spawn((
        AtParents,
        PointLight {
            intensity: 100_000.0,
            range: 12.0,
            ..default()
        },
        Transform::from_translation(gift.origin + Vec3::new(door_x + 0.85, 2.2, FRONT - 1.0)),
    ));
}

/// The card, painted where it stands: "For you!" and "From Mum and Dad", a heart between.
fn card(
    mut contexts: EguiContexts,
    gift: Res<Gift>,
    cameras: Query<(&Camera, &GlobalTransform), With<ChaseCamera>>,
) -> Result {
    let Ok((camera, eye)) = cameras.single() else {
        return Ok(());
    };
    let [middle, right, up] = gift.card;
    // Only from in front.
    if (eye.translation() - middle)
        .normalize()
        .dot(right.cross(up))
        < 0.15
    {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let project = |u: f32, v: f32| {
        let at = middle + right * (u - 0.5) * CARD.x - up * (v - 0.5) * CARD.y;
        camera
            .world_to_viewport(eye, at)
            .ok()
            .map(|p| crate::menu::to_points(ctx, p))
    };
    let painter = ctx.layer_painter(egui::LayerId::background());
    let ink = Color32::from_rgb(150, 20, 30);
    let text = |u: f32, v: f32, size: f32, words: &str, italic: bool| {
        let (Some(at), Some(below)) = (project(u, v), project(u, v + size)) else {
            return;
        };
        let size = crate::menu::scene_text(at.distance(below));
        let font = if italic {
            FontId::new(size, egui::FontFamily::Name(crate::menu::MEDIUM.into()))
        } else {
            FontId::proportional(size)
        };
        painter.text(at, Align2::CENTER_CENTER, words, font, ink);
    };
    text(0.5, 0.22, 0.2, "For you!", true);
    text(0.5, 0.7, 0.14, "From Mum and Dad", false);
    // A heart: two dots and a point, between the lines.
    let (Some(l), Some(r), Some(p)) =
        (project(0.46, 0.42), project(0.54, 0.42), project(0.5, 0.53))
    else {
        return Ok(());
    };
    let radius = l.distance(r) * 0.55;
    painter.circle_filled(l, radius, ink);
    painter.circle_filled(r, radius, ink);
    let side = (r - l).normalized() * radius;
    painter.add(egui::Shape::convex_polygon(
        vec![
            l - side + egui::vec2(0.0, radius * 0.3),
            r + side + egui::vec2(0.0, radius * 0.3),
            p,
        ],
        ink,
        Stroke::NONE,
    ));
    Ok(())
}

/// The window on the right: what it is, and "Drive it" (asking the server; then waiting
/// for the car). Back goes back to the hall, unless the car's asked for.
fn window(
    mut commands: Commands,
    mut contexts: EguiContexts,
    mut gift: ResMut<Gift>,
    things: Query<Entity, With<AtParents>>,
    (connection, catalogue): (Option<ResMut<Connection>>, Option<Res<Current>>),
    mut back: ResMut<SceneBack>,
) -> Result {
    let (Some(mut connection), Some(catalogue)) = (connection, catalogue) else {
        return Ok(());
    };
    let out = back.take();
    // Refused (someone was quicker: a car came another way): ask again.
    if gift.asked && connection.refused.is_some() {
        gift.asked = false;
    }
    let name = car_name(&catalogue.0, &start_car(&catalogue).car);
    let mut drive = false;
    let asked = gift.asked;
    let ctx = contexts.ctx_mut()?;
    Panel::new("gift", "A present")
        .place(Place::Right)
        .width(400.0)
        .back((!asked).then_some("Back to your garage"))
        .choose(!asked)
        .show(ctx, |ui| {
            kit::note(
                ui,
                &format!(
                    "Your parents heard what happened. They don't want you stuck at home: \
                     the {name} on their drive is yours."
                ),
            );
            if asked {
                kit::note(ui, "Getting the keys…");
            } else {
                drive = kit::button(ui, "Drive it").clicked();
            }
            if let Some((why, _)) = &connection.refused {
                kit::note(ui, why);
            }
        });
    if drive {
        connection.refused = None;
        connection.say(&ToServer::Stash(Stash::FreeCar));
        gift.asked = true;
    }
    if out && !gift.asked {
        close(&mut commands, &mut gift, &things);
    }
    Ok(())
}
