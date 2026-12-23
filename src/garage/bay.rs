//! The workshop of car workshops, tuning shops and tire shops: the car up on a two-post
//! lift (its wheels hanging), in a bay deep under the shop, an engine like the car's on a
//! stand in front of it (its family's size and layout, a turbo if it has one; the stand
//! empty without one), tires like
//! the car's standing in a rack at the back, a workbench with tools on the wall, a tool
//! chest, shelves of parts and an oil drain under the car. The window on the right is the
//! fitting window (`fit`).
//!
//! The driven car stays parked on the shop's marker meanwhile (a ghost, its input held like
//! in the dyno's room); the car on the lift is drawn from its looks, the engine off, and
//! follows what's built (another chassis puts the lift's arms under its sills afresh).

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::Garage;
use super::fit::{self, Fitter};
use super::spot::{self, Spot};
use crate::car::Car;
use crate::catalogue::Current;
use crate::fitting::Path;
use crate::geometry::{Fit, Solid, view};
use crate::items::Item;
use crate::looks::{Looks, Motion};
use crate::menu::kit::{self, Panel, Place};
use crate::net::Connection;
use crate::physics::engine::families::Layout;
use crate::physics::engine::parts::{Fitted, Parts};
use crate::scene::{self, InScene, Orbit, Room, Scene, Stage, Swing, Walls};
use crate::shops::{AtShop, Backdrop, SceneBack, ShopKind, Shops};
use crate::terrain::Terrain;
use crate::wheels::Wheel;

/// How far under the ground at the shop the workshop is (m).
const DEPTH: f32 = 260.0;
/// The workshop's half width (across the car), half length and height (m).
const HALF_WIDTH: f32 = 6.5;
const HALF_LENGTH: f32 = 8.0;
const HEIGHT: f32 = 4.6;
/// How high the lift holds the car: its body's design ground plane over the floor (m).
const RAISE: f32 = 1.3;
/// How far the wheels hang below their design height, as the lower arm's angle (rad).
const DROOP: f32 = 0.2;
/// The lift's columns stand this far out from the car's widest point (m), with their
/// beam over the car at least this high over its roof, and the posts this thick.
const COLUMN_GAP: f32 = 0.55;
const BEAM_OVER_ROOF: f32 = 0.5;
const COLUMN: Vec2 = Vec2::new(0.3, 0.26);
/// Where the engine stand is: the engine's middle over the floor (m).
const STAND: Vec2 = Vec2::new(1.0, -3.1);
/// The tire rack along the back wall: from where to where (x, m).
const RACK_X: std::ops::Range<f32> = 1.2..5.9;
/// How far the camera may swing round (rad), how near and far it may zoom (a share of
/// its distance), how far right of the car it looks (with the window up on the right),
/// and how far inside the walls it keeps (m). Where it looks from is the shop's (`shops::View`).
const VIEW_SWING: f32 = 1.5;
const ZOOM: std::ops::RangeInclusive<f32> = 0.45..=1.25;
const ASIDE: f32 = 0.9;
const WALL_GAP: f32 = 0.3;
/// How far from a part it's looked at closer, by how far it reaches.
const CLOSER: f32 = 1.9;
/// How far beside it the camera looks then, by how far away it is: it's in the middle of what the
/// window leaves free.
const CLOSER_ASIDE: f32 = 0.3;

pub struct BayPlugin;

impl Plugin for BayPlugin {
    fn build(&self, app: &mut App) {
        scene::room::<Bay>(app)
            .add_systems(
                Update,
                scene::update::<Bay, _>(
                    (show, (refit, look_closer), (show_misfits, show_made)).chain(),
                )
                .run_if(resource_exists::<Garage>),
            )
            .add_systems(
                EguiPrimaryContextPass,
                (shop, window.run_if(scene::inside::<Bay>))
                    .chain()
                    .run_if(resource_exists::<Garage>),
            );
    }
}

/// The workshop, while the car is in it: where it is and the camera, its kit, and what
/// the lift, the stand and the rack were made for.
#[derive(Resource, Default)]
struct Bay {
    scene: Scene,
    kit: Option<Kit>,
    lift_for: Option<usize>,
    engine_for: Option<Parts>,
    tires_for: Option<[Wheel; 2]>,
    /// The misfits drawn on the car.
    misfits_for: Fit,
    /// The part being made of tube, as it's drawn.
    drawn_for: Vec<Solid>,
    /// The fitting window's screens.
    fitter: Fitter,
    /// The part looked at closer (the slot picked in the window, on the car as it's built), and
    /// where it is; none: the whole car.
    closer: Option<(Path, Item)>,
    spot: Option<Spot>,
}

impl Room for Bay {
    const PART: InScene = InScene::Workshop;
    fn scene(&self) -> &Scene {
        &self.scene
    }
    fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }
}

/// What's made afresh when the car's chassis, the engine picked or the tires picked
/// change.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Remade {
    Lift,
    Engine,
    Tires,
}

/// The car on the lift, drawn from the driven car's `Looks`.
#[derive(Component)]
struct CarModel;

/// The workshop's materials and the meshes used often, for what's made afresh.
#[derive(Clone)]
struct Kit {
    cube: Handle<Mesh>,
    cylinder: Handle<Mesh>,
    floor: Handle<StandardMaterial>,
    wall: Handle<StandardMaterial>,
    skirting: Handle<StandardMaterial>,
    lift: Handle<StandardMaterial>,
    steel: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    rubber: Handle<StandardMaterial>,
    yellow: Handle<StandardMaterial>,
    red: Handle<StandardMaterial>,
    wood: Handle<StandardMaterial>,
    pegboard: Handle<StandardMaterial>,
    cast: Handle<StandardMaterial>,
    rust: Handle<StandardMaterial>,
    cover: Handle<StandardMaterial>,
    alloy: Handle<StandardMaterial>,
    boxes: [Handle<StandardMaterial>; 3],
    lamp: Handle<StandardMaterial>,
}

impl Kit {
    fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        let mut material = |color: Color, roughness: f32, metallic: f32| {
            materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: roughness,
                metallic,
                ..default()
            })
        };
        let lamp = LinearRgba::rgb(8.0, 8.0, 7.5);
        Self {
            cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
            cylinder: meshes.add(Cylinder::new(0.5, 1.0)),
            floor: material(Color::srgb(0.36, 0.40, 0.42), 0.3, 0.0),
            wall: material(Color::srgb(0.80, 0.80, 0.78), 0.9, 0.0),
            skirting: material(Color::srgb(0.30, 0.32, 0.34), 0.8, 0.0),
            lift: material(Color::srgb(0.08, 0.28, 0.62), 0.45, 0.3),
            steel: material(Color::srgb(0.72, 0.73, 0.75), 0.3, 0.9),
            dark: material(Color::srgb(0.08, 0.08, 0.09), 0.5, 0.3),
            rubber: material(Color::srgb(0.035, 0.035, 0.04), 0.85, 0.0),
            yellow: material(Color::srgb(0.95, 0.75, 0.10), 0.6, 0.0),
            red: material(Color::srgb(0.70, 0.06, 0.05), 0.4, 0.3),
            wood: material(Color::srgb(0.55, 0.40, 0.25), 0.8, 0.0),
            pegboard: material(Color::srgb(0.62, 0.55, 0.42), 0.9, 0.0),
            cast: material(Color::srgb(0.42, 0.43, 0.45), 0.6, 0.6),
            rust: material(Color::srgb(0.38, 0.22, 0.14), 0.7, 0.5),
            cover: material(Color::srgb(0.60, 0.05, 0.05), 0.55, 0.2),
            alloy: material(Color::srgb(0.66, 0.67, 0.70), 0.35, 0.8),
            boxes: [
                material(Color::srgb(0.75, 0.55, 0.30), 0.9, 0.0),
                material(Color::srgb(0.15, 0.35, 0.65), 0.7, 0.0),
                material(Color::srgb(0.85, 0.85, 0.82), 0.8, 0.0),
            ],
            lamp: materials.add(StandardMaterial {
                base_color: Color::from(lamp),
                emissive: lamp,
                unlit: true,
                ..default()
            }),
        }
    }
}

/// Spawns pieces of the workshop (the scene's `Builder` with the kit's meshes): boxes and
/// cylinders by their transform, in the bay, marked when they're `remade`.
struct Builder<'a, 'w, 's> {
    scene: scene::Builder<'a, 'w, 's>,
    kit: &'a Kit,
    remade: Option<Remade>,
}

impl<'a, 'w, 's> Builder<'a, 'w, 's> {
    fn new(
        commands: &'a mut Commands<'w, 's>,
        kit: &'a Kit,
        origin: Vec3,
        remade: Option<Remade>,
    ) -> Self {
        let scene = scene::Builder {
            commands,
            part: InScene::Workshop,
            origin,
            cube: kit.cube.clone(),
        };
        Self { scene, kit, remade }
    }

    /// Marks what was spawned when it's `remade`.
    fn mark(&mut self, entity: Entity) {
        if let Some(remade) = self.remade {
            self.scene.commands.entity(entity).insert(remade);
        }
    }

    fn spawn(&mut self, mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>, t: Transform) {
        let entity = self.scene.put(mesh, material, t);
        self.mark(entity);
    }

    /// A box at `at` (in the bay) of `size`.
    fn block(&mut self, at: Vec3, size: Vec3, material: &Handle<StandardMaterial>) {
        let entity = self.scene.block(at, size, material);
        self.mark(entity);
    }

    /// A box at `at`, turned by `rotation`.
    fn turned(&mut self, at: Vec3, rotation: Quat, size: Vec3, m: &Handle<StandardMaterial>) {
        let entity = self.scene.turned(at, rotation, size, m);
        self.mark(entity);
    }

    /// A bar of `thickness` (across, up) from `a` to `b`.
    fn bar(&mut self, a: Vec3, b: Vec3, thickness: Vec2, m: &Handle<StandardMaterial>) {
        let entity = self.scene.bar(a, b, thickness, m);
        self.mark(entity);
    }

    /// A cylinder at `at` of `radius` and `length` along `axis`.
    fn disc(
        &mut self,
        at: Vec3,
        axis: Vec3,
        radius: f32,
        length: f32,
        m: &Handle<StandardMaterial>,
    ) {
        let cylinder = self.kit.cylinder.clone();
        let t = Transform::from_translation(at)
            .with_rotation(Quat::from_rotation_arc(Vec3::Y, axis.normalize()))
            .with_scale(Vec3::new(2.0 * radius, length, 2.0 * radius));
        self.spawn(&cylinder, m, t);
    }
}

/// Coming into a shop that fits parts (`scene::door`): straight onto the lift.
#[allow(clippy::too_many_arguments)]
fn shop(
    mut stage: Stage,
    (shops, mut at): (Res<Shops>, ResMut<AtShop>),
    terrain: Res<Terrain>,
    cars: Query<&Car>,
    mut bay: ResMut<Bay>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) -> Result {
    let here = |kind: &ShopKind| {
        (kind.parts()).is_some_and(|shop| match shop.scene {
            Backdrop::Lift => true,
        })
    };
    let Some((car, marker)) = scene::entering(&*bay, &cars, &mut at, &shops, here) else {
        return Ok(());
    };
    let placed = at.shop.and_then(|at| shops.list.get(at));
    let Some(kind) = placed.and_then(|placed| placed.shop.kind.parts()) else {
        return Ok(());
    };
    // The camera keeps inside the walls.
    let room = Vec3::new(HALF_WIDTH - WALL_GAP, HEIGHT, HALF_LENGTH - WALL_GAP);
    let orbit = Orbit::new(kind.view.target, kind.view.eye)
        .swing(Swing::Within(VIEW_SWING))
        .zoom(ZOOM, 1.0)
        .walls(Walls::Box(Vec3::new(-room.x, 0.12, -room.z), room))
        .aside(ASIDE);
    let kit = Kit::new(&mut meshes, &mut materials);
    *bay = Bay {
        scene: Scene::at(scene::over(&terrain, marker, -DEPTH), orbit),
        ..default()
    };
    stage.enter(0.9);
    build_bay(&mut stage.commands, &bay, &kit, car);
    bay.kit = Some(kit);
    Ok(())
}

/// The car up on the lift: its looks, the wheels hanging at full droop, pointing straight
/// ahead and still, the engine off.
fn looks_on_lift(car: &Car) -> (Looks, Motion) {
    let (looks, mut motion) = scene::still(car);
    for (corner, wheel) in motion.wheels.iter_mut().enumerate() {
        wheel.theta = looks.axles[corner / 2].geometry.design_angle() - DROOP;
    }
    (looks, motion)
}

/// Where the car on the lift is (its centre of mass, as `Looks` are drawn from): its body's
/// design frame (on the ground midway between the axles) `RAISE` over the bay's middle,
/// facing -z.
fn model_at(bay: &Bay, looks: &Looks) -> Transform {
    Transform::from_translation(bay.scene.origin + Vec3::Y * RAISE - looks.body_offset)
}

/// The workshop: floor, walls and lights, the workbench, the tool chest, shelves, the
/// roller door, the oil drain; then the lift with the car, the engine stand and the tires.
fn build_bay(commands: &mut Commands, bay: &Bay, kit: &Kit, car: &Car) {
    let (looks, motion) = looks_on_lift(car);
    let model = model_at(bay, &looks);
    commands.spawn((InScene::Workshop, CarModel, looks, motion, model));
    let mut b = Builder::new(commands, kit, bay.scene.origin, None);
    let (w, l, h) = (HALF_WIDTH, HALF_LENGTH, HEIGHT);
    // The floor, walls (a grey band along their foot) and ceiling.
    b.block(
        Vec3::new(0.0, -0.1, 0.0),
        Vec3::new(2.0 * w, 0.2, 2.0 * l),
        &kit.floor,
    );
    b.block(
        Vec3::new(0.0, h + 0.1, 0.0),
        Vec3::new(2.0 * w, 0.2, 2.0 * l),
        &kit.wall,
    );
    for s in [-1.0, 1.0] {
        b.block(
            Vec3::new(s * (w + 0.1), h / 2.0, 0.0),
            Vec3::new(0.2, h, 2.0 * l),
            &kit.wall,
        );
        b.block(
            Vec3::new(0.0, h / 2.0, s * (l + 0.1)),
            Vec3::new(2.0 * w, h, 0.2),
            &kit.wall,
        );
        let at = Vec3::new(s * (w - 0.01), 0.5, 0.0);
        b.block(at, Vec3::new(0.04, 1.0, 2.0 * l), &kit.skirting);
        let at = Vec3::new(0.0, 0.5, s * (l - 0.01));
        b.block(at, Vec3::new(2.0 * w, 1.0, 0.04), &kit.skirting);
    }
    // Yellow lines round the lift, and a drain across the floor behind it.
    let (line_x, line_z) = (3.0, (-3.2, 3.4));
    for s in [-1.0, 1.0] {
        let at = Vec3::new(s * line_x, 0.003, (line_z.0 + line_z.1) / 2.0);
        b.block(at, Vec3::new(0.1, 0.006, line_z.1 - line_z.0), &kit.yellow);
    }
    for z in [line_z.0, line_z.1] {
        b.block(
            Vec3::new(0.0, 0.003, z),
            Vec3::new(2.0 * line_x + 0.1, 0.006, 0.1),
            &kit.yellow,
        );
    }
    b.block(
        Vec3::new(0.0, 0.002, 4.6),
        Vec3::new(2.0 * w - 1.0, 0.004, 0.22),
        &kit.dark,
    );
    for k in 0..40 {
        let x = -w + 0.6 + k as f32 * (2.0 * w - 1.2) / 39.0;
        b.block(
            Vec3::new(x, 0.005, 4.6),
            Vec3::new(0.02, 0.004, 0.2),
            &kit.steel,
        );
    }
    workbench(&mut b, Vec3::new(w - 0.4, 0.0, 0.6));
    tool_chest(&mut b, Vec3::new(w - 0.45, 0.0, -3.6));
    shelves(&mut b, Vec3::new(-w + 0.35, 0.0, 1.5));
    roller_door(&mut b, Vec3::new(-2.6, 0.0, l));
    // The oil drain under the car, behind the front axle: a yellow tank on wheels with a
    // funnel on a pole.
    let drain = Vec3::new(
        0.45,
        0.0,
        car.setup.front_z - (car.setup.front_z + car.setup.rear_z) / 2.0 + 1.0,
    );
    b.block(
        drain + Vec3::new(0.0, 0.32, 0.0),
        Vec3::new(0.42, 0.5, 0.42),
        &kit.yellow,
    );
    for (x, z) in [(-0.17, -0.17), (0.17, -0.17), (-0.17, 0.17), (0.17, 0.17)] {
        b.disc(
            drain + Vec3::new(x, 0.04, z),
            Vec3::X,
            0.04,
            0.03,
            &kit.dark,
        );
    }
    b.disc(
        drain + Vec3::new(0.0, 0.8, 0.0),
        Vec3::Y,
        0.02,
        0.6,
        &kit.steel,
    );
    b.disc(
        drain + Vec3::new(0.0, 1.12, 0.0),
        Vec3::Y,
        0.24,
        0.07,
        &kit.yellow,
    );
    b.disc(
        drain + Vec3::new(0.0, 1.157, 0.0),
        Vec3::Y,
        0.2,
        0.01,
        &kit.dark,
    );
    // Lights in the ceiling.
    for x in [-2.8, 0.0, 2.8] {
        for z in [-5.0, -1.7, 1.7, 5.0] {
            b.block(
                Vec3::new(x, h - 0.03, z),
                Vec3::new(0.25, 0.05, 2.2),
                &kit.lamp,
            );
        }
    }
    for x in [-2.8, 2.8] {
        for z in [-5.0, -1.7, 1.7, 5.0] {
            b.scene.commands.spawn((
                InScene::Workshop,
                PointLight {
                    intensity: 380_000.0,
                    range: 22.0,
                    ..default()
                },
                Transform::from_translation(bay.scene.origin + Vec3::new(x, h - 0.5, z)),
            ));
        }
    }
}

/// A workbench against the right wall at `at` (its foot by the wall): a wooden top on a
/// steel frame with drawers, a vice, a pegboard of tools over it and a lamp.
fn workbench(b: &mut Builder, at: Vec3) {
    let kit = b.kit.clone();
    let (depth, length, top) = (0.7, 2.6, 0.9);
    let middle = at - Vec3::X * (depth / 2.0 - 0.3);
    b.block(
        middle + Vec3::Y * top,
        Vec3::new(depth, 0.05, length),
        &kit.wood,
    );
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let leg = middle
            + Vec3::new(
                x * (depth / 2.0 - 0.04),
                top / 2.0,
                z * (length / 2.0 - 0.04),
            );
        b.block(leg, Vec3::new(0.05, top, 0.05), &kit.lift);
    }
    b.block(
        middle + Vec3::Y * 0.15,
        Vec3::new(depth - 0.06, 0.03, length - 0.06),
        &kit.lift,
    );
    // Drawers under the top at one end.
    let drawers = middle + Vec3::new(0.0, top - 0.3, -length / 2.0 + 0.35);
    b.block(drawers, Vec3::new(depth - 0.04, 0.5, 0.6), &kit.red);
    for k in 0..3 {
        let y = top - 0.12 - 0.16 * k as f32;
        let handle = Vec3::new(middle.x - depth / 2.0 + 0.01, y, drawers.z);
        b.block(handle, Vec3::new(0.02, 0.02, 0.3), &kit.steel);
    }
    // A vice on the front edge.
    let vice = middle + Vec3::new(-depth / 2.0 + 0.12, top + 0.1, 0.5);
    b.block(vice, Vec3::new(0.2, 0.14, 0.12), &kit.lift);
    b.block(
        vice + Vec3::new(-0.12, 0.02, 0.0),
        Vec3::new(0.06, 0.12, 0.16),
        &kit.dark,
    );
    b.disc(
        vice + Vec3::new(-0.2, -0.02, 0.0),
        Vec3::X,
        0.012,
        0.18,
        &kit.steel,
    );
    // Parts on the top: a brake disc, a box, an oil can.
    b.disc(
        middle + Vec3::new(0.0, top + 0.04, -0.2),
        Vec3::Y,
        0.15,
        0.03,
        &kit.cast,
    );
    b.block(
        middle + Vec3::new(0.05, top + 0.08, 0.95),
        Vec3::new(0.25, 0.12, 0.3),
        &kit.boxes[0],
    );
    b.disc(
        middle + Vec3::new(0.1, top + 0.13, 0.2),
        Vec3::Y,
        0.06,
        0.22,
        &kit.yellow,
    );
    // The pegboard with tools: spanners in a row, screwdrivers, a hammer.
    let board = Vec3::new(at.x + 0.27, top + 0.85, middle.z);
    b.block(board, Vec3::new(0.02, 1.1, length), &kit.pegboard);
    let face = board.x - 0.03;
    for k in 0..9 {
        let size = 0.12 + 0.025 * k as f32;
        let z = middle.z - 1.1 + 0.11 * k as f32;
        b.block(
            Vec3::new(face, board.y + 0.25 - size / 2.0, z),
            Vec3::new(0.012, size, 0.025),
            &kit.steel,
        );
    }
    for k in 0..6 {
        let z = middle.z + 0.1 + 0.09 * k as f32;
        let at = Vec3::new(face, board.y + 0.25, z);
        b.block(
            at,
            Vec3::new(0.025, 0.11, 0.025),
            if k % 2 == 0 { &kit.red } else { &kit.yellow },
        );
        b.block(
            at - Vec3::Y * 0.12,
            Vec3::new(0.008, 0.14, 0.008),
            &kit.steel,
        );
    }
    let hammer = Vec3::new(face, board.y - 0.2, middle.z + 0.85);
    b.block(hammer, Vec3::new(0.02, 0.3, 0.03), &kit.wood);
    b.block(
        hammer + Vec3::Y * 0.15,
        Vec3::new(0.03, 0.04, 0.12),
        &kit.dark,
    );
    for k in 0..4 {
        let at = Vec3::new(face, board.y - 0.25, middle.z - 0.9 + 0.22 * k as f32);
        b.disc(at, Vec3::X, 0.05 + 0.01 * k as f32, 0.02, &kit.dark);
    }
    // A lamp over the bench, hanging from the ceiling.
    for dz in [-0.5, 0.5] {
        let from = Vec3::new(at.x - 0.15, top + 1.55, middle.z + dz);
        b.bar(from, from.with_y(HEIGHT), Vec2::splat(0.008), &kit.dark);
    }
    b.block(
        Vec3::new(at.x - 0.15, top + 1.55, middle.z),
        Vec3::new(0.3, 0.05, 1.2),
        &kit.dark,
    );
    b.block(
        Vec3::new(at.x - 0.15, top + 1.52, middle.z),
        Vec3::new(0.2, 0.02, 1.1),
        &kit.lamp,
    );
}

/// A red roll cab of drawers by the right wall at `at`, with tools on its top.
fn tool_chest(b: &mut Builder, at: Vec3) {
    let kit = b.kit.clone();
    let (depth, width, height) = (0.5, 1.0, 1.0);
    b.block(
        at + Vec3::Y * (height / 2.0 + 0.1),
        Vec3::new(depth, height, width),
        &kit.red,
    );
    b.block(
        at + Vec3::Y * (height + 0.12),
        Vec3::new(depth + 0.02, 0.03, width + 0.02),
        &kit.dark,
    );
    for k in 0..7 {
        let y = 0.22 + 0.13 * k as f32;
        let front = Vec3::new(at.x - depth / 2.0 - 0.005, y, at.z);
        b.block(front, Vec3::new(0.01, 0.005, width - 0.04), &kit.dark);
        b.block(
            front + Vec3::new(-0.01, 0.05, 0.0),
            Vec3::new(0.02, 0.015, width * 0.7),
            &kit.steel,
        );
    }
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let wheel = at + Vec3::new(x * (depth / 2.0 - 0.06), 0.05, z * (width / 2.0 - 0.06));
        b.disc(wheel, Vec3::Z, 0.05, 0.04, &kit.dark);
    }
    // A ratchet and a socket tray on top.
    b.block(
        at + Vec3::new(0.0, height + 0.15, -0.2),
        Vec3::new(0.18, 0.02, 0.35),
        &kit.dark,
    );
    for k in 0..6 {
        let socket = at + Vec3::new(0.0, height + 0.18, -0.34 + 0.055 * k as f32);
        b.disc(socket, Vec3::Y, 0.014 + 0.002 * k as f32, 0.04, &kit.steel);
    }
    b.block(
        at + Vec3::new(-0.05, height + 0.15, 0.25),
        Vec3::new(0.03, 0.02, 0.28),
        &kit.steel,
    );
}

/// Steel shelves against the left wall at `at`, full of boxes of parts.
fn shelves(b: &mut Builder, at: Vec3) {
    let kit = b.kit.clone();
    let (depth, length, height) = (0.5, 3.0, 2.2);
    let middle = at + Vec3::X * (depth / 2.0 - 0.25);
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let post = middle + Vec3::new(x * depth / 2.0, height / 2.0, z * length / 2.0);
        b.block(post, Vec3::new(0.04, height, 0.04), &kit.steel);
    }
    for shelf in 0..5 {
        let y = 0.1 + shelf as f32 * 0.5;
        b.block(
            middle + Vec3::Y * y,
            Vec3::new(depth, 0.025, length),
            &kit.steel,
        );
        if shelf == 4 {
            break;
        }
        // Boxes of a few sizes along it.
        let mut z = -length / 2.0 + 0.08;
        let mut k = shelf * 3;
        while z < length / 2.0 - 0.3 {
            let size = Vec3::new(
                0.38,
                0.18 + 0.07 * (k % 3) as f32,
                0.25 + 0.08 * (k % 4) as f32,
            );
            if k % 5 != 3 {
                let at = middle + Vec3::new(0.0, y + 0.012 + size.y / 2.0, z + size.z / 2.0);
                b.block(at, size, &kit.boxes[k % 3]);
            }
            z += size.z + 0.06;
            k += 1;
        }
    }
}

/// A roller door in the back wall at `at`, shut: slats in a frame, a hood over it.
fn roller_door(b: &mut Builder, at: Vec3) {
    let kit = b.kit.clone();
    let (width, height) = (3.4, 3.3);
    let face = at.z - 0.04;
    for k in 0..22 {
        let y = 0.08 + (k as f32 + 0.5) * height / 22.0;
        b.block(
            Vec3::new(at.x, y, face),
            Vec3::new(width, height / 22.0 - 0.012, 0.03),
            &kit.alloy,
        );
    }
    for s in [-1.0, 1.0] {
        let rail = Vec3::new(at.x + s * (width / 2.0 + 0.06), height / 2.0 + 0.1, face);
        b.block(rail, Vec3::new(0.12, height + 0.2, 0.08), &kit.dark);
    }
    b.block(
        Vec3::new(at.x, height + 0.4, face - 0.15),
        Vec3::new(width + 0.3, 0.5, 0.4),
        &kit.dark,
    );
    b.block(
        Vec3::new(at.x, 0.12, face - 0.03),
        Vec3::new(width, 0.06, 0.04),
        &kit.yellow,
    );
    // A yellow bollard either side.
    for s in [-1.0, 1.0] {
        let bollard = Vec3::new(at.x + s * (width / 2.0 + 0.5), 0.45, face - 0.4);
        b.disc(bollard, Vec3::Y, 0.07, 0.9, &kit.yellow);
    }
}

/// The two-post lift under `car`: blue columns either side of its middle with a beam over
/// it, carriages at the arms' height, two arms from each reaching under the sills to pads
/// behind the front wheels and in front of the rear ones; a power unit on the left column.
fn build_lift(b: &mut Builder, looks: &Looks) {
    let kit = b.kit.clone();
    let hull = {
        let mut hull = looks.hull;
        hull.center -= looks.body_offset;
        hull
    };
    let floor = hull.center.y - hull.half.y;
    let roof = hull.center.y + hull.half.y;
    let pad_top = RAISE + floor;
    let axles = looks
        .axles
        .map(|axle| axle.z - (looks.axles[0].z + looks.axles[1].z) / 2.0);
    let build = &looks.build;
    let track = build.chassis().track;
    let sill = (track[0].min(track[1]) / 2.0 - 0.12).max(0.45);
    let pads = [
        axles[0] + looks.axles[0].radius + 0.25,
        axles[1] - looks.axles[1].radius - 0.2,
    ];
    let column_x = hull.half.x + COLUMN_GAP + COLUMN.x / 2.0;
    let column_z = (pads[0] + pads[1]) / 2.0;
    let top = (RAISE + roof + BEAM_OVER_ROOF).clamp(3.6, HEIGHT - 0.25);
    let arm_y = pad_top - 0.14;
    for s in [-1.0, 1.0] {
        let x = s * column_x;
        b.block(
            Vec3::new(x, top / 2.0, column_z),
            Vec3::new(COLUMN.x, top, COLUMN.y),
            &kit.lift,
        );
        b.block(
            Vec3::new(x, 0.01, column_z),
            Vec3::new(0.55, 0.02, 0.5),
            &kit.dark,
        );
        // The inner face's slot and the carriage riding in it.
        let inner = x - s * COLUMN.x / 2.0;
        b.block(
            Vec3::new(inner, top / 2.0, column_z),
            Vec3::new(0.02, top - 0.2, 0.08),
            &kit.dark,
        );
        let carriage = Vec3::new(inner - s * 0.12, arm_y + 0.12, column_z);
        b.block(carriage, Vec3::new(0.24, 0.55, 0.34), &kit.lift);
        b.block(
            carriage - Vec3::Y * 0.22,
            Vec3::new(0.28, 0.1, 0.44),
            &kit.dark,
        );
        // The arms: from the carriage's pivots out under the sill, a telescoping inner
        // part, and a pad on a screw.
        for (k, &pad_z) in pads.iter().enumerate() {
            let pivot = Vec3::new(
                carriage.x - s * 0.08,
                arm_y,
                column_z + (k as f32 - 0.5) * 0.3,
            );
            let pad = Vec3::new(s * sill, arm_y, pad_z);
            let mid = pivot.lerp(pad, 0.55);
            b.bar(pivot, mid, Vec2::new(0.13, 0.09), &kit.lift);
            b.bar(mid, pad, Vec2::new(0.1, 0.07), &kit.dark);
            b.disc(pad + Vec3::Y * 0.07, Vec3::Y, 0.03, 0.1, &kit.steel);
            b.disc(pad + Vec3::Y * 0.125, Vec3::Y, 0.075, 0.03, &kit.rubber);
        }
    }
    // The beam over the car between the columns' tops, with its hose and the switch bar.
    b.block(
        Vec3::new(0.0, top - 0.1, column_z),
        Vec3::new(2.0 * column_x + COLUMN.x, 0.2, COLUMN.y),
        &kit.lift,
    );
    b.block(
        Vec3::new(0.0, top - 0.24, column_z),
        Vec3::new(2.0 * column_x - 0.2, 0.03, 0.03),
        &kit.yellow,
    );
    // The power unit on the outside of the left column: a motor over an oil tank.
    let unit = Vec3::new(-column_x - COLUMN.x / 2.0 - 0.14, 1.2, column_z);
    b.block(unit, Vec3::new(0.24, 0.4, 0.22), &kit.dark);
    b.disc(unit + Vec3::Y * 0.36, Vec3::Y, 0.1, 0.32, &kit.cast);
    b.block(
        unit + Vec3::new(0.0, -0.05, -0.16),
        Vec3::new(0.08, 0.1, 0.08),
        &kit.red,
    );
}

/// The engine of `parts` on a stand in front of the car: its block, heads and covers by
/// its layout, filling its family's length, width and height, with the intake, exhaust
/// manifolds (and a turbo if it has one), the crank pulley in front and the flywheel bolted
/// to the stand's head at the back. The crank runs across the workshop (along x). A car
/// without an engine leaves the stand empty.
fn build_engine(b: &mut Builder, parts: &Parts) {
    if parts.fitted == Fitted::Absent {
        build_stand(b, Vec3::new(STAND.x + 0.3, 0.75, STAND.y), 0.16);
        return;
    }
    let kit = b.kit.clone();
    let family = parts.family();
    let hardware = parts.hardware();
    let (length, width, height) = (family.length, family.width, family.height);
    let middle = Vec3::new(STAND.x, (height / 2.0 + 0.25).max(0.8), STAND.y);
    let at = |x: f32, y: f32, z: f32| middle + Vec3::new(x * length, y * height, z * width);
    let size = |x: f32, y: f32, z: f32| Vec3::new(x * length, y * height, z * width);
    // The block and the oil pan, common to all.
    let (banks, block_width, block_height) = match family.layout {
        Layout::Inline3 | Layout::Inline4 | Layout::Inline6 => (0.0, 0.42, 0.5),
        Layout::Flat4 | Layout::Flat6 => (FRAC_PI_2, 0.34, 0.5),
        Layout::V12 | Layout::V6 => (FRAC_PI_6, 0.4, 0.42),
        _ => (FRAC_PI_4, 0.4, 0.42),
    };
    b.block(
        at(0.0, -0.12, 0.0),
        size(0.84, block_height, block_width),
        &kit.cast,
    );
    b.block(
        at(0.0, -0.42, 0.0),
        size(0.76, 0.14, block_width * 0.85),
        &kit.dark,
    );
    let flat = banks == FRAC_PI_2;
    if banks == 0.0 {
        // An inline engine: one head and cover on top; the intake on its left (+z), the
        // exhaust on its right.
        b.block(at(0.0, 0.2, 0.0), size(0.86, 0.16, 0.44), &kit.alloy);
        b.block(at(0.0, 0.33, 0.0), size(0.8, 0.1, 0.34), &kit.cover);
        b.block(at(0.0, 0.2, 0.38), size(0.66, 0.14, 0.12), &kit.alloy);
        let runners = hardware.cylinders.max(3);
        for k in 0..runners {
            let x = (k as f32 + 0.5) / runners as f32 - 0.5;
            b.block(at(x * 0.7, 0.08, 0.29), size(0.06, 0.18, 0.1), &kit.alloy);
        }
        b.block(at(0.0, 0.02, -0.3), size(0.6, 0.1, 0.1), &kit.rust);
    } else if flat {
        // A flat engine: heads and covers out either side, the intake on top.
        for s in [-1.0, 1.0] {
            b.block(at(0.0, -0.08, s * 0.33), size(0.8, 0.42, 0.18), &kit.alloy);
            b.block(at(0.0, -0.08, s * 0.45), size(0.74, 0.34, 0.08), &kit.cover);
            b.block(at(0.0, -0.4, s * 0.3), size(0.6, 0.07, 0.12), &kit.rust);
        }
        b.block(at(0.0, 0.25, 0.0), size(0.6, 0.12, 0.34), &kit.alloy);
    } else {
        // A V: each bank's head and cover leaning out by half the V's angle, the intake's
        // plenum in the valley, the exhausts under the heads outside.
        for s in [-1.0, 1.0] {
            let lean = Quat::from_rotation_x(s * banks);
            let up = lean * Vec3::Y;
            let base = at(0.0, 0.08, 0.0);
            let head = base + up * 0.22 * height + Vec3::Z * s * 0.1 * width;
            b.turned(head, lean, size(0.86, 0.16, 0.26), &kit.alloy);
            b.turned(
                head + up * 0.12 * height,
                lean,
                size(0.8, 0.08, 0.2),
                &kit.cover,
            );
            b.block(at(0.0, -0.05, -s * 0.36), size(0.6, 0.09, 0.08), &kit.rust);
        }
        b.block(at(0.0, 0.3, 0.0), size(0.66, 0.13, 0.2), &kit.alloy);
    }
    // A turbo by the exhaust: the hot side's snail, the cold side's, and the pipe up.
    if hardware.turbo.is_some() {
        let turbo = at(0.12, -0.05, -0.47);
        b.disc(turbo, Vec3::X, 0.075, 0.07, &kit.rust);
        b.disc(turbo + Vec3::X * 0.09, Vec3::X, 0.085, 0.07, &kit.alloy);
        b.disc(turbo + Vec3::X * 0.045, Vec3::X, 0.03, 0.06, &kit.dark);
        b.disc(
            turbo + Vec3::new(0.16, 0.0, 0.0),
            Vec3::X,
            0.04,
            0.1,
            &kit.alloy,
        );
    }
    // The crank pulley and belt cover in front, the flywheel at the back.
    let front = middle.x - 0.43 * length;
    b.disc(
        Vec3::new(front - 0.03, middle.y - 0.2 * height, middle.z),
        Vec3::X,
        0.08,
        0.04,
        &kit.dark,
    );
    b.block(
        Vec3::new(front - 0.01, middle.y + 0.05 * height, middle.z),
        size(0.02, 0.5, 0.3),
        &kit.dark,
    );
    let back = middle.x + 0.43 * length;
    let flywheel = (0.3 * height).max(0.14);
    b.disc(
        Vec3::new(back + 0.02, middle.y - 0.12 * height, middle.z),
        Vec3::X,
        flywheel,
        0.04,
        &kit.steel,
    );
    build_stand(
        b,
        Vec3::new(back + 0.13, middle.y - 0.12 * height, middle.z),
        flywheel,
    );
}

/// The engine stand: a head plate at `plate` with four arms to the bolts of a flywheel of
/// radius `flywheel` in front of it (-x), a short arm to a post, and a T-shaped base on
/// castors.
fn build_stand(b: &mut Builder, plate: Vec3, flywheel: f32) {
    let kit = b.kit.clone();
    b.disc(plate, Vec3::X, 0.1, 0.03, &kit.red);
    for k in 0..4 {
        let angle = FRAC_PI_4 + k as f32 * FRAC_PI_2;
        let bolt = Vec3::new(
            plate.x - 0.08,
            plate.y + angle.sin() * flywheel * 0.8,
            plate.z + angle.cos() * flywheel * 0.8,
        );
        b.bar(plate, bolt, Vec2::splat(0.03), &kit.red);
    }
    let post = Vec3::new(plate.x + 0.3, 0.0, plate.z);
    b.bar(plate, post.with_y(plate.y), Vec2::splat(0.06), &kit.red);
    b.block(
        post.with_y(plate.y / 2.0 + 0.05),
        Vec3::new(0.07, plate.y + 0.05, 0.07),
        &kit.red,
    );
    b.block(
        post + Vec3::new(0.0, 0.06, 0.0),
        Vec3::new(0.07, 0.06, 0.9),
        &kit.red,
    );
    b.block(
        post + Vec3::new(-0.45, 0.06, 0.0),
        Vec3::new(0.9, 0.06, 0.07),
        &kit.red,
    );
    for at in [
        post + Vec3::new(0.0, 0.03, -0.42),
        post + Vec3::new(0.0, 0.03, 0.42),
        post + Vec3::new(-0.88, 0.03, 0.0),
    ] {
        b.disc(at, Vec3::Z, 0.035, 0.03, &kit.dark);
    }
}

/// The tires picked, standing in a two-tier rack along the back wall: the front tires
/// below, the rear ones above (eight of one size when they're the same).
fn build_tires(b: &mut Builder, wheels: &[Wheel; 2]) {
    let kit = b.kit.clone();
    let z = HALF_LENGTH - 0.45;
    let (from, to) = (RACK_X.start, RACK_X.end);
    let tallest = wheels.iter().map(|w| w.tire.radius()).fold(0.0, f32::max);
    let tiers = [0.12, 0.12 + 2.0 * tallest + 0.15];
    for (tier, &y) in tiers.iter().enumerate() {
        b.block(
            Vec3::new((from + to) / 2.0, y, z),
            Vec3::new(to - from, 0.03, 0.7),
            &kit.steel,
        );
        let tire = wheels[tier].tire;
        let (radius, width) = (tire.radius(), tire.width_m());
        let count = (((to - from - 0.2) / (width + 0.03)) as usize).min(10);
        for k in 0..count {
            let x = from + 0.1 + (k as f32 + 0.5) * (width + 0.03);
            let at = Vec3::new(x, y + 0.015 + radius, z);
            b.disc(at, Vec3::X, radius, width, &kit.rubber);
            // The bead's opening, dark through.
            b.disc(at, Vec3::X, tire.rim_radius(), width + 0.004, &kit.dark);
        }
    }
    for x in [from, to] {
        for dz in [-0.33, 0.33] {
            let top = tiers[1] + 0.3;
            b.block(
                Vec3::new(x, top / 2.0, z + dz),
                Vec3::new(0.04, top, 0.04),
                &kit.lift,
            );
        }
    }
}

/// The car on the lift as the driven car is now; with its lids off while something in it is in
/// the way of something (`show_misfits`), and what's over the part looked at (`look_closer`).
fn show(
    bay: Res<Bay>,
    connection: Option<Res<Connection>>,
    cars: Query<&Car>,
    mut models: Query<(&mut Looks, &mut Motion, &mut Transform), With<CarModel>>,
) {
    let Ok(car) = cars.single() else {
        return;
    };
    let (mut looks, motion) = looks_on_lift(car);
    if connection.is_some_and(|connection| connection.fit != Fit::default())
        || !bay.fitter.would.is_empty()
    {
        looks.car = view::opened(&looks.build.catalogue, &looks.car);
    } else if let Some(at) = &bay.fitter.at {
        looks.car = spot::uncovered(&looks.build.catalogue, &looks.car, at);
    }
    // What's being made of tube is seen in the place of what's there.
    if !bay.fitter.drawn.is_empty()
        && let Some((&last, holder)) = (bay.fitter.at.as_ref()).and_then(|at| at.split_last())
        && let Some(holder) = crate::fitting::item_mut(&mut looks.car, holder)
        && let Some(place) = holder.slots.get_mut(usize::from(last))
    {
        *place = None;
    }
    for model in &mut models {
        scene::show_model(model, model_at(&bay, &looks), &looks, motion);
    }
}

/// How a tube runs that's looked at, over the car on the lift.
#[derive(Component)]
struct Routed;

/// The camera goes to the part the window is at (`Fitter::at`), so close that it fills the picture,
/// and back to the shop's own view when it's the whole car again. A tube is seen along all its
/// length, its route drawn through whatever is in front of it, where the shop's file wants that.
fn look_closer(
    mut commands: Commands,
    mut bay: ResMut<Bay>,
    (shops, at): (Res<Shops>, Res<AtShop>),
    cars: Query<&Car>,
    shown: Query<Entity, With<Routed>>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) {
    let Ok(car) = cars.single() else {
        return;
    };
    let same = match (&bay.closer, &bay.fitter.at) {
        (None, None) => true,
        (Some((was, on)), Some(now)) => was == now && *on == car.setup.car,
        _ => false,
    };
    if same {
        return;
    }
    let shop = at.shop.and_then(|at| shops.list.get(at));
    let Some(kind) = shop.and_then(|placed| placed.shop.kind.parts()) else {
        return;
    };
    let was = bay.closer.take().map(|(path, _)| path);
    bay.closer = (bay.fitter.at.clone()).map(|path| (path, car.setup.car.clone()));
    let (looks, motion) = looks_on_lift(car);
    let path = bay.closer.as_ref().map(|(path, _)| path);
    let mut spot = path.and_then(|path| spot::of(&looks, &motion, path));
    if let Some(spot) = spot.as_mut().filter(|_| !kind.routes) {
        spot.route = None;
    }
    for entity in &shown {
        commands.entity(entity).despawn();
    }
    if let Some(route) = spot.as_ref().and_then(|spot| spot.route.as_ref()) {
        let tubes = (route.lines.iter()).map(|line| Solid::Tube {
            path: line.clone(),
            radius: 1.15 * route.radius,
        });
        let ends = (route.lines.iter()).flat_map(|line| [line.first(), line.last()]);
        let joints = (ends.flatten()).map(|&at| Solid::cuboid(at, Vec3::splat(3.2 * route.radius)));
        let solids: Vec<Solid> = tubes.chain(joints).collect();
        commands.spawn((
            InScene::Workshop,
            Routed,
            Mesh3d(meshes.add(view::mesh(&solids, [1.0; 3]))),
            MeshMaterial3d(materials.add(view::through(view::ROUTE))),
            Transform::from_translation(bay.scene.origin + Vec3::Y * RAISE),
        ));
    }
    let moved = was.as_ref() != path;
    let (target, eye, aside) = match &spot {
        Some(spot) => {
            let away = (CLOSER * spot.reach + 0.6).clamp(1.1, 5.0);
            let eye = spot.from.normalize_or(Vec3::NEG_Z) * away;
            (spot.middle + Vec3::Y * RAISE, eye, CLOSER_ASIDE * away)
        }
        None => (kind.view.target, kind.view.eye, ASIDE),
    };
    bay.spot = spot;
    // (The same part swapped for another: as the player has turned it.)
    if moved {
        bay.scene.orbit.turn(target, eye, aside);
    }
}

/// What hits what in the car, and what would have, had the works just refused been done, in red on
/// the car on the lift.
#[derive(Component)]
struct Misfits;

fn show_misfits(
    mut commands: Commands,
    mut bay: ResMut<Bay>,
    connection: Option<Res<Connection>>,
    shown: Query<Entity, With<Misfits>>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) {
    let mut fit = connection.map_or_else(Fit::default, |connection| connection.fit.clone());
    fit.refused.extend(bay.fitter.would.iter().cloned());
    if bay.misfits_for == fit {
        return;
    }
    for entity in &shown {
        commands.entity(entity).despawn();
    }
    let hits = fit.hits.iter().chain(&fit.refused);
    let solids: Vec<_> = hits.flat_map(|hit| &hit.solids).collect();
    if !solids.is_empty() {
        commands.spawn((
            InScene::Workshop,
            Misfits,
            Mesh3d(meshes.add(view::mesh(solids, [1.0; 3]))),
            MeshMaterial3d(materials.add(view::through(view::RED))),
            Transform::from_translation(bay.scene.origin + Vec3::Y * RAISE),
        ));
    }
    bay.misfits_for = fit;
}

/// The part being made of tube (`Fitter::drawn`), over the car on the lift.
#[derive(Component)]
struct Drawn;

/// Draws it as it's turned, in the place of how the one there runs.
fn show_made(
    mut commands: Commands,
    mut bay: ResMut<Bay>,
    shown: Query<Entity, With<Drawn>>,
    mut routes: Query<&mut Visibility, With<Routed>>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) {
    let made = !bay.fitter.drawn.is_empty();
    for mut route in &mut routes {
        route.set_if_neq(match made {
            true => Visibility::Hidden,
            false => Visibility::Inherited,
        });
    }
    if bay.drawn_for == bay.fitter.drawn {
        return;
    }
    for entity in &shown {
        commands.entity(entity).despawn();
    }
    if made {
        commands.spawn((
            InScene::Workshop,
            Drawn,
            Mesh3d(meshes.add(view::mesh(&bay.fitter.drawn, [1.0; 3]))),
            MeshMaterial3d(materials.add(view::through(view::MADE))),
            Transform::from_translation(bay.scene.origin + Vec3::Y * RAISE),
        ));
    }
    bay.drawn_for = bay.fitter.drawn.clone();
}

/// Makes the lift afresh for another chassis, the stand's engine for other engine parts
/// picked, and the rack's tires for other tires picked.
fn refit(
    mut commands: Commands,
    mut bay: ResMut<Bay>,
    cars: Query<&Car>,
    models: Query<&Looks, With<CarModel>>,
    remade: Query<(Entity, &Remade)>,
) {
    let (Some(kit), Ok(looks)) = (bay.kit.clone(), models.single()) else {
        return;
    };
    let Ok(car) = cars.single() else {
        return;
    };
    let (build, parts) = (&car.setup.build, &car.setup.engine.parts);
    let wheels = build.wheels;
    let chassis = looks.build.chassis;
    let mut redo = Vec::new();
    if bay.lift_for != Some(chassis) {
        bay.lift_for = Some(chassis);
        redo.push(Remade::Lift);
    }
    if bay.engine_for.as_ref() != Some(parts) {
        bay.engine_for = Some(parts.clone());
        redo.push(Remade::Engine);
    }
    if bay.tires_for != Some(wheels) {
        bay.tires_for = Some(wheels);
        redo.push(Remade::Tires);
    }
    for (entity, what) in &remade {
        if redo.contains(what) {
            commands.entity(entity).despawn();
        }
    }
    for what in redo {
        let mut b = Builder::new(&mut commands, &kit, bay.scene.origin, Some(what));
        match what {
            Remade::Lift => build_lift(&mut b, looks),
            Remade::Engine => build_engine(&mut b, parts),
            Remade::Tires => build_tires(&mut b, &wheels),
        }
    }
}

/// What already is in the way of something.
fn misfits(ui: &mut bevy_egui::egui::Ui, fit: &Fit) {
    if fit.hits.is_empty() {
        return;
    }
    let what = "These don't fit each other as they are. Nothing that makes it worse is fitted:";
    kit::note(ui, what);
    for hit in &fit.hits {
        kit::warning(ui, &format!("{}.", hit.says));
    }
}

/// Why the last thing asked wasn't done: what it would have been in the way of, the worst few, or
/// what the server said.
fn why_not(fit: &Fit, refused: Option<&str>) -> Vec<String> {
    const MOST: usize = 3;
    if fit.refused.is_empty() {
        return refused.map(str::to_owned).into_iter().collect();
    }
    let more = fit.refused.len().saturating_sub(MOST);
    (std::iter::once("That doesn't fit, so it wasn't done:".to_string()))
        .chain((fit.refused.iter().take(MOST)).map(|hit| format!("{}.", hit.says)))
        .chain((more > 0).then(|| format!("And {more} more.")))
        .collect()
}

/// The fitting window, on the right; the wallet, the trunk and parts; and leaving.
#[allow(clippy::too_many_arguments)]
fn window(
    mut stage: Stage,
    mut contexts: EguiContexts,
    mut bay: ResMut<Bay>,
    (shops, mut at): (Res<Shops>, ResMut<AtShop>),
    (connection, catalogue): (Option<ResMut<Connection>>, Option<Res<Current>>),
    cars: Query<&Car>,
    time: Res<Time<Real>>,
    mut back: ResMut<SceneBack>,
) -> Result {
    let Ok(car) = cars.single() else {
        return Ok(());
    };
    let Some(shop) = at.shop.and_then(|i| Some((i, &shops.list.get(i)?.shop))) else {
        return Ok(());
    };
    let (Some(mut connection), Some(catalogue)) = (connection, catalogue) else {
        return Ok(());
    };
    let (here, shop) = shop;
    let out = back.take() && !bay.fitter.back();
    let refused = (connection.refusal(time.elapsed_secs_f64())).map(str::to_owned);
    let held = connection.owned.held_at(here).to_vec();
    let fit = connection.fit.clone();
    // The parts as worn as the car is now.
    let mut worn = car.setup.car.clone();
    crate::saved::Condition::of(car).put_on(&catalogue.0, &mut worn);
    let route = bay.spot.as_ref().and_then(|spot| spot.route.clone());
    let ctx = contexts.ctx_mut()?;
    bay.fitter.refocus(ctx);
    if !at.stash.is_empty() {
        // The trunk and parts are up in its place (`trunk`).
        return Ok(());
    }
    Panel::new("fitting", shop.kind.title())
        .place(Place::Right)
        .width(470.0)
        .notice(why_not(&fit, refused.as_deref()))
        .back(Some(if bay.fitter.deeper() { "Back" } else { "Leave" }))
        .show(ctx, |ui| {
            misfits(ui, &fit);
            let bench = fit::Bench {
                catalogue: &catalogue.0,
                shop,
                car,
                worn: &worn,
                held: &held,
                connection: &mut connection,
                shops: &shops.list,
                here,
                route: route.as_ref(),
            };
            fit::window(ui, &mut bay.fitter, bench);
            kit::note(ui, "Drag to look round, the mouse wheel to go nearer.");
            if !bay.fitter.deeper() {
                crate::shops::scene_rows(ui, &shops, &mut at);
            }
        });
    if out {
        connection.fit.refused.clear();
        scene::leave(&mut stage, &mut *bay);
    }
    Ok(())
}
