//! The bank after the robbery: while a heist waits to start (its lobby, on the bank's
//! marker) the player looks round the banking hall it left behind, the window on the
//! right picking how much they took (`getaway`'s). No people (the game has none), the
//! aftermath only (the user's wish, 2026-11-28): counters with glass screens along the
//! left wall, the round vault door at the back swung open (deposit boxes pulled out
//! behind it), a red alarm light turning over it, money bags on a trolley (more of them
//! the more is taken) and banknotes all over the floor, a chair knocked over, a bag
//! dropped by the vault.
//!
//! Like the shops' scenes it's away from the land (under the bank's marker), drawn alone:
//! the driven car waits on the marker meanwhile (`Away`, its engine hushed), and robbing
//! it (the round starting) or leaving puts us back in it.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::heist::LOOT;
use super::lobby::you;
use super::round::{Game, Phase};
use crate::audio::EngineAudio;
use crate::camera::ChaseCamera;
use crate::car::{ActiveCar, Away, Car};
use crate::net::Connection;
use crate::terrain::Terrain;

/// How far under the ground at the bank's marker the hall is (m).
const DEPTH: f32 = 280.0;
/// The hall: half its width (x), its back wall (z, the vault behind it), its front wall,
/// its height (m).
const HALF_WIDTH: f32 = 8.0;
const BACK: f32 = 7.0;
const FRONT: f32 = -7.0;
const HEIGHT: f32 = 4.2;
/// The vault's doorway (half its width, its height) and the room behind it (half its
/// width, how deep, how high; m).
const DOORWAY: (f32, f32) = (1.3, 2.6);
const VAULT: (f32, f32, f32) = (3.0, 5.0, 3.0);
/// The vault door: its radius, thickness, and how far it's swung open (rad).
const DOOR_RADIUS: f32 = 1.25;
const DOOR_THICK: f32 = 0.45;
const DOOR_OPEN: f32 = -1.75;
/// The counters: their front (x), from and to (z), height and depth (m).
const COUNTER_X: f32 = -4.85;
const COUNTER_Z: (f32, f32) = (-4.0, 4.6);
const COUNTER_HIGH: f32 = 1.05;
const COUNTER_DEEP: f32 = 0.7;
/// The trolley: where it stands, how it's turned (rad), its deck (length, width, height).
const TROLLEY: Vec3 = Vec3::new(1.6, 0.0, 0.6);
const TROLLEY_TURN: f32 = 0.35;
const DECK: Vec3 = Vec3::new(1.3, 0.75, 0.38);
/// The bags on the trolley by how much is taken (`LOOT`'s steps); a deck holds six a
/// layer, two layers, the rest lie on the floor beside it.
const BAGS: [usize; LOOT.len()] = [1, 2, 3, 4, 5, 7, 8, 10, 12, 14, 16];
const ON_TROLLEY: usize = 12;
/// A bag's half sizes (m).
const BAG: Vec3 = Vec3::new(0.2, 0.24, 0.17);
/// The alarm light: where (over the doorway), how fast it turns (rad/s), how bright its
/// beams are.
const BEACON: Vec3 = Vec3::new(0.0, 3.35, BACK - 0.12);
const BEACON_TURN: f32 = 5.0;
const BEAM: f32 = 2_500_000.0;
/// The sign with the bank's name on the back wall, left of the vault: its middle, size.
const SIGN: Vec3 = Vec3::new(-4.6, 3.1, BACK - 0.06);
const SIGN_SIZE: Vec2 = Vec2::new(5.0, 0.75);
/// The camera: what it looks at and from where (the front right corner), how far it
/// swings and zooms, how far inside the walls it keeps (m).
const LOOK_AT: Vec3 = Vec3::new(-0.6, 1.1, 2.8);
const EYE: Vec3 = Vec3::new(5.2, 1.0, -8.0);
const VIEW_SWING: f32 = 0.9;
const ZOOM: std::ops::RangeInclusive<f32> = 0.45..=1.15;
const WALL_GAP: f32 = 0.3;

pub struct BankPlugin;

impl Plugin for BankPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Bank>()
            .add_systems(
                Update,
                (
                    enter_and_leave,
                    (bags, turn_beacon, look.after(crate::camera::follow)).run_if(inside),
                )
                    .chain()
                    .run_if(resource_exists::<Connection>),
            )
            .add_systems(EguiPrimaryContextPass, sign.run_if(inside));
    }
}

/// The scene, while it's up: where it is, the bank's name, how many bags are shown, the
/// camera's swing, zoom and where it is.
#[derive(Resource, Default)]
struct Bank {
    inside: bool,
    origin: Vec3,
    name: String,
    bags: Option<usize>,
    bag_mesh: Handle<Mesh>,
    bag_looks: [Handle<StandardMaterial>; 2],
    swing: f32,
    zoom: f32,
    eye: Option<Vec3>,
}

fn inside(bank: Res<Bank>) -> bool {
    bank.inside
}

/// Everything in the scene, which goes when it closes.
#[derive(Component)]
struct InBank;

/// The bags on the trolley (built again when the loot changes).
#[derive(Component)]
struct Bag;

/// The alarm light's turning part.
#[derive(Component)]
struct Beacon;

/// The loot picked, if we're in a heist's lobby (at the bank, before robbing it): the
/// event and how much.
fn waiting(connection: &Connection) -> Option<(u16, u32)> {
    you(connection)?;
    let round = connection.round.as_ref()?;
    match (&round.game, &round.phase) {
        (Game::Heist(settings), Phase::Lobby { .. }) => Some((round.event, settings.loot)),
        _ => None,
    }
}

/// Into the hall when a heist's lobby begins (we stopped on the bank), out of it when the
/// heist starts or we leave.
#[allow(clippy::too_many_arguments)]
fn enter_and_leave(
    mut commands: Commands,
    connection: Res<Connection>,
    mut bank: ResMut<Bank>,
    things: Query<Entity, With<InBank>>,
    terrain: Res<Terrain>,
    active: Res<ActiveCar>,
    cars: Query<&Car>,
    (mut away, mut audio): (ResMut<Away>, ResMut<EngineAudio>),
    mut cameras: Query<(&ChaseCamera, &mut Projection)>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) {
    let driving = cars.iter().any(|car| car.index == active.0);
    let wanted = waiting(&connection).filter(|_| driving);
    match (wanted, bank.inside) {
        (Some((event, _)), false) => {
            let Some(event) = connection.events.get(usize::from(event)) else {
                return;
            };
            let ground = terrain.sample(event.at.x, event.at.y).0;
            *bank = Bank {
                inside: true,
                origin: Vec3::new(event.at.x, ground - DEPTH, event.at.y),
                name: event.name.clone(),
                zoom: 1.0,
                ..default()
            };
            for (_, mut projection) in &mut cameras {
                if let Projection::Perspective(perspective) = &mut *projection {
                    (perspective.fov, perspective.near) = (0.9, 0.05);
                }
            }
            away.0 = true;
            audio.hushed = true;
            build(&mut commands, &mut bank, &mut meshes, &mut materials);
        }
        (None, true) => {
            for entity in &things {
                commands.entity(entity).despawn();
            }
            for (camera, mut projection) in &mut cameras {
                if let Projection::Perspective(perspective) = &mut *projection {
                    (perspective.fov, perspective.near) = camera.lens();
                }
            }
            *bank = Bank::default();
            away.0 = false;
            audio.hushed = false;
        }
        _ => {}
    }
}

/// A number from 0 to 1 for `k` (the same every time: the scene looks the same).
fn hash(k: u32) -> f32 {
    let mut x = k.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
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

    /// `mesh` where `transform` (in the scene's frame) puts it.
    fn put(
        &mut self,
        mesh: &Handle<Mesh>,
        material: &Handle<StandardMaterial>,
        mut transform: Transform,
    ) -> Entity {
        transform.translation += self.origin;
        self.commands
            .spawn((
                InBank,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                transform,
            ))
            .id()
    }
}

/// The hall, the vault, the counters, the trolley (its bags come in `bags`), the notes, the
/// alarm light, the lights.
fn build(
    commands: &mut Commands,
    bank: &mut Bank,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mut material = |color: Color, roughness: f32, metallic: f32| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: roughness,
            metallic,
            ..default()
        })
    };
    let stone = [
        material(Color::srgb(0.78, 0.76, 0.72), 0.25, 0.0),
        material(Color::srgb(0.60, 0.58, 0.55), 0.25, 0.0),
    ];
    let wall = material(Color::srgb(0.88, 0.86, 0.80), 0.85, 0.0);
    let skirting = material(Color::srgb(0.30, 0.28, 0.26), 0.6, 0.0);
    let ceiling = material(Color::srgb(0.92, 0.92, 0.90), 0.9, 0.0);
    let wood = material(Color::srgb(0.42, 0.26, 0.15), 0.55, 0.0);
    let marble = material(Color::srgb(0.90, 0.89, 0.86), 0.15, 0.0);
    let steel = material(Color::srgb(0.62, 0.64, 0.66), 0.3, 0.9);
    let dark_steel = material(Color::srgb(0.32, 0.34, 0.36), 0.35, 0.85);
    let brass = material(Color::srgb(0.78, 0.62, 0.30), 0.3, 0.9);
    let black = material(Color::srgb(0.05, 0.05, 0.06), 0.4, 0.0);
    let screen = material(Color::srgb(0.10, 0.16, 0.22), 0.1, 0.0);
    let paper = material(Color::srgb(0.95, 0.95, 0.93), 0.9, 0.0);
    let fabric = material(Color::srgb(0.18, 0.25, 0.40), 0.9, 0.0);
    let rubber = material(Color::srgb(0.08, 0.08, 0.08), 0.9, 0.0);
    let sign_board = material(Color::srgb(0.93, 0.94, 0.96), 0.5, 0.0);
    let canvas = material(Color::srgb(0.62, 0.56, 0.44), 0.95, 0.0);
    let canvas_dark = material(Color::srgb(0.48, 0.43, 0.33), 0.95, 0.0);
    let notes = [
        material(Color::srgb(0.55, 0.55, 0.60), 0.8, 0.0), // 5
        material(Color::srgb(0.80, 0.42, 0.38), 0.8, 0.0), // 10
        material(Color::srgb(0.45, 0.58, 0.80), 0.8, 0.0), // 20
        material(Color::srgb(0.90, 0.62, 0.35), 0.8, 0.0), // 50
        material(Color::srgb(0.45, 0.70, 0.48), 0.8, 0.0), // 100
    ];
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgba(0.75, 0.88, 0.92, 0.18),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.05,
        ..default()
    });
    let lamp = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        emissive: LinearRgba::rgb(2.5, 2.5, 2.3),
        unlit: true,
        ..default()
    });
    let red_glass = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 0.1, 0.05, 0.75),
        emissive: LinearRgba::rgb(6.0, 0.3, 0.2),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    let mirror = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.85, 0.8),
        emissive: LinearRgba::rgb(10.0, 1.0, 0.6),
        unlit: true,
        ..default()
    });
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    bank.bag_mesh = meshes.add(Sphere::new(1.0).mesh().uv(16, 10));
    bank.bag_looks = [canvas.clone(), canvas_dark.clone()];
    let mut b = Builder {
        commands,
        origin: bank.origin,
        cube,
    };
    let width = 2.0 * HALF_WIDTH;
    let length = BACK - FRONT;
    let middle_z = (BACK + FRONT) / 2.0;

    // The floor: big stone tiles in two shades, a chequer; the ceiling.
    let tile = 2.0;
    for i in 0..(width / tile) as i32 {
        for j in 0..(length / tile) as i32 {
            let x = -HALF_WIDTH + tile * (i as f32 + 0.5);
            let z = FRONT + tile * (j as f32 + 0.5);
            let shade = &stone[((i + j) % 2) as usize];
            b.block(
                Vec3::new(x, -0.05, z),
                Vec3::new(tile - 0.01, 0.1, tile - 0.01),
                shade,
            );
        }
    }
    b.block(
        Vec3::new(0.0, -0.06, middle_z),
        Vec3::new(width, 0.1, length),
        &skirting,
    );
    b.block(
        Vec3::new(0.0, HEIGHT + 0.05, middle_z),
        Vec3::new(width, 0.1, length),
        &ceiling,
    );
    // The walls, a dark skirting along their foot; the back wall round the doorway.
    for x in [-HALF_WIDTH, HALF_WIDTH] {
        b.block(
            Vec3::new(x, HEIGHT / 2.0, middle_z),
            Vec3::new(0.1, HEIGHT, length),
            &wall,
        );
        b.block(
            Vec3::new(x, 0.08, middle_z),
            Vec3::new(0.12, 0.16, length),
            &skirting,
        );
    }
    b.block(
        Vec3::new(0.0, HEIGHT / 2.0, FRONT),
        Vec3::new(width, HEIGHT, 0.1),
        &wall,
    );
    let (door_half, door_high) = DOORWAY;
    let side = HALF_WIDTH - door_half;
    for s in [-1.0f32, 1.0] {
        b.block(
            Vec3::new(s * (door_half + side / 2.0), HEIGHT / 2.0, BACK),
            Vec3::new(side, HEIGHT, 0.6),
            &wall,
        );
        b.block(
            Vec3::new(s * (door_half + side / 2.0), 0.08, BACK - 0.31),
            Vec3::new(side, 0.16, 0.02),
            &skirting,
        );
    }
    b.block(
        Vec3::new(0.0, (door_high + HEIGHT) / 2.0, BACK),
        Vec3::new(2.0 * door_half, HEIGHT - door_high, 0.6),
        &wall,
    );
    // The doorway's steel frame: a thick ring round it.
    let ring = meshes.add(Torus::new(DOOR_RADIUS + 0.02, DOOR_RADIUS + 0.22));
    b.put(
        &ring,
        &steel,
        Transform::from_translation(Vec3::new(0.0, door_high / 2.0, BACK - 0.32))
            .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
            .with_scale(Vec3::new(1.0, 1.6, 1.0)),
    );
    for s in [-1.0f32, 1.0] {
        b.block(
            Vec3::new(s * (door_half - 0.05), door_high / 2.0, BACK),
            Vec3::new(0.1, door_high, 0.62),
            &steel,
        );
    }
    b.block(
        Vec3::new(0.0, door_high - 0.05, BACK),
        Vec3::new(2.0 * door_half, 0.1, 0.62),
        &steel,
    );

    // The vault behind: steel walls, deposit boxes floor to ceiling on three sides (some
    // pulled out and left open), an emptied rack in the middle.
    let (vault_half, vault_deep, vault_high) = VAULT;
    let vault_mid = BACK + vault_deep / 2.0;
    b.block(
        Vec3::new(0.0, -0.05, vault_mid),
        Vec3::new(2.0 * vault_half, 0.1, vault_deep),
        &dark_steel,
    );
    b.block(
        Vec3::new(0.0, vault_high + 0.05, vault_mid),
        Vec3::new(2.0 * vault_half, 0.1, vault_deep),
        &dark_steel,
    );
    for s in [-1.0f32, 1.0] {
        b.block(
            Vec3::new(s * vault_half, vault_high / 2.0, vault_mid),
            Vec3::new(0.1, vault_high, vault_deep),
            &dark_steel,
        );
    }
    b.block(
        Vec3::new(0.0, vault_high / 2.0, BACK + vault_deep),
        Vec3::new(2.0 * vault_half, vault_high, 0.1),
        &dark_steel,
    );
    let (box_w, box_h) = (0.4, 0.3);
    let mut k = 0u32;
    let mut deposit = |b: &mut Builder, at: Vec3, out: Vec3, along: Vec3| {
        k += 1;
        let open = hash(k * 7 + 3) < 0.22;
        let pulled = if open { 0.25 + 0.2 * hash(k * 11) } else { 0.0 };
        let size = along.abs() * (box_w - 0.03) + Vec3::Y * (box_h - 0.03) + out.abs() * 0.04;
        b.block(at + out * (0.02 + pulled), size, &steel);
        b.block(at + out * 0.035 + Vec3::Y * 0.05, size * 0.3, &brass);
        if open {
            // The box drawn out: its sides, empty.
            b.block(
                at + out * (pulled / 2.0) - Vec3::Y * (box_h / 2.0 - 0.03),
                along.abs() * (box_w - 0.06) + Vec3::Y * 0.02 + out.abs() * pulled,
                &dark_steel,
            );
        }
    };
    let rows = ((vault_high - 0.2) / box_h) as i32;
    for s in [-1.0f32, 1.0] {
        let columns = ((vault_deep - 0.2) / box_w) as i32;
        for c in 0..columns {
            for r in 0..rows {
                let at = Vec3::new(
                    s * (vault_half - 0.08),
                    0.2 + box_h * (r as f32 + 0.5),
                    BACK + 0.45 + box_w * (c as f32 + 0.5),
                );
                deposit(&mut b, at, Vec3::X * -s, Vec3::Z);
            }
        }
    }
    let columns = ((2.0 * vault_half - 0.2) / box_w) as i32;
    for c in 0..columns {
        for r in 0..rows {
            let at = Vec3::new(
                -vault_half + 0.1 + box_w * (c as f32 + 0.5),
                0.2 + box_h * (r as f32 + 0.5),
                BACK + vault_deep - 0.08,
            );
            deposit(&mut b, at, Vec3::NEG_Z, Vec3::X);
        }
    }
    for y in [0.1, 0.8, 1.5] {
        b.block(
            Vec3::new(0.0, y, vault_mid + 0.6),
            Vec3::new(1.6, 0.04, 0.6),
            &steel,
        );
    }
    for (x, z) in [(-0.78, 0.32), (0.78, 0.32), (-0.78, 0.88), (0.78, 0.88)] {
        b.block(
            Vec3::new(x, 0.8, vault_mid + z),
            Vec3::new(0.04, 1.6, 0.04),
            &steel,
        );
    }
    // A few bundles left behind on the rack.
    for i in 0..5 {
        let x = -0.6 + 0.3 * i as f32 + 0.1 * hash(400 + i);
        b.block(
            Vec3::new(x, 0.84, vault_mid + 0.5 + 0.2 * hash(410 + i)),
            Vec3::new(0.16, 0.05, 0.08),
            &notes[(i % 5) as usize],
        );
    }

    // The vault door, swung open into the hall on its hinge (the doorway's right): a thick
    // round slab, the bolts round its edge, the wheel on its face.
    let hinge = Vec3::new(door_half + 0.05, door_high / 2.0, BACK - 0.35);
    let swing = Quat::from_rotation_y(DOOR_OPEN);
    let centre = hinge + swing * Vec3::new(-(door_half + 0.05), 0.0, -DOOR_THICK / 2.0);
    let upright = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let slab = meshes.add(Cylinder::new(DOOR_RADIUS, DOOR_THICK));
    b.put(
        &slab,
        &steel,
        Transform::from_translation(centre).with_rotation(swing * upright),
    );
    let bolt = meshes.add(Cylinder::new(0.05, 0.3));
    for i in 0..12 {
        let a = i as f32 / 12.0 * std::f32::consts::TAU;
        let out = Vec3::new(a.cos(), a.sin(), 0.0);
        let at = centre + swing * (out * (DOOR_RADIUS + 0.1));
        b.put(
            &bolt,
            &brass,
            Transform::from_translation(at)
                .with_rotation(swing * Quat::from_rotation_arc(Vec3::Y, out)),
        );
    }
    let face = swing * Vec3::NEG_Z;
    let wheel = meshes.add(Torus::new(0.36, 0.42));
    b.put(
        &wheel,
        &brass,
        Transform::from_translation(centre + face * (DOOR_THICK / 2.0 + 0.12))
            .with_rotation(swing * upright),
    );
    for i in 0..3 {
        let a = i as f32 / 3.0 * std::f32::consts::PI;
        b.put(
            &b.cube.clone(),
            &brass,
            Transform::from_translation(centre + face * (DOOR_THICK / 2.0 + 0.12))
                .with_rotation(swing * Quat::from_rotation_z(a))
                .with_scale(Vec3::new(0.8, 0.05, 0.05)),
        );
    }
    b.put(
        &meshes.add(Cylinder::new(0.1, 0.24)),
        &brass,
        Transform::from_translation(centre + face * (DOOR_THICK / 2.0 + 0.06))
            .with_rotation(swing * upright),
    );

    // The counters along the left wall: wooden fronts, marble tops, glass screens over
    // them in steel frames, dividers between the tellers, a screen and papers behind.
    let (from, to) = COUNTER_Z;
    let counter_x = COUNTER_X - COUNTER_DEEP / 2.0;
    let counter_mid = (from + to) / 2.0;
    let counter_len = to - from;
    b.block(
        Vec3::new(counter_x, COUNTER_HIGH / 2.0, counter_mid),
        Vec3::new(COUNTER_DEEP, COUNTER_HIGH, counter_len),
        &wood,
    );
    b.block(
        Vec3::new(counter_x, COUNTER_HIGH + 0.025, counter_mid),
        Vec3::new(COUNTER_DEEP + 0.08, 0.05, counter_len + 0.08),
        &marble,
    );
    b.block(
        Vec3::new(COUNTER_X + 0.01, 0.06, counter_mid),
        Vec3::new(0.04, 0.12, counter_len),
        &skirting,
    );
    let screen_high = 1.0;
    b.block(
        Vec3::new(
            counter_x,
            COUNTER_HIGH + 0.05 + screen_high / 2.0,
            counter_mid,
        ),
        Vec3::new(0.02, screen_high, counter_len),
        &glass,
    );
    b.block(
        Vec3::new(counter_x, COUNTER_HIGH + 0.06 + screen_high, counter_mid),
        Vec3::new(0.06, 0.04, counter_len),
        &steel,
    );
    let tellers = 4;
    for t in 0..=tellers {
        let z = from + counter_len * t as f32 / tellers as f32;
        b.block(
            Vec3::new(counter_x, COUNTER_HIGH + 0.05 + screen_high / 2.0, z),
            Vec3::new(0.05, screen_high, 0.04),
            &steel,
        );
        if t == tellers {
            continue;
        }
        let z = z + counter_len / tellers as f32 / 2.0;
        // The teller's screen, turned to them, and the pass-through tray.
        b.block(
            Vec3::new(counter_x - 0.15, COUNTER_HIGH + 0.3, z - 0.3),
            Vec3::new(0.05, 0.32, 0.45),
            &black,
        );
        b.block(
            Vec3::new(counter_x - 0.17, COUNTER_HIGH + 0.3, z - 0.3),
            Vec3::new(0.02, 0.28, 0.41),
            &screen,
        );
        b.block(
            Vec3::new(counter_x + 0.05, COUNTER_HIGH + 0.06, z),
            Vec3::new(0.5, 0.02, 0.3),
            &steel,
        );
    }
    // The tellers' side: desks along the wall, chairs (one turned over), papers about.
    b.block(
        Vec3::new(-HALF_WIDTH + 0.4, 0.75, counter_mid),
        Vec3::new(0.7, 0.05, counter_len),
        &wood,
    );
    let chair = |b: &mut Builder, at: Vec3, turn: Quat| {
        let place = |p: Vec3| at + turn * p;
        b.put(
            &b.cube.clone(),
            &fabric,
            Transform::from_translation(place(Vec3::new(0.0, 0.48, 0.0)))
                .with_rotation(turn)
                .with_scale(Vec3::new(0.48, 0.08, 0.46)),
        );
        b.put(
            &b.cube.clone(),
            &fabric,
            Transform::from_translation(place(Vec3::new(0.0, 0.8, 0.22)))
                .with_rotation(turn)
                .with_scale(Vec3::new(0.46, 0.55, 0.06)),
        );
        b.put(
            &b.cube.clone(),
            &black,
            Transform::from_translation(place(Vec3::new(0.0, 0.24, 0.0)))
                .with_rotation(turn)
                .with_scale(Vec3::new(0.05, 0.44, 0.05)),
        );
        b.put(
            &b.cube.clone(),
            &black,
            Transform::from_translation(place(Vec3::new(0.0, 0.03, 0.0)))
                .with_rotation(turn)
                .with_scale(Vec3::new(0.55, 0.04, 0.55)),
        );
    };
    for t in 0..tellers {
        let z = from + counter_len * (t as f32 + 0.5) / tellers as f32;
        let turn = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2 + 0.4 * hash(500 + t));
        chair(&mut b, Vec3::new(-6.6, 0.0, z), turn);
    }
    // A customer's chair knocked over in the hall, lying on its back.
    chair(
        &mut b,
        Vec3::new(-1.4, 0.24, -2.0),
        Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
    );
    for i in 0..14u32 {
        let at = Vec3::new(
            -7.4 + 2.2 * hash(600 + i),
            0.006,
            from + counter_len * hash(620 + i),
        );
        b.put(
            &b.cube.clone(),
            &paper,
            Transform::from_translation(at)
                .with_rotation(Quat::from_rotation_y(hash(640 + i) * 6.3))
                .with_scale(Vec3::new(0.21, 0.004, 0.297)),
        );
    }

    // Benches along the right wall, a pillar either side of the hall.
    for z in [-4.5, -1.5] {
        b.block(
            Vec3::new(HALF_WIDTH - 0.4, 0.45, z),
            Vec3::new(0.5, 0.08, 2.0),
            &wood,
        );
        b.block(
            Vec3::new(HALF_WIDTH - 0.13, 0.75, z),
            Vec3::new(0.06, 0.6, 2.0),
            &wood,
        );
        for dz in [-0.85, 0.85] {
            b.block(
                Vec3::new(HALF_WIDTH - 0.4, 0.21, z + dz),
                Vec3::new(0.45, 0.42, 0.05),
                &steel,
            );
        }
    }
    let pillar = meshes.add(Cylinder::new(0.35, HEIGHT));
    for (x, z) in [(-2.6, -4.6), (4.6, 3.6)] {
        b.put(
            &pillar,
            &marble,
            Transform::from_translation(Vec3::new(x, HEIGHT / 2.0, z)),
        );
    }

    // The trolley: a steel deck on four castors, a push handle at one end.
    let trolley = |p: Vec3| TROLLEY + Quat::from_rotation_y(TROLLEY_TURN) * p;
    let turned = Quat::from_rotation_y(TROLLEY_TURN);
    b.put(
        &b.cube.clone(),
        &steel,
        Transform::from_translation(trolley(Vec3::Y * DECK.z))
            .with_rotation(turned)
            .with_scale(Vec3::new(DECK.x, 0.04, DECK.y)),
    );
    for (sx, sz) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
        let corner = Vec3::new(sx * (DECK.x / 2.0 - 0.08), 0.0, sz * (DECK.y / 2.0 - 0.08));
        b.put(
            &b.cube.clone(),
            &steel,
            Transform::from_translation(trolley(corner + Vec3::Y * (DECK.z / 2.0 + 0.04)))
                .with_rotation(turned)
                .with_scale(Vec3::new(0.04, DECK.z - 0.12, 0.04)),
        );
        b.put(
            &meshes.add(Cylinder::new(0.06, 0.04)),
            &rubber,
            Transform::from_translation(trolley(corner + Vec3::Y * 0.06))
                .with_rotation(turned * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        );
    }
    let handle_x = DECK.x / 2.0 - 0.02;
    for sz in [-1.0, 1.0] {
        b.put(
            &b.cube.clone(),
            &steel,
            Transform::from_translation(trolley(Vec3::new(
                handle_x,
                DECK.z + 0.45,
                sz * (DECK.y / 2.0 - 0.05),
            )))
            .with_rotation(turned)
            .with_scale(Vec3::new(0.03, 0.9, 0.03)),
        );
    }
    b.put(
        &b.cube.clone(),
        &steel,
        Transform::from_translation(trolley(Vec3::new(handle_x, DECK.z + 0.9, 0.0)))
            .with_rotation(turned)
            .with_scale(Vec3::new(0.035, 0.035, DECK.y - 0.06)),
    );

    // A bag dropped by the vault, burst open, and banknotes everywhere: a trail from the
    // vault to the trolley, spread round both.
    let dropped = Vec3::new(0.5, BAG.y * 0.7, BACK - 1.6);
    b.put(
        &bank.bag_mesh.clone(),
        &canvas,
        Transform::from_translation(dropped)
            .with_rotation(Quat::from_rotation_z(1.2) * Quat::from_rotation_y(0.5))
            .with_scale(BAG * Vec3::new(1.0, 0.7, 1.0)),
    );
    let note = Vec3::new(0.14, 0.003, 0.07);
    for i in 0..260u32 {
        let (u, v, w) = (hash(i * 3), hash(i * 3 + 1), hash(i * 3 + 2));
        let at = if i < 90 {
            // Spilled round the dropped bag and out of the vault.
            dropped.with_y(0.0) + Vec3::new((u - 0.5) * 2.4, 0.0, (v - 0.4) * 2.6)
        } else if i < 170 {
            // A trail to the trolley.
            let t = u;
            let along = dropped.with_y(0.0).lerp(TROLLEY, t);
            along + Vec3::new((v - 0.5) * 1.6, 0.0, (w - 0.5) * 1.0)
        } else if i < 230 {
            // Round the trolley.
            TROLLEY + Vec3::new((u - 0.5) * 3.0, 0.0, (v - 0.5) * 2.6)
        } else {
            // Further off, about the hall.
            Vec3::new((u - 0.5) * 11.0, 0.0, FRONT + 1.0 + v * 9.0)
        };
        if at.x < COUNTER_X + 0.1 {
            continue;
        }
        let lift = 0.004 + 0.002 * (i % 4) as f32;
        let tilt = Quat::from_rotation_x((w - 0.5) * 0.25);
        b.put(
            &b.cube.clone(),
            &notes[(i % 5) as usize],
            Transform::from_translation(at.with_y(lift))
                .with_rotation(Quat::from_rotation_y(w * 6.3) * tilt)
                .with_scale(note),
        );
    }

    // The sign with the bank's name (painted on in `sign`).
    b.block(SIGN, Vec3::new(SIGN_SIZE.x, SIGN_SIZE.y, 0.04), &sign_board);
    b.block(
        SIGN - Vec3::new(0.0, SIGN_SIZE.y / 2.0 + 0.03, 0.0),
        Vec3::new(SIGN_SIZE.x, 0.05, 0.05),
        &brass,
    );

    // Light panels in the ceiling, lamps lighting the hall (dimmed: the alarm's red shows)
    // and the vault.
    for x in [-4.5, 0.0, 4.5] {
        for z in [-4.0, 0.5, 4.5] {
            b.block(
                Vec3::new(x, HEIGHT - 0.02, z),
                Vec3::new(1.2, 0.04, 1.2),
                &lamp,
            );
        }
    }
    for (at, intensity) in [
        (Vec3::new(-4.5, HEIGHT - 0.5, -2.0), 350_000.0),
        (Vec3::new(3.0, HEIGHT - 0.5, -2.0), 350_000.0),
        (Vec3::new(-3.5, HEIGHT - 0.5, 4.0), 350_000.0),
        (Vec3::new(3.0, HEIGHT - 0.5, 4.0), 350_000.0),
        (Vec3::new(0.0, vault_high - 0.4, vault_mid), 250_000.0),
    ] {
        b.commands.spawn((
            InBank,
            PointLight {
                intensity,
                range: 14.0,
                ..default()
            },
            Transform::from_translation(bank.origin + at),
        ));
    }

    // The alarm light over the doorway: a base on the wall, a red dome, and inside it a
    // mirror turning with two red beams sweeping the hall.
    b.block(
        BEACON + Vec3::new(0.0, -0.12, 0.05),
        Vec3::new(0.3, 0.06, 0.16),
        &dark_steel,
    );
    b.put(
        &meshes.add(Cylinder::new(0.06, 0.5)),
        &dark_steel,
        Transform::from_translation(BEACON + Vec3::new(0.0, -0.12, -0.15))
            .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
    );
    let dome_at = BEACON + Vec3::new(0.0, 0.0, -0.4);
    let dome = b.put(
        &meshes.add(Sphere::new(0.13)),
        &red_glass,
        Transform::from_translation(dome_at).with_scale(Vec3::new(1.0, 1.2, 1.0)),
    );
    b.commands.entity(dome).insert(NotShadowCaster);
    let beams = b
        .commands
        .spawn((
            InBank,
            Beacon,
            Transform::from_translation(bank.origin + dome_at),
            Visibility::default(),
        ))
        .id();
    let mirror_mesh = meshes.add(Cuboid::new(0.1, 0.12, 0.02));
    for s in [0.0, std::f32::consts::PI] {
        let turn = Quat::from_rotation_y(s);
        let child = b
            .commands
            .spawn((
                Mesh3d(mirror_mesh.clone()),
                MeshMaterial3d(mirror.clone()),
                NotShadowCaster,
                Transform::from_rotation(turn).with_translation(turn * Vec3::Z * 0.04),
            ))
            .id();
        let light = b
            .commands
            .spawn((
                SpotLight {
                    intensity: BEAM,
                    range: 25.0,
                    color: Color::srgb(1.0, 0.08, 0.04),
                    inner_angle: 0.08,
                    outer_angle: 0.22,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_rotation(turn * Quat::from_rotation_x(-0.18)),
            ))
            .id();
        b.commands.entity(beams).add_children(&[child, light]);
    }
    b.commands.spawn((
        InBank,
        PointLight {
            intensity: 40_000.0,
            range: 6.0,
            color: Color::srgb(1.0, 0.1, 0.05),
            ..default()
        },
        Transform::from_translation(bank.origin + dome_at + Vec3::NEG_Z * 0.3),
    ));
}

/// The bags on the trolley as many as the loot picked has (built again when it changes):
/// two layers of six on the deck, the rest on the floor beside it.
fn bags(
    mut commands: Commands,
    connection: Res<Connection>,
    mut bank: ResMut<Bank>,
    shown: Query<Entity, With<Bag>>,
) {
    let Some((_, loot)) = waiting(&connection) else {
        return;
    };
    let step = LOOT
        .iter()
        .position(|&l| l >= loot)
        .unwrap_or(LOOT.len() - 1);
    let count = BAGS[step];
    if bank.bags == Some(count) {
        return;
    }
    bank.bags = Some(count);
    for entity in &shown {
        commands.entity(entity).despawn();
    }
    let turned = Quat::from_rotation_y(TROLLEY_TURN);
    for i in 0..count {
        let k = i as u32;
        let (at, lying) = if i < ON_TROLLEY {
            let layer = i / 6;
            let (c, r) = ((i % 6) % 3, (i % 6) / 3);
            let p = Vec3::new(
                -DECK.x / 2.0 + DECK.x * (c as f32 + 0.5) / 3.0 - 0.05,
                DECK.z + 0.02 + BAG.y * 0.85 + layer as f32 * BAG.y * 1.5,
                -DECK.y / 2.0 + DECK.y * (r as f32 + 0.5) / 2.0,
            );
            let jitter = Vec3::new(hash(k * 5) - 0.5, 0.0, hash(k * 5 + 1) - 0.5) * 0.06;
            (TROLLEY + turned * (p + jitter), false)
        } else {
            let j = (i - ON_TROLLEY) as f32;
            let p = Vec3::new(-0.3 + 0.45 * j, BAG.y * 0.75, DECK.y / 2.0 + 0.35);
            (TROLLEY + turned * p, true)
        };
        let lean = Quat::from_rotation_z((hash(k * 5 + 2) - 0.5) * 0.35)
            * Quat::from_rotation_x((hash(k * 5 + 3) - 0.5) * 0.3);
        let rotation = if lying {
            turned * Quat::from_rotation_x(1.3) * lean
        } else {
            turned * Quat::from_rotation_y(hash(k * 5 + 4) * 6.3) * lean
        };
        let squash = if lying {
            BAG * Vec3::new(1.0, 1.0, 0.8)
        } else {
            BAG
        };
        let look = bank.bag_looks[i % 2].clone();
        let transform = Transform::from_translation(bank.origin + at)
            .with_rotation(rotation)
            .with_scale(squash);
        // The neck, tied, on top.
        let neck = transform.translation + rotation * Vec3::Y * (squash.y * 1.02);
        commands.spawn((
            InBank,
            Bag,
            Mesh3d(bank.bag_mesh.clone()),
            MeshMaterial3d(look.clone()),
            transform,
        ));
        commands.spawn((
            InBank,
            Bag,
            Mesh3d(bank.bag_mesh.clone()),
            MeshMaterial3d(look),
            Transform::from_translation(neck)
                .with_rotation(rotation)
                .with_scale(Vec3::new(0.06, 0.08, 0.06)),
        ));
    }
}

/// The alarm light turns.
fn turn_beacon(time: Res<Time>, mut beacons: Query<&mut Transform, With<Beacon>>) {
    for mut transform in &mut beacons {
        transform.rotate_y(BEACON_TURN * time.delta_secs());
    }
}

/// The camera looks into the hall from its front right corner, at the vault door, the
/// trolley before it; drag swings it round (within reason), the wheel zooms.
fn look(
    time: Res<Time>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut bank: ResMut<Bank>,
    mut cameras: Query<&mut Transform, With<ChaseCamera>>,
) {
    if buttons.pressed(MouseButton::Left) {
        let swing = bank.swing - motion.delta.x * 0.005;
        bank.swing = swing.clamp(-VIEW_SWING, VIEW_SWING);
    }
    let zoom = bank.zoom * (1.0 - 0.1 * scroll.delta.y.clamp(-3.0, 3.0));
    bank.zoom = zoom.clamp(*ZOOM.start(), *ZOOM.end());
    let eye = LOOK_AT + Quat::from_rotation_y(bank.swing) * EYE * bank.zoom;
    let eye = eye.clamp(
        Vec3::new(-HALF_WIDTH + WALL_GAP, 0.3, FRONT + WALL_GAP),
        Vec3::new(
            HALF_WIDTH - WALL_GAP,
            HEIGHT - WALL_GAP,
            BACK - 0.3 - WALL_GAP,
        ),
    );
    let (eye, target) = (bank.origin + eye, bank.origin + LOOK_AT);
    let ease = 1.0 - (-5.0 * time.delta_secs()).exp();
    let now = bank.eye.map_or(eye, |was| was.lerp(eye, ease));
    bank.eye = Some(now);
    for mut transform in &mut cameras {
        *transform = Transform::from_translation(now).looking_at(target, Vec3::Y);
    }
}

/// The bank's name on the sign, painted where it hangs.
fn sign(
    mut contexts: EguiContexts,
    bank: Res<Bank>,
    cameras: Query<(&Camera, &GlobalTransform), With<ChaseCamera>>,
) -> Result {
    let Ok((camera, eye)) = cameras.single() else {
        return Ok(());
    };
    let middle = bank.origin + SIGN + Vec3::NEG_Z * 0.025;
    if (eye.translation() - middle).z > -0.2 {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let project = |u: f32, v: f32| {
        let at = middle + Vec3::X * (u - 0.5) * SIGN_SIZE.x - Vec3::Y * (v - 0.5) * SIGN_SIZE.y;
        camera
            .world_to_viewport(eye, at)
            .ok()
            .map(|p| crate::menu::to_points(ctx, p))
    };
    let (Some(at), Some(below)) = (project(0.5, 0.5), project(0.5, 0.95)) else {
        return Ok(());
    };
    let size = crate::menu::scene_text(at.distance(below));
    let font = FontId::new(size, egui::FontFamily::Name(crate::menu::MEDIUM.into()));
    let painter = ctx.layer_painter(egui::LayerId::background());
    painter.text(
        at,
        Align2::CENTER_CENTER,
        bank.name.to_uppercase(),
        font,
        Color32::from_rgb(20, 50, 110),
    );
    Ok(())
}
