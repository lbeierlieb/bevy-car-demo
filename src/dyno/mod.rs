//! The dyno shops: the car on an all-wheel chassis dyno (see `rollers`) in a room deep
//! under the shop. From the shop's window the car goes onto the rollers; a run warms up
//! through the gears and pulls in fourth while a screen shows the power at the wheels;
//! then a window shows the power and torque at the wheels and at the crank, and the runs
//! of this visit, each with a name and notes to give it. The screen also reads the
//! dyno's own EGT probe in the exhaust and, with a turbo, its speed of its limit and its
//! wear.
//!
//! The server runs the car on the rollers (see "Server authority" in the notes): the
//! driven car stays parked on the shop's marker (so other players see it there, a ghost),
//! and a run is asked of the server (`Connection::ask_run`), which runs its car where it
//! stands (`net::shadow`): what the run wears and burns is the server's car's, which
//! comes back as a move when the run is over. The car in the room is a copy that shows
//! the run: started from the state the server's run started from (`DynoSaid::Started`)
//! and run by the same code (`rollers`), it goes the same way, so the screen, the chart,
//! the sound and the HUD need no word from the server meanwhile. Nothing of the copy's
//! state goes back to the driven car.
//!
//! The copy is also where the engine's settings are tried (the ECU's tune, cam timing,
//! boost, a carburettor's knobs). They become the driven car's when a run is asked for
//! and on leaving, asked of the server as works like any shop's settings (`shops::set`),
//! ahead of the run, so the server runs the pull with the build shown.
//! What's changed while a run is under way shows on the copy only until the next run.

mod chart;
pub mod rollers;

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, Stroke};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::camera::ChaseCamera;
use crate::car::Car;
use crate::ecu_ui::{self, EcuPanel};
use crate::logs::view::{DynoLog, SaveShown, Viewer};
use crate::looks::{Looks, Motion};
use crate::menu::kit::{self, Panel};
use crate::physics::engine::EngineBuild;
use crate::physics::engine::carburettor::{self, Carburettor};
use crate::physics::engine::hardware::EngineHardware;
use crate::physics::engine::maps::{self, EngineMaps};
use crate::physics::engine::parts::{Fitted, Parts};
use crate::scene::{self, InScene, Orbit, Room, Scene, Swing};
use crate::shops::{self, AtShop, SceneBack, ShopKind, Shops};
use crate::sim::STEP;
use crate::terrain::Terrain;
use crate::workshop;
use chart::{Axis, Line, chart};
use rollers::{DynoAsk, DynoSaid, HOLD_FROM, HORSEPOWER, Hold, Rollers, Sample, Stage, cannot_run};
/// How far under the ground at the shop the room is (m).
const DEPTH: f32 = 200.0;
/// The room's half width (across the car) and half length, and its height (m).
const HALF_WIDTH: f32 = 7.0;
const HALF_LENGTH: f32 = 8.0;
const HEIGHT: f32 = 4.5;
/// The rollers: radius, length, and how far their tops stand out of the floor (m).
const ROLLER_RADIUS: f32 = 0.5;
const ROLLER_LENGTH: f32 = 2.6;
const ROLLER_TOP: f32 = 0.03;
/// The camera's place relative to the car (in front and to its left), and how far it may
/// swing round (rad).
const EYE: Vec3 = Vec3::new(-3.6, 1.45, -4.9);
const VIEW_SWING: f32 = 1.0;
/// How far right of the car the camera looks while the results are up (m).
const RESULTS_ASIDE: f32 = 1.0;
/// The screen: how far in front of the camera, left of the middle, above it, and its size
/// (m).
const SCREEN_AHEAD: f32 = 3.4;
const SCREEN_LEFT: f32 = 1.2;
const SCREEN_UP: f32 = 0.3;
const SCREEN_SIZE: Vec2 = Vec2::new(1.5, 0.9);
/// The runs' colours: power, torque, and a run compared with.
const POWER: Color32 = Color32::from_rgb(255, 170, 50);
const TORQUE: Color32 = Color32::from_rgb(90, 170, 255);
const COMPARED: Color32 = Color32::from_rgb(170, 170, 180);
const SCREEN_INK: Color32 = Color32::from_rgb(120, 255, 160);

pub struct DynoPlugin;

impl Plugin for DynoPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::net::client::Leave,
            (
                leave_when_gone
                    .run_if(in_room)
                    .in_set(crate::net::client::Leaving::Out),
                crate::net::client::reset::<DynoView>.in_set(crate::net::client::Leaving::Reset),
            ),
        );
        app.init_resource::<DynoView>()
            .add_systems(
                Update,
                (
                    (start, run, wait_for_maps).run_if(resource_exists::<crate::net::Connection>),
                    (
                        animate,
                        scene::look::<DynoView>.after(crate::camera::follow),
                    ),
                    leave_when_gone,
                )
                    .chain()
                    .run_if(in_room),
            )
            .add_systems(
                EguiPrimaryContextPass,
                (
                    shop,
                    (screen, results)
                        .run_if(in_room)
                        .run_if(resource_exists::<crate::net::Connection>),
                ),
            );
    }
}

/// A run: its number, the name and notes given to it, the car as it was (name and
/// engine), the gear it was pulled in, its samples, and what broke.
#[derive(Clone, Debug, PartialEq)]
struct DynoRun {
    number: u32,
    name: String,
    notes: String,
    car: String,
    /// What was in the tank ("E85", "95 octane").
    fuel: String,
    gear: i8,
    samples: Vec<Sample>,
    broke: Vec<String>,
    /// Where the clutch started slipping (the rollers' rpm) and the most the engine ran
    /// ahead of them (rpm), if it did (`Rollers::slipped_from`).
    slipped: Option<(f32, f32)>,
}

impl DynoRun {
    /// The highest of `value` over the run, and its rpm.
    fn peak(&self, value: fn(&Sample) -> f32) -> (f32, f32) {
        (self.samples.iter())
            .map(|sample| (sample.rpm, value(sample)))
            .fold(
                (0.0, 0.0),
                |best, now| if now.1 > best.1 { now } else { best },
            )
    }

    fn line(&self, value: fn(&Sample) -> f32) -> Vec<(f32, f32)> {
        (self.samples.iter())
            .map(|sample| (sample.rpm, value(sample)))
            .collect()
    }
}

/// A roller, turning with the wheels on it; and the car on the rollers (drawn and heard
/// like any car from its `Looks` and `Motion`).
#[derive(Component)]
struct Roller;
#[derive(Component)]
struct CarModel;

/// The car on the rollers, not a roller.
type ModelOnly = (With<CarModel>, Without<Roller>);

/// The room and the car in it: where it is, the car on the rollers and its run, the
/// camera, the runs, the run shown in the results and the one compared with.
#[derive(Resource, Default)]
pub struct DynoView {
    scene: Scene,
    /// The copy of the driven car on the rollers, while the car is in the room.
    car: Option<Car>,
    rollers: Option<Rollers>,
    /// A run asked of the server and not answered yet (the pull, or a hold), the state
    /// its run started from once it said so (`start`), why it refused the last one, and
    /// what the server was last told the hold under way holds.
    asked: Option<Option<Hold>>,
    from: Option<Vec<u8>>,
    refused: String,
    held: Option<Hold>,
    /// Time not yet stepped (s), and whether the finished run is filed.
    owed: f32,
    filed: bool,
    screen: Transform,
    runs: Vec<DynoRun>,
    shown: Option<usize>,
    compared: Option<usize>,
    /// The cam timing and wastegate being set (the parts they go into), the build
    /// waiting for its maps from the server, and what applying did.
    draft: Option<Parts>,
    waiting: Option<Waiting>,
    status: String,
    /// What a hold is set to.
    hold: Hold,
    /// The window's tab, and the ECU tuning's state.
    tab: Tab,
    ecu: EcuPanel,
    /// Something to say about the last run (what broke, or that it measured nothing).
    news: String,
}

impl Room for DynoView {
    const PART: InScene = InScene::Dyno;
    fn scene(&self) -> &Scene {
        &self.scene
    }
    fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }
    /// Out of the room: the copy and its run gone (the runs kept for the session).
    fn left(&mut self) {
        self.scene.inside = false;
        self.rollers = None;
        self.car = None;
        (self.asked, self.from, self.held) = (None, None, None);
        self.waiting = None;
        self.draft = None;
    }
}

/// A build to fit once the server sends its maps (the game never bakes them): asked for
/// by the next `wait_for_maps`, and how long it has waited (s).
struct Waiting {
    parts: Parts,
    hardware: EngineHardware,
    print: u64,
    since: Option<f64>,
    waited: f64,
}

/// What the dyno's window shows.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Runs,
    Ecu,
    Cams,
    /// The injectors and knock control.
    Fuel,
}

impl DynoView {
    /// The room with `car` on the rollers (no room drawn), for tests.
    #[cfg(test)]
    pub(crate) fn with_car(car: Car) -> Self {
        Self {
            car: Some(car),
            ..default()
        }
    }

    /// Tries the car on the rollers built of `parts` as "Apply" does (see `try_parts`),
    /// the Cams page showing them.
    pub fn try_parts(&mut self, parts: Parts) {
        self.draft = Some(parts.clone());
        try_parts(self, parts);
    }

    /// Whether a build waits for its maps from the server, and what applying said.
    pub fn waiting(&self) -> (bool, &str) {
        (self.waiting.is_some(), &self.status)
    }

    /// The copy on the rollers, to change (the shot hook's tune changes).
    pub fn car_mut(&mut self) -> Option<&mut Car> {
        self.car.as_mut()
    }

    /// The copy on the rollers, while the car is in the room, and the rollers' speed (m/s):
    /// the HUD's gauges show them (the copy's wheels don't turn in the simulation).
    pub fn on_rollers(&self) -> Option<(&Car, f32)> {
        let speed = self.rollers.as_ref().map_or(0.0, Rollers::speed);
        Some((self.car.as_ref()?, speed))
    }

    /// Asks the server for a run (the pull, or a hold at what's set): the driven car `car`
    /// is set as the copy is first and the server asked for that, so it runs the car so
    /// built; the copy runs once the server says from where (`start`).
    pub(crate) fn ask_run(
        &mut self,
        car: &mut Car,
        connection: &mut crate::net::Connection,
        hold: bool,
    ) {
        let Some(copy) = &self.car else {
            return;
        };
        crate::shops::set(car, copy.setup.clone(), connection);
        let hold = hold.then_some(self.hold);
        connection.ask_run(hold);
        self.asked = Some(hold);
        self.from = None;
        self.refused.clear();
        self.news.clear();
    }

    /// Why the server refused the last run asked for (or what it said about it), and the
    /// stage of the run on the rollers.
    #[cfg(test)]
    pub(crate) fn run_state(&self) -> (&str, Option<Stage>) {
        let stage = self.rollers.as_ref().map(|rollers| rollers.stage);
        (&self.refused, stage)
    }

    /// Whether a run is under way, or asked for.
    fn running(&self) -> bool {
        self.asked.is_some()
            || (self.rollers.as_ref()).is_some_and(|rollers| rollers.stage != Stage::Done)
    }
}

fn in_room(view: Res<DynoView>) -> bool {
    view.car.is_some()
}

/// Coming into a dyno (`scene::door`): straight into its room, onto the rollers.
#[allow(clippy::too_many_arguments)]
fn shop(
    mut stage: scene::Stage,
    (shops, mut at): (Res<Shops>, ResMut<AtShop>),
    terrain: Res<Terrain>,
    cars: Query<&Car>,
    mut view: ResMut<DynoView>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) -> Result {
    if view.car.is_some() {
        return Ok(());
    }
    let Ok(car) = cars.single() else {
        return Ok(());
    };
    let Some(marker) = scene::door(&mut at, &shops, |kind| *kind == ShopKind::Dyno) else {
        return Ok(());
    };
    // The camera on the car from in front and to its left, beside the screen; with the
    // window up on the right, the car moves over to the left.
    let car_at = Vec3::Y * 0.7;
    let orbit = Orbit::new(car_at, EYE - car_at)
        .swing(Swing::Within(VIEW_SWING))
        .aside(RESULTS_ASIDE);
    view.scene = Scene::at(scene::over(&terrain, marker, -DEPTH), orbit);
    view.car = Some(car.clone());
    view.rollers = None;
    (view.asked, view.from, view.held) = (None, None, None);
    view.refused.clear();
    view.owed = 0.0;
    view.filed = false;
    view.shown = view.runs.len().checked_sub(1);
    view.compared = None;
    view.news.clear();
    let origin = view.scene.origin;
    let eye = origin + EYE;
    let target = origin + car_at;
    let ahead = (target - eye).normalize();
    let right = ahead.cross(Vec3::Y).normalize();
    let at = eye + ahead * SCREEN_AHEAD - right * SCREEN_LEFT + Vec3::Y * SCREEN_UP;
    view.screen = Transform::from_translation(at).looking_at(eye.with_y(at.y), Vec3::Y);
    stage.enter(1.0);
    build_room(&mut stage.commands, &view, &mut meshes, &mut materials);
    Ok(())
}

/// Out of the room and back to the driven car, parked at the shop: it's set as the copy
/// was (the tune, cam timing, wastegate; asked of the server as works, `shops::set`).
/// What the runs did to the engine and the fuel is the server's word, not the copy's; a
/// run still under way ends there with the driver back at the wheel.
fn leave(
    stage: &mut scene::Stage,
    view: &mut DynoView,
    (cars, connection): (&mut Query<&mut Car>, Option<&mut crate::net::Connection>),
) {
    if let Some(copy) = view.car.take()
        && let Ok(mut car) = cars.single_mut()
        && let Some(connection) = connection
    {
        crate::shops::set(&mut car, copy.setup, connection);
    }
    scene::leave(stage, view);
}

/// The server's answer to a run asked for: refused, its reason is shown; started, the
/// copy runs on from the state the server's car started from, once the driven car is
/// built as the server has it (the works asked ahead of the run answered). A copy set
/// otherwise than the server's car (works refused) is the driven car again first.
pub(crate) fn start(
    mut view: ResMut<DynoView>,
    mut connection: ResMut<crate::net::Connection>,
    cars: Query<&Car>,
) {
    let view = &mut *view;
    match connection.dyno.take() {
        Some(DynoSaid::Started { state }) if view.asked.is_some() => view.from = Some(state),
        Some(DynoSaid::Refused(why)) if view.asked.is_some() => {
            view.asked = None;
            view.refused = why;
        }
        _ => {}
    }
    if view.from.is_none() || connection.waiting() || connection.your_car.is_some() {
        return;
    }
    let (Some(state), Some(hold)) = (view.from.take(), view.asked.take()) else {
        return;
    };
    let driven = cars.single().ok();
    let (Some(copy), Some(driven)) = (&mut view.car, driven) else {
        return;
    };
    let (ours, theirs) = (&copy.setup.engine, &driven.setup.engine);
    if ours.parts != theirs.parts || ours.build.ecu != theirs.build.ecu {
        *copy = driven.clone();
        view.draft = None;
        view.refused = "The car runs as it was: the changes weren't taken.".to_string();
    }
    if !crate::snapshot::load(copy, &state) {
        view.refused = "The server's car isn't the one on the rollers.".to_string();
        return;
    }
    let (rollers, _) = Rollers::start(copy, hold);
    view.held = rollers.hold;
    view.rollers = Some(rollers);
    view.owed = 0.0;
    view.filed = false;
}

/// The car changed (or left the server, and with it the shop) while in the room: out.
fn leave_when_gone(
    mut stage: scene::Stage,
    at: Res<AtShop>,
    mut view: ResMut<DynoView>,
    (mut cars, mut connection): (Query<&mut Car>, Option<ResMut<crate::net::Connection>>),
) {
    if at.shop.is_none() {
        let parts = (&mut cars, connection.as_deref_mut());
        leave(&mut stage, &mut view, parts);
    }
}

/// The room: a concrete cell with the rollers in the floor, the car on them strapped down,
/// a fan in front of it, lights, and the screen on a stand.
fn build_room(
    commands: &mut Commands,
    view: &DynoView,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let Some(car) = &view.car else {
        return;
    };
    let o = view.scene.origin;
    let mut material = |color: Color, roughness: f32, metallic: f32| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: roughness,
            metallic,
            ..default()
        })
    };
    let concrete = material(Color::srgb(0.36, 0.37, 0.38), 0.85, 0.0);
    let wall = material(Color::srgb(0.20, 0.22, 0.26), 0.9, 0.0);
    let pit = material(Color::srgb(0.03, 0.03, 0.03), 1.0, 0.0);
    let steel = material(Color::srgb(0.62, 0.64, 0.66), 0.35, 0.8);
    let stripe = material(Color::srgb(0.10, 0.10, 0.11), 0.6, 0.3);
    let yellow = material(Color::srgb(0.95, 0.75, 0.10), 0.6, 0.0);
    let strap = material(Color::srgb(0.85, 0.30, 0.05), 0.8, 0.0);
    let dark = material(Color::srgb(0.08, 0.08, 0.09), 0.5, 0.2);
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.04, 0.06),
        emissive: LinearRgba::rgb(0.02, 0.06, 0.08),
        perceptual_roughness: 0.2,
        ..default()
    });
    let lamp = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        emissive: LinearRgba::rgb(8.0, 8.0, 7.5),
        ..default()
    });
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let block = |commands: &mut Commands, at: Vec3, size: Vec3, material: &Handle<_>| {
        commands.spawn((
            InScene::Dyno,
            Mesh3d(cube.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(o + at).with_scale(size),
        ));
    };
    let (w, l, h) = (HALF_WIDTH, HALF_LENGTH, HEIGHT);
    // The axles, in the room's frame (the car's middle at the origin, facing -z).
    let setup = &car.setup;
    let middle = (setup.front_z + setup.rear_z) / 2.0;
    let axles = [setup.front_z - middle, setup.rear_z - middle];
    // The floor, with a slot over each roller, and a pit under them.
    let slot = 0.42;
    let mut edges = vec![-l];
    for z in axles {
        edges.extend([z - slot, z + slot]);
    }
    edges.push(l);
    for pair in edges.chunks(2) {
        let (from, to) = (pair[0], pair[1]);
        let at = Vec3::new(0.0, -0.1, (from + to) / 2.0);
        let size = Vec3::new(2.0 * w, 0.2, to - from);
        block(commands, at, size, &concrete);
    }
    let pit_half = ROLLER_LENGTH / 2.0 + 0.2;
    for z in axles {
        // The floor beside the slot, the pit's floor and walls.
        for side in [-1.0, 1.0] {
            let at = Vec3::new(side * (pit_half + w) / 2.0, -0.1, z);
            let size = Vec3::new(w - pit_half, 0.2, 2.0 * slot);
            block(commands, at, size, &concrete);
            let at = Vec3::new(side * pit_half, -0.6, z);
            block(commands, at, Vec3::new(0.05, 1.2, 2.0 * slot), &pit);
            let at = Vec3::new(0.0, -0.6, z + side * slot);
            block(commands, at, Vec3::new(2.0 * pit_half, 1.2, 0.05), &pit);
        }
        let at = Vec3::new(0.0, -1.2, z);
        block(
            commands,
            at,
            Vec3::new(2.0 * pit_half, 0.1, 2.0 * slot),
            &pit,
        );
        // Yellow edges round the slot.
        for side in [-1.0, 1.0] {
            let at = Vec3::new(0.0, 0.004, z + side * (slot + 0.05));
            block(commands, at, Vec3::new(2.0 * pit_half, 0.01, 0.1), &yellow);
        }
    }
    // Walls and ceiling.
    let at = Vec3::new(0.0, h + 0.1, 0.0);
    block(commands, at, Vec3::new(2.0 * w, 0.2, 2.0 * l), &wall);
    for side in [-1.0, 1.0] {
        let at = Vec3::new(side * (w + 0.1), h / 2.0, 0.0);
        block(commands, at, Vec3::new(0.2, h, 2.0 * l), &wall);
        let at = Vec3::new(0.0, h / 2.0, side * (l + 0.1));
        block(commands, at, Vec3::new(2.0 * w, h, 0.2), &wall);
    }
    // The rollers, turning about their length (x), with stripes to see them turn.
    let drum = meshes.add(Cylinder::new(ROLLER_RADIUS, ROLLER_LENGTH));
    for z in axles {
        let centre = o + Vec3::new(0.0, ROLLER_TOP - ROLLER_RADIUS, z);
        commands
            .spawn((
                InScene::Dyno,
                Roller,
                Transform::from_translation(centre),
                Visibility::default(),
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh3d(drum.clone()),
                    MeshMaterial3d(steel.clone()),
                    Transform::from_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
                ));
                for k in 0..6 {
                    let angle = k as f32 * std::f32::consts::TAU / 6.0;
                    let at = Quat::from_rotation_x(angle) * Vec3::Y * ROLLER_RADIUS;
                    parent.spawn((
                        Mesh3d(cube.clone()),
                        MeshMaterial3d(stripe.clone()),
                        Transform::from_translation(at)
                            .with_rotation(Quat::from_rotation_x(angle))
                            .with_scale(Vec3::new(ROLLER_LENGTH + 0.01, 0.01, 0.08)),
                    ));
                }
            });
    }
    // The car on them, facing the fan: drawn (and heard) from its looks and motion.
    commands.spawn((
        InScene::Dyno,
        CarModel,
        Looks::of(setup),
        Motion::of(car),
        model_at(view, car, 0.0, 0.0),
    ));
    // Straps from the car's ends down to the floor.
    let ends = [axles[0] - 0.75, axles[1] + 0.75];
    for (k, z) in ends.into_iter().enumerate() {
        let out = if k == 0 { -1.0 } else { 1.0 };
        for side in [-1.0, 1.0] {
            let top = o + Vec3::new(side * 0.45, 0.42, z);
            let foot = o + Vec3::new(side * 0.9, 0.0, z + out * 1.1);
            let middle = (top + foot) / 2.0;
            let length = top.distance(foot);
            commands.spawn((
                InScene::Dyno,
                Mesh3d(cube.clone()),
                MeshMaterial3d(strap.clone()),
                Transform::from_translation(middle)
                    .looking_at(foot, Vec3::Y)
                    .with_scale(Vec3::new(0.05, 0.01, length)),
            ));
            block(commands, foot - o, Vec3::new(0.16, 0.05, 0.16), &dark);
        }
    }
    // The fan in front, blowing at the radiator.
    let fan_z = axles[0] - 2.9;
    let at = Vec3::new(0.0, 0.7, fan_z);
    block(commands, at, Vec3::new(1.5, 1.4, 0.5), &dark);
    commands.spawn((
        InScene::Dyno,
        Mesh3d(meshes.add(Cylinder::new(0.6, 0.05))),
        MeshMaterial3d(steel.clone()),
        Transform::from_translation(o + Vec3::new(0.0, 0.75, fan_z + 0.26))
            .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
    ));
    // The screen on a stand.
    let screen = view.screen;
    commands.spawn((
        InScene::Dyno,
        Mesh3d(cube.clone()),
        MeshMaterial3d(glass),
        screen.with_scale(Vec3::new(SCREEN_SIZE.x + 0.08, SCREEN_SIZE.y + 0.08, 0.05)),
    ));
    let foot = screen.translation.with_y(o.y);
    let pole_height = screen.translation.y - o.y;
    commands.spawn((
        InScene::Dyno,
        Mesh3d(cube.clone()),
        MeshMaterial3d(dark.clone()),
        Transform::from_translation(foot + Vec3::Y * pole_height / 2.0 - screen.forward() * 0.05)
            .with_scale(Vec3::new(0.08, pole_height, 0.08)),
    ));
    // Lights in the ceiling.
    for x in [-2.5, 2.5] {
        for z in [-3.5, 0.0, 3.5] {
            let at = Vec3::new(x, h - 0.03, z);
            block(commands, at, Vec3::new(0.25, 0.05, 2.2), &lamp);
            commands.spawn((
                InScene::Dyno,
                PointLight {
                    intensity: 450_000.0,
                    range: 20.0,
                    ..default()
                },
                Transform::from_translation(o + Vec3::new(x, h - 0.5, z)),
            ));
        }
    }
}

/// Where the car on the rollers is (its centre of mass, as `Looks` are drawn from):
/// standing on them midway between the axles, pitched by `squat` (rad) and lifted by
/// `shake` (m).
fn model_at(view: &DynoView, car: &Car, squat: f32, shake: f32) -> Transform {
    // The body's design frame (on the ground midway between the axles) is at
    // `body_offset` in the chassis frame, whose origin is the centre of mass.
    let ground = view.scene.origin + Vec3::Y * (ROLLER_TOP + shake);
    let rotation = Quat::from_rotation_x(squat);
    Transform::from_translation(ground - rotation * car.setup.body_offset).with_rotation(rotation)
}

/// Runs the dyno in real time, and files the run when it's done.
pub(crate) fn run(time: Res<Time>, mut view: ResMut<DynoView>, mut log: ResMut<DynoLog>) {
    let view = &mut *view;
    let (Some(car), Some(rollers)) = (&mut view.car, &mut view.rollers) else {
        return;
    };
    view.owed = (view.owed + time.delta_secs()).min(0.1);
    while view.owed >= STEP && rollers.stage != Stage::Done {
        view.owed -= STEP;
        rollers.step(car, STEP);
        // A log of the run, with the rollers' speed (the copy's wheels don't turn).
        if let Some(recorder) = &mut log.recorder {
            recorder.step_on(car, Some(rollers.speed()));
        }
    }
    if rollers.stage != Stage::Done || view.filed {
        return;
    }
    if rollers.hold.is_some() {
        // A hold measures nothing to file.
        view.filed = true;
        view.news = rollers.broke.join(", ");
        if rollers.slipped_from.is_some() {
            view.news += &format!(
                " The clutch slipped (the engine up to {:.0} rpm ahead of the rollers): \
                 it can't hold the engine's torque.",
                rollers.slip
            );
        }
        return;
    }
    view.filed = true;
    view.news = if rollers.broke.is_empty() {
        String::new()
    } else {
        format!("Bang! {}", rollers.broke.join(", "))
    };
    if rollers.samples.len() < 2 {
        view.news += " The run didn't get far enough to measure anything.";
        return;
    }
    let number = view.runs.iter().map(|run| run.number).max().unwrap_or(0) + 1;
    let setup = &car.setup;
    view.runs.push(DynoRun {
        number,
        name: format!("Run {number}"),
        notes: String::new(),
        car: format!("{} · {}", setup.name, setup.engine.build.hardware.name),
        fuel: match car.fuel.grade() {
            grade if grade.ethanol >= 0.005 => crate::physics::fuel::share_label(grade.ethanol),
            grade => format!("{:.0} octane", grade.octane),
        },
        gear: rollers.gear,
        samples: rollers.samples.clone(),
        broke: rollers.broke.clone(),
        slipped: rollers.slipped_from.map(|from| (from, rollers.slip)),
    });
    view.shown = Some(view.runs.len() - 1);
}

/// The rollers and wheels turn; the car squats and shakes under power.
fn animate(
    time: Res<Time>,
    view: Res<DynoView>,
    mut rollers: Query<&mut Transform, (With<Roller>, Without<CarModel>)>,
    mut models: Query<(&mut Transform, &mut Motion), ModelOnly>,
) {
    let Some(car) = &view.car else {
        return;
    };
    let turned = view.rollers.as_ref().map_or(0.0, |run| run.turned);
    let tire = car.setup.axle(false).tire.radius;
    for mut transform in &mut rollers {
        transform.rotation = Quat::from_rotation_x(turned * tire / ROLLER_RADIUS);
    }
    let load = car.drivetrain.load;
    let t = time.elapsed_secs();
    let shake = 0.0015 * load * ((t * 61.0).sin() + (t * 97.0).sin());
    for (mut transform, mut motion) in &mut models {
        *transform = model_at(&view, car, 0.006 * load, shake);
        *motion = Motion::of(car);
        for wheel in &mut motion.wheels {
            wheel.spin = turned;
        }
    }
}

/// The dyno's screen: the power at the wheels in big numbers, the gear, rpm and speed,
/// and the pull's curve as it's drawn.
fn screen(
    mut contexts: EguiContexts,
    view: Res<DynoView>,
    cameras: Query<(&Camera, &GlobalTransform), With<ChaseCamera>>,
) -> Result {
    let (Ok((camera, eye)), Some(car)) = (cameras.single(), &view.car) else {
        return Ok(());
    };
    // Where the screen's corners are in the window.
    let s = view.screen;
    let half = SCREEN_SIZE / 2.0;
    let ctx = contexts.ctx_mut()?;
    let mut corners = Vec::new();
    for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let at = s.translation + s.right() * x * half.x + s.up() * y * half.y;
        let Ok(p) = camera.world_to_viewport(eye, at) else {
            return Ok(());
        };
        corners.push(crate::menu::to_points(ctx, p));
    }
    let rect = egui::Rect::from_points(&corners);
    let painter = ctx.layer_painter(egui::LayerId::background());
    painter.add(egui::Shape::convex_polygon(
        corners,
        Color32::from_rgb(6, 14, 20),
        Stroke::new(1.0, Color32::from_rgb(40, 60, 70)),
    ));
    let h = rect.height();
    let font = |size: f32| FontId::monospace(crate::menu::scene_text(size * h));
    let ink = SCREEN_INK;
    let dim = ink.gamma_multiply(0.55);
    let left = rect.left() + 0.05 * rect.width();
    painter.text(
        egui::pos2(left, rect.top() + 0.05 * h),
        Align2::LEFT_TOP,
        "AWD DYNO",
        font(0.07),
        dim,
    );
    let run = view.rollers.as_ref();
    let stage = match run.map(|run| run.stage) {
        None => "READY",
        Some(Stage::Idle) => "IDLE",
        Some(Stage::Gears) => "WARM-UP",
        Some(Stage::Settle) => "SHIFT",
        Some(Stage::Pull) => "PULL",
        Some(Stage::Hold) => "HOLD",
        Some(Stage::Coast) => "COAST DOWN",
        Some(Stage::Done) => "DONE",
    };
    painter.text(
        egui::pos2(rect.right() - 0.05 * rect.width(), rect.top() + 0.05 * h),
        Align2::RIGHT_TOP,
        stage,
        font(0.07),
        ink,
    );
    let samples = run.map_or(&[][..], |run| &run.samples[..]);
    let peak = samples.iter().map(Sample::wheel_hp).fold(0.0, f32::max);
    let finished = matches!(run.map(|run| run.stage), Some(Stage::Done | Stage::Coast));
    let power = match run {
        Some(_) if finished => peak,
        Some(run) => run.power.max(0.0) / HORSEPOWER,
        None => 0.0,
    };
    painter.text(
        egui::pos2(left, rect.top() + 0.15 * h),
        Align2::LEFT_TOP,
        format!("{power:>4.0}"),
        font(0.30),
        ink,
    );
    painter.text(
        egui::pos2(left + 0.58 * rect.width(), rect.top() + 0.36 * h),
        Align2::LEFT_BOTTOM,
        if finished { "PEAK WHP" } else { "WHP" },
        font(0.08),
        dim,
    );
    let drivetrain = &car.drivetrain;
    let gear = drivetrain.gear_label(&car.setup.engine);
    let speed = run.map_or(0.0, |run| run.speed() * 3.6);
    let rpm = if drivetrain.running {
        drivetrain.rpm
    } else {
        0.0
    };
    painter.text(
        egui::pos2(left, rect.top() + 0.5 * h),
        Align2::LEFT_TOP,
        format!("GEAR {gear}  {rpm:>5.0} RPM  {speed:>3.0} KM/H"),
        font(0.075),
        ink,
    );
    // The dyno's own EGT probe in the exhaust, and a turbo's speed (of its limit) and wear.
    let engine = &drivetrain.engine;
    let build = &car.setup.engine.build;
    let egt = if drivetrain.running {
        engine.cycle(build, drivetrain.rpm).collector_temperature - 273.15
    } else {
        engine.air - 273.15
    };
    let mut exhaust = format!("EGT {egt:>4.0} C");
    if let Some(turbo) = build.hardware.turbo {
        let share = engine.turbo_speed / turbo.max_speed() * 100.0;
        let wear = engine.damage.turbo * 100.0;
        exhaust += &format!("  TURBO {share:>3.0} %  WEAR {wear:>3.0} %");
    }
    let hot = egt + 273.15 > crate::physics::engine::damage::TURBINE_LIMIT;
    painter.text(
        egui::pos2(left, rect.top() + 0.585 * h),
        Align2::LEFT_TOP,
        exhaust,
        font(0.065),
        if hot {
            Color32::from_rgb(255, 90, 60)
        } else {
            dim
        },
    );
    // What the engine asks of its fuel pump, and what the injectors are open for.
    let feed = engine
        .fed(build, drivetrain.rpm)
        .filter(|_| drivetrain.running);
    let direct = engine
        .fed_directly(build, drivetrain.rpm)
        .filter(|_| drivetrain.running);
    if let Some(feed) = feed {
        let mut fuel = format!("FUEL {:>3.0}/{:.0} L/H", feed.wants, feed.limit);
        if build.hardware.carburettor.is_none() {
            fuel += &format!("  RAIL {:.1} BAR", feed.rail);
            if build.hardware.injectors.is_some() || direct.is_none() {
                let duty = crate::physics::engine::hardware::duty(engine.actuators.pulse, rpm);
                fuel += &format!("  DUTY {:>3.0} %", duty * 100.0);
            }
        }
        let ethanol = car.fuel.grade().ethanol;
        if ethanol >= 0.005 {
            fuel += &format!("  {}", crate::physics::fuel::share_label(ethanol));
        }
        painter.text(
            egui::pos2(left, rect.top() + 0.67 * h),
            Align2::LEFT_TOP,
            fuel,
            font(0.055),
            if feed.share < 1.0 {
                Color32::from_rgb(255, 90, 60)
            } else {
                dim
            },
        );
    }
    // The high-pressure side's the same way: its pump, its rail, its injectors' time.
    if let Some(feed) = direct {
        painter.text(
            egui::pos2(left, rect.top() + 0.735 * h),
            Align2::LEFT_TOP,
            format!(
                "DIRECT {:>3.0}/{:.0} L/H  RAIL {:.0} BAR  TIME {:>3.0} %",
                feed.wants,
                feed.limit,
                feed.rail,
                feed.of_window * 100.0
            ),
            font(0.055),
            if feed.rail < 0.99 * feed.target || feed.share < 0.999 {
                Color32::from_rgb(255, 90, 60)
            } else {
                dim
            },
        );
    }
    // The pull's curve, wheel power by rpm.
    let above = if direct.is_some() { 0.81 } else { 0.75 };
    let graph = egui::Rect::from_min_max(
        egui::pos2(left, rect.top() + above * h),
        egui::pos2(rect.right() - 0.05 * rect.width(), rect.bottom() - 0.06 * h),
    );
    painter.rect_stroke(graph, 0.0, Stroke::new(1.0, dim), egui::StrokeKind::Inside);
    let top_rpm = car.setup.engine.build.ecu.rev_limit;
    let top_power = (peak * 1.15).max(50.0);
    let points: Vec<egui::Pos2> = (samples.iter())
        .map(|sample| {
            egui::pos2(
                egui::lerp(graph.left()..=graph.right(), sample.rpm / top_rpm),
                egui::lerp(
                    graph.bottom()..=graph.top(),
                    (sample.wheel_hp() / top_power).clamp(0.0, 1.0),
                ),
            )
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(2.0, ink)));
    Ok(())
}

/// The dyno's window, on the right: the runs (the shown run's chart and peaks, its name
/// and notes, every run of this visit) or the ECU's tuning, running (again) and going
/// back to the car.
#[allow(clippy::too_many_arguments)]
fn results(
    mut stage: scene::Stage,
    mut contexts: EguiContexts,
    (shops, mut at): (Res<Shops>, ResMut<AtShop>),
    mut view: ResMut<DynoView>,
    mut cars: Query<&mut Car>,
    mut back: ResMut<SceneBack>,
    mut connection: ResMut<crate::net::Connection>,
    (mut log, mut viewer, saving): (ResMut<DynoLog>, ResMut<Viewer>, Res<SaveShown>),
) -> Result {
    // The logs' viewer or save panel in the room's window's place.
    if viewer.open || saving.0 {
        return Ok(());
    }
    // A log's point for the ECU grids to show.
    if let Some(jump) = viewer.jump.take() {
        view.ecu.jump = Some(jump);
        view.tab = Tab::Ecu;
    }
    let mut again = false;
    let (mut hold, mut stop) = (false, false);
    let mut out = back.take();
    // Back while a block of the ECU's grid is selected or edited is the grid's.
    let grid_back = view.tab == Tab::Ecu && view.ecu.takes_back();
    if out && grid_back {
        view.ecu.back();
        out = false;
    }
    let back_label = grid_back
        .then(|| view.ecu.back_label())
        .flatten()
        .unwrap_or("Leave");
    let ctx = contexts.ctx_mut()?;
    // A carburettor's jets and advance in place of the ECU's maps.
    let carburetted =
        (view.car.as_ref()).is_some_and(|car| car.setup.engine.parts.ecu_model().carburettor);
    let width = match view.tab {
        Tab::Ecu if carburetted => 460.0,
        Tab::Ecu => ecu_ui::WIDTH + 32.0,
        Tab::Runs => 640.0,
        Tab::Cams | Tab::Fuel => 460.0,
    };
    let panel = Panel::new("dyno", "Dyno")
        .width(width)
        .back(Some(back_label));
    let drawn = shops::scene_window(ctx, &shops, &mut at, panel, |ui| {
        let view = &mut *view;
        let tabs = [Tab::Runs, Tab::Ecu, Tab::Cams, Tab::Fuel];
        kit::pick(ui, "Page", &mut view.tab, &tabs, |tab| {
            match tab {
                Tab::Runs => "Runs",
                Tab::Ecu if carburetted => "Jets and advance",
                Tab::Ecu => "ECU tune",
                Tab::Cams => "Cams and boost",
                Tab::Fuel => "Injectors and knock",
            }
            .to_string()
        });
        let running = view.running();
        let holding = view.rollers.as_ref().and_then(|run| run.hold).is_some() && running;
        let why_not = view.car.as_ref().and_then(cannot_run);
        let can = !running && why_not.is_none();
        let label = if view.asked.is_some() {
            "Starting the run…"
        } else if view.rollers.is_some() {
            "Run it again: through the gears, a pull in fourth"
        } else {
            "Run it: through the gears, a pull in fourth"
        };
        again = ui
            .add_enabled_ui(can, |ui| kit::button(ui, label))
            .inner
            .clicked();
        if holding {
            stop = kit::button(ui, "Stop holding").clicked();
        } else {
            hold = ui
                .add_enabled_ui(can, |ui| {
                    kit::button(ui, "Hold at this rpm and throttle, in fourth")
                })
                .inner
                .clicked();
        }
        // Holding at an rpm and throttle, to tune the cells there.
        let limit = (view.car.as_ref()).map_or(7000.0, |car| car.setup.engine.build.ecu.rev_limit);
        kit::slider(
            ui,
            "Hold at",
            &mut view.hold.rpm,
            HOLD_FROM..=limit,
            100.0,
            |v| format!("{v:.0} rpm"),
        );
        let mut percent = view.hold.throttle * 100.0;
        kit::slider(ui, "Throttle", &mut percent, 0.0..=100.0, 5.0, |v| {
            format!("{v:.0} %")
        });
        view.hold.throttle = percent / 100.0;
        if let Some(why) = why_not {
            // What the engine lacks, where it lacks a part.
            let lacks = (view.car.as_ref())
                .filter(|car| car.setup.engine.parts.fitted == Fitted::Lacking)
                .and_then(|car| {
                    crate::items::engine_lacks(&car.setup.build.catalogue, &car.setup.car)
                });
            match lacks {
                Some(lacks) => kit::warning(ui, &format!("{lacks}: it won't run.")),
                None => kit::warning(ui, why),
            }
        } else if !view.refused.is_empty() {
            kit::warning(ui, &view.refused);
        }
        match view.tab {
            Tab::Runs => {
                if !view.news.is_empty() {
                    kit::warning(ui, view.news.trim());
                }
                shown_run(ui, view);
                run_list(ui, view);
            }
            Tab::Ecu if carburetted => carburettor(ui, view),
            Tab::Ecu => {
                if let Some(car) = &mut view.car {
                    crate::logs::view::dyno_rows(ui, &mut log, &mut viewer, car);
                    ecu_ui::tuning(ui, &mut view.ecu, car, &mut connection);
                }
            }
            Tab::Cams => cams(ui, view),
            Tab::Fuel => {
                if let Some(car) = &mut view.car {
                    ecu_ui::injectors(ui, car);
                    ecu_ui::knock(ui, car);
                    ecu_ui::egt(ui, car);
                }
            }
        }
    });
    if !drawn {
        // The trunk and parts are up in its place (`trunk`).
        return Ok(());
    }
    let view = &mut *view;
    // The hold under way follows the sliders, here and (told when they move) on the
    // server.
    if let (Some(car), Some(run)) = (&view.car, &mut view.rollers)
        && run.hold.is_some()
        && run.stage != Stage::Done
    {
        run.hold_at(car, view.hold);
        if run.hold != view.held {
            view.held = run.hold;
            if let Some(hold) = run.hold {
                connection.say(&crate::net::protocol::ToServer::Dyno(DynoAsk::Hold(hold)));
            }
        }
    }
    if let (Some(car), Some(run)) = (&mut view.car, &mut view.rollers)
        && stop
    {
        run.stop(car);
        connection.say(&crate::net::protocol::ToServer::Dyno(DynoAsk::Stop));
    }
    if again || hold {
        if let Ok(mut car) = cars.single_mut() {
            view.ask_run(&mut car, &mut connection, hold);
        }
        if again {
            view.tab = Tab::Runs;
        }
    }
    if out {
        leave(&mut stage, view, (&mut cars, Some(&mut connection)));
    }
    Ok(())
}

/// The shown run: power and torque at the wheels (solid) and at the crank (dashed), the
/// peaks, and its name and notes to edit.
fn shown_run(ui: &mut egui::Ui, view: &mut DynoView) {
    let Some(i) = view.shown.filter(|&i| i < view.runs.len()) else {
        ui.label("No runs yet.");
        return;
    };
    let mut lines = Vec::new();
    if let Some(other) = view.compared.and_then(|k| view.runs.get(k)) {
        for (value, axis) in [
            (Sample::wheel_hp as fn(&Sample) -> f32, Axis::Power),
            (Sample::wheel_torque, Axis::Torque),
        ] {
            lines.push(Line {
                points: other.line(value),
                axis,
                color: COMPARED,
                dashed: false,
                name: None,
            });
        }
    }
    let run = &view.runs[i];
    for (value, axis, color, dashed, name) in [
        (
            Sample::wheel_hp as fn(&Sample) -> f32,
            Axis::Power,
            POWER,
            false,
            "wheels ",
        ),
        (Sample::crank_hp, Axis::Power, POWER, true, "crank "),
        (Sample::wheel_torque, Axis::Torque, TORQUE, false, "wheels "),
        (|s: &Sample| s.crank, Axis::Torque, TORQUE, true, "crank "),
    ] {
        lines.push(Line {
            points: run.line(value),
            axis,
            color,
            dashed,
            name: Some(name),
        });
    }
    // The shown run on top of the one compared with.
    let compared = lines.len() - 4;
    lines.rotate_left(compared);
    kit::section(
        ui,
        &format!(
            "#{} {} on {}, pulled in gear {}",
            run.number, run.car, run.fuel, run.gear
        ),
    );
    chart(ui, &lines, 250.0);
    kit::note(
        ui,
        "Solid: at the wheels. Dashed: at the crank. Orange: power (hp, right). Blue: \
         torque (N·m, left); at the wheels, it's their power over the engine's speed.",
    );
    let (wheel_rpm, wheel_hp) = run.peak(Sample::wheel_hp);
    let (crank_rpm, crank_hp) = run.peak(Sample::crank_hp);
    let (wheel_torque_rpm, wheel_torque) = run.peak(Sample::wheel_torque);
    let (crank_torque_rpm, crank_torque) = run.peak(|s| s.crank);
    kit::info(
        ui,
        &format!("Wheels: {wheel_hp:.0} hp at {wheel_rpm:.0} rpm"),
        &format!("{wheel_torque:.0} N·m at {wheel_torque_rpm:.0} rpm"),
    );
    kit::info(
        ui,
        &format!("Crank: {crank_hp:.0} hp at {crank_rpm:.0} rpm"),
        &format!("{crank_torque:.0} N·m at {crank_torque_rpm:.0} rpm"),
    );
    if crank_hp > 0.0 {
        let lost = (1.0 - wheel_hp / crank_hp) * 100.0;
        kit::note(
            ui,
            &format!(
                "{lost:.0} % of the peak power doesn't reach the rollers: the gearbox and \
                 differentials, the tires, and spinning up the engine and wheels."
            ),
        );
    }
    if !run.broke.is_empty() {
        kit::warning(
            ui,
            &format!("Broke during the run: {}", run.broke.join(", ")),
        );
    }
    if let Some((from, ahead)) = run.slipped {
        kit::warning(
            ui,
            &format!(
                "The clutch slipped from {from:.0} rpm, the engine running up to {ahead:.0} \
                 rpm ahead of the rollers: past there the curve shows the clutch, not the \
                 engine. A stronger clutch holds more torque."
            ),
        );
    }
    let run = &mut view.runs[i];
    kit::text_field(ui, &mut run.name, "Name", 1);
    kit::text_field(
        ui,
        &mut run.notes,
        "Notes: what was changed, the weather, …",
        2,
    );
}

/// Every run, newest first: pick one to show; compare the shown one with another, or
/// delete it.
fn run_list(ui: &mut egui::Ui, view: &mut DynoView) {
    let mut delete = None;
    if let Some(shown) = view.shown.filter(|&i| i < view.runs.len()) {
        let mut options: Vec<Option<usize>> = vec![None];
        options.extend((0..view.runs.len()).rev().filter(|&k| k != shown).map(Some));
        if options.len() > 1 {
            let runs = &view.runs;
            kit::pick(
                ui,
                "Compare with",
                &mut view.compared,
                &options,
                |k| match k {
                    Some(k) => format!("#{} {}", runs[k].number, runs[k].name),
                    None => "nothing".to_string(),
                },
            );
        }
        if kit::button(ui, "Delete this run").clicked() {
            delete = Some(shown);
        }
    }
    kit::section(ui, &format!("Runs ({})", view.runs.len()));
    for (i, run) in view.runs.iter().enumerate().rev() {
        let (_, wheel) = run.peak(Sample::wheel_hp);
        let (_, crank) = run.peak(Sample::crank_hp);
        let mark = if view.shown == Some(i) { "● " } else { "" };
        let label = format!("{mark}#{} {}", run.number, run.name);
        let detail = format!(
            "{} on {}: {wheel:.0} whp / {crank:.0} hp",
            run.car, run.fuel
        );
        if kit::button_with(ui, &label, &detail).clicked() {
            view.shown = Some(i);
            if view.compared == Some(i) {
                view.compared = None;
            }
        }
    }
    let Some(i) = delete else {
        return;
    };
    view.runs.remove(i);
    let shift = |index: Option<usize>| match index {
        Some(k) if k == i => None,
        Some(k) if k > i => Some(k - 1),
        other => other,
    };
    view.shown = shift(view.shown).or(view.runs.len().checked_sub(1));
    view.compared = shift(view.compared).filter(|&k| Some(k) != view.shown);
}

/// The cam gears' timing and the wastegate's spring of the car on the rollers, applied
/// when asked: right away if the engine's maps are at hand, else once the server has sent
/// them (a cam's timing changes how the cylinders breathe; see `wait_for_maps`), with the
/// old engine running meanwhile.
/// The tune stays (it's what's to be retuned); the engine keeps its wear.
fn cams(ui: &mut egui::Ui, view: &mut DynoView) {
    let running = view.running();
    let Some(car) = &view.car else {
        return;
    };
    let fitted = &car.setup.engine.parts;
    let draft = view.draft.get_or_insert_with(|| fitted.clone());
    // A cam gear's slider (degrees).
    let gear = |ui: &mut egui::Ui, label: &str, timing: &mut f32| {
        kit::slider(ui, label, timing, -10.0..=10.0, 1.0, |v| format!("{v:.0}°"));
    };
    if draft.one_cam() {
        // One cam works both rows of valves: its gear moves them together.
        gear(ui, "Cam advance", &mut draft.intake_timing);
        kit::note(
            ui,
            "An adjustable cam gear: one cam works all the valves, so advancing it opens and \
             closes the intakes and the exhausts earlier alike. Advanced, it fills better low \
             down; retarded, it breathes better high up.",
        );
    } else {
        gear(ui, "Intake cam advance", &mut draft.intake_timing);
        gear(ui, "Exhaust cam retard", &mut draft.exhaust_timing);
        kit::note(
            ui,
            "Adjustable cam gears: advancing the intake cam fills better low down, retarding \
             it breathes better high up.",
        );
    }
    ui.add_enabled_ui(draft.has_turbo(), |ui| {
        kit::slider(
            ui,
            "Wastegate opens at",
            &mut draft.boost,
            0.3..=1.5,
            0.05,
            |v| format!("{v:.2} bar"),
        );
    });
    apply_draft(ui, view, running);
}

/// The carburettor's jets and the distributor's advance on the car on the rollers (its
/// "ECU": it has no maps to tune), applied as the cams are (the maps stay: the cylinders
/// breathe the same).
fn carburettor(ui: &mut egui::Ui, view: &mut DynoView) {
    let running = view.running();
    let Some(car) = &view.car else {
        return;
    };
    ecu_ui::readings(ui, car);
    let fitted = &car.setup.engine.parts;
    let draft = view.draft.get_or_insert_with(|| fitted.clone());
    let [jets, initial, mechanical, all_in] = Carburettor::RANGES;
    let carb = &mut draft.carburettor;
    kit::section(ui, "Carburettor");
    kit::slider(ui, "Main jets", &mut carb.jets, jets.0..=jets.1, 1.0, |v| {
        format!("No. {v:.0}")
    });
    kit::note(
        ui,
        &format!(
            "The fuel follows the air through the venturis; the jets set how much: each size \
             up 2.5 % more at every load (the factory's No. {:.0}). Rich is safe and a little \
             down on power; lean is hotter and, at full load, past about λ 0.95 down on \
             power too.",
            carburettor::FACTORY_JETS
        ),
    );
    kit::section(ui, "Distributor");
    kit::slider(
        ui,
        "Initial advance",
        &mut carb.initial,
        initial.0..=initial.1,
        1.0,
        |v| format!("{v:.0}°"),
    );
    kit::slider(
        ui,
        "Mechanical advance",
        &mut carb.mechanical,
        mechanical.0..=mechanical.1,
        1.0,
        |v| format!("{v:.0}°"),
    );
    kit::slider(
        ui,
        "All in by",
        &mut carb.all_in,
        all_in.0..=all_in.1,
        100.0,
        |v| format!("{v:.0} rpm"),
    );
    let at = |rpm: f32| carb.advance(rpm, 100e3, 1.0);
    kit::info(
        ui,
        "Spark at full throttle",
        &format!(
            "{:.0}° at 1500, {:.0}° at 3000, {:.0}° from {:.0} rpm",
            at(1500.0),
            at(3000.0),
            at(carb.all_in),
            carb.all_in
        ),
    );
    kit::note(
        ui,
        "The weights in the distributor swing out with the revs and turn the spark earlier, \
         on top of the initial advance at idle, all in by the speed set; at part throttle \
         the vacuum adds up to 12° more. More advance makes more power, until the engine \
         knocks: watch the knock on a run, it wears the pistons.",
    );
    apply_draft(ui, view, running);
}

/// The dyno's draft of the engine's settings (cams, boost, a carburettor's): applied
/// when asked, reverted, or baking meanwhile.
fn apply_draft(ui: &mut egui::Ui, view: &mut DynoView, running: bool) {
    let (Some(car), Some(draft)) = (&view.car, &mut view.draft) else {
        return;
    };
    let fitted = &car.setup.engine.parts;
    let changed = draft != fitted;
    // (Applying what waits for its maps already would only ask again.)
    let asked = (view.waiting.as_ref()).is_some_and(|waiting| waiting.parts == *draft);
    let apply = ui
        .add_enabled_ui(changed && !running && !asked, |ui| {
            kit::button(ui, "Apply (the tune stays)")
        })
        .inner
        .clicked();
    let revert = ui
        .add_enabled_ui(changed && !running, |ui| {
            kit::button(ui, "Back to how it is")
        })
        .inner
        .clicked();
    if revert {
        *draft = fitted.clone();
        view.waiting = None;
    }
    if let Some(waiting) = &view.waiting {
        let mut said = format!("Working out the engine… {:.0} s", waiting.waited);
        if running {
            said += " It's fitted once the run is over.";
        }
        kit::note(ui, &said);
    } else if running {
        kit::note(ui, "Not while the dyno runs.");
    } else if !view.status.is_empty() {
        kit::note(ui, &view.status);
    }
    if apply {
        let parts = draft.clone();
        try_parts(view, parts);
    }
}

/// The car on the rollers built of `parts` (only set otherwise): at once if their maps
/// are at hand (the engine's own, shipped or cached), else once the server sends them.
fn try_parts(view: &mut DynoView, parts: Parts) {
    let Some(car) = &view.car else {
        return;
    };
    let hardware = parts.hardware();
    let current = &car.setup.engine.build;
    let print = maps::fingerprint(&hardware);
    let at_hand = if print == maps::fingerprint(&current.hardware) {
        Some(current.maps.clone())
    } else {
        workshop::at_hand(&hardware)
    };
    view.status.clear();
    view.waiting = None;
    match at_hand {
        Some(maps) => fit(view, parts, hardware, maps),
        None => {
            view.waiting = Some(Waiting {
                parts,
                hardware,
                print,
                since: None,
                waited: 0.0,
            })
        }
    }
}

/// Asks the server for the maps of the build waiting, and fits it once they come and no
/// run is under way (or says why they won't).
pub(crate) fn wait_for_maps(
    mut view: ResMut<DynoView>,
    mut connection: ResMut<crate::net::Connection>,
    time: Res<Time<Real>>,
) {
    let running = view.running();
    let Some(waiting) = &mut view.waiting else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let since = *waiting.since.get_or_insert_with(|| {
        connection.bake_for(&waiting.parts);
        now
    });
    waiting.waited = now - since;
    if running {
        // A run under way is the server's, of the car as it was asked for: they wait for its end.
        return;
    }
    let Some((print, answer)) = connection.baked_for.take() else {
        return;
    };
    if print != waiting.print {
        // An answer to something asked before.
        return;
    }
    let waiting = view.waiting.take().expect("waiting");
    match answer {
        Ok(maps) => fit(&mut view, waiting.parts, waiting.hardware, maps),
        Err(why) => view.status = why,
    }
}

/// The car on the rollers with its engine built from `parts`, keeping its tune and wear.
fn fit(view: &mut DynoView, parts: Parts, hardware: EngineHardware, maps: EngineMaps) {
    let Some(car) = &mut view.car else {
        return;
    };
    let old = &car.setup.engine.build;
    let engine = EngineBuild {
        hardware,
        maps,
        ecu: old.ecu.clone(),
        fuel: old.fuel,
    };
    let damage = car.drivetrain.engine.damage;
    let setup = car.setup.changed(car.setup.build.clone(), parts, engine);
    *car = car.rebuilt(setup);
    car.drivetrain.engine.damage = damage;
    view.status = "Fitted.".to_string();
}
