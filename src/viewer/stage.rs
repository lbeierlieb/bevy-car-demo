//! The picture: what the page is about (`subject::Subject`), drawn with the game's own code
//! (`visuals`' cars and wheels, the body models' pieces, `mechanicals`' engine) on a plain
//! floor with a line every metre, in the space the panels leave. Dragging turns it, dragging
//! with the right button moves it, the wheel zooms.

use bevy::camera::Viewport;
use bevy::camera::primitives::MeshAabb;
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::PrimaryEguiContext;

use super::Viewer;
use super::library::Library;
use super::subject::Subject;
use crate::car::CarSetup;
use crate::geometry::fit::Bay;
use crate::geometry::{Pose, Solid, view};
use crate::items::{self, Item, Kind};
use crate::looks::Looks;
use crate::visuals::CarMaterial;

/// The camera's lens (rad), how far it stands off (in the subject's radii) and may go.
const FOV: f32 = 0.6;
const STAND_OFF: f32 = 4.0;
const ZOOM: std::ops::RangeInclusive<f32> = 0.2..=3.0;
/// How far it turns and zooms for the mouse (rad a point; a share a notch).
const TURN: f32 = 0.006;
const NOTCH: f32 = 0.12;
/// The floor's half size and its lines' width (m).
const FLOOR: f32 = 6.0;
const LINE: f32 = 0.008;

pub struct StagePlugin;

impl Plugin for StagePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(GlobalAmbientLight {
            brightness: crate::grade::AMBIENT,
            ..default()
        })
        .insert_resource(ClearColor(Color::srgb(0.55, 0.60, 0.66)))
        .add_plugins(crate::visuals::VisualsPlugin)
        .init_resource::<Stage>()
        .add_systems(Startup, setup)
        .add_systems(Update, (put, turn).chain().after(super::Told));
    }
}

/// What the picture shows and how it's looked at.
#[derive(Resource)]
pub struct Stage {
    /// What it's to show; the page says (`ui`).
    pub want: Subject,
    /// Where it is in the window (points), if there's room: the panels say.
    pub rect: Option<Rect>,
    /// What it shows, of which catalogue read (`Viewer::read`).
    shown: Option<(Subject, u32)>,
    /// The subject's middle and radius (m), and the camera's angles, zoom and the point it
    /// looks at, off the middle.
    middle: Vec3,
    radius: f32,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    aside: Vec3,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            want: Subject::None(String::new()),
            rect: None,
            shown: None,
            middle: Vec3::ZERO,
            radius: 1.0,
            yaw: 0.0,
            pitch: 0.0,
            zoom: 1.0,
            aside: Vec3::ZERO,
        }
        .faced()
    }
}

impl Stage {
    /// Looked at as a new subject is: from ahead, to its left (the sunny side) and above.
    fn faced(mut self) -> Self {
        self.face();
        self
    }

    pub fn face(&mut self) {
        (self.yaw, self.pitch, self.zoom) = (0.65, 0.3, 1.0);
        self.aside = Vec3::ZERO;
    }
}

/// Everything of the subject's.
#[derive(Component)]
struct Shown;

/// The floor and its lines.
#[derive(Component)]
struct Floor;

fn setup(
    mut commands: Commands,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) {
    crate::spawn_sun(&mut commands);
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: FOV,
            near: 0.02,
            ..default()
        }),
        bevy::camera::ShadowLodOrigin,
        crate::main_layers(),
    ));
    // The panels on a camera of their own over the whole window: the picture's is as big as
    // the space between them.
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        bevy::camera::visibility::RenderLayers::none(),
        PrimaryEguiContext,
    ));
    let mut plain = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color,
            perceptual_roughness: 0.95,
            ..default()
        })
    };
    let (floor, line) = (
        plain(Color::srgb(0.44, 0.46, 0.48)),
        plain(Color::srgb(0.36, 0.38, 0.40)),
    );
    let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let mut slab = |at: Vec3, size: Vec3, material: &Handle<StandardMaterial>| {
        let place = Transform::from_translation(at).with_scale(size);
        commands.spawn((
            Floor,
            Mesh3d(cube.clone()),
            MeshMaterial3d(material.clone()),
            place,
        ));
    };
    let across = 2.0 * FLOOR;
    slab(Vec3::Y * -0.05, Vec3::new(across, 0.1, across), &floor);
    for n in 0..=(across as i32) {
        let at = n as f32 - FLOOR;
        slab(Vec3::X * at, Vec3::new(LINE, 0.002, across), &line);
        slab(Vec3::Z * at, Vec3::new(across, 0.002, LINE), &line);
    }
}

/// Shows what's wanted, once it's another subject or another catalogue.
fn put(
    mut commands: Commands,
    viewer: Res<Viewer>,
    mut stage: ResMut<Stage>,
    old: Query<Entity, With<Shown>>,
    mut floor: Query<&mut Visibility, With<Floor>>,
    mut assets: Drawn,
) {
    let Some(library) = &viewer.library else {
        return;
    };
    let now = (stage.want.clone(), viewer.read);
    if stage.shown.as_ref() == Some(&now) {
        return;
    }
    // (The same car with its panels off is looked at as it was.)
    let same = (stage.shown.as_ref()).is_some_and(|(shown, _)| match (shown, &now.0) {
        (Subject::Car { trim: a, .. }, Subject::Car { trim: b, .. }) => a == b,
        (a, b) => a == b,
    });
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let (middle, radius) = show(&mut commands, library, &now.0, &mut assets);
    (stage.middle, stage.radius) = (middle, radius);
    if !same {
        stage.face();
        if let Subject::Bay { .. } = now.0 {
            // Into it from above, from the end the engine's nearer to.
            stage.pitch = 0.85;
            if stage.middle.z > 0.0 {
                stage.yaw += std::f32::consts::PI;
            }
        }
    }
    let nothing = matches!(now.0, Subject::None(_));
    for mut seen in &mut floor {
        seen.set_if_neq(match nothing {
            true => Visibility::Hidden,
            false => Visibility::Inherited,
        });
    }
    stage.shown = Some(now);
}

/// What a subject is drawn of.
#[derive(SystemParam)]
struct Drawn<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<CarMaterial>>,
    plain: ResMut<'w, Assets<StandardMaterial>>,
}

impl Drawn<'_> {
    /// `solids` in `material`, `up` over the floor.
    fn solids<'a>(
        &mut self,
        commands: &mut Commands,
        solids: impl IntoIterator<Item = &'a Solid>,
        material: StandardMaterial,
        up: f32,
    ) {
        commands.spawn((
            Shown,
            Mesh3d(self.meshes.add(view::mesh(solids, [1.0; 3]))),
            MeshMaterial3d(self.plain.add(material)),
            Transform::from_xyz(0.0, up, 0.0),
        ));
    }
}

/// Spawns `subject`; its middle and how far it reaches from there (m).
fn show(
    commands: &mut Commands,
    library: &Library,
    subject: &Subject,
    assets: &mut Drawn,
) -> (Vec3, f32) {
    let catalogue = library.catalogue();
    let car = |trim: usize| &catalogue.trims[trim].car;
    let chassis = |car: &Item| match car.def(catalogue).does {
        items::Does::Chassis(c) => Some(&catalogue.chassis[c]),
        _ => None,
    };
    let nothing = (Vec3::ZERO, 1.0);
    let Drawn {
        meshes, materials, ..
    } = assets;
    match subject {
        Subject::None(_) => nothing,
        Subject::Car { trim, panels } => {
            let mut car = car(*trim).clone();
            if !panels {
                strip(catalogue, &mut car);
            }
            let Some(setup) = CarSetup::looked_at(catalogue, &car, &[]) else {
                return nothing;
            };
            let looks = Looks::of(&setup);
            let motion = crate::scene::at_rest(&looks);
            // Its body's design frame is on the ground.
            let place = Transform::from_translation(-looks.body_offset);
            let middle = Vec3::Y * 0.4 * setup.build.chassis().body.height();
            let radius = 0.5 * setup.build.chassis().body.length;
            commands.spawn((Shown, looks, motion, place));
            (middle, radius)
        }
        Subject::Room { def, variant } => {
            let Some(geometry) = catalogue.geometry.in_size(*def, *variant).cloned() else {
                return nothing;
            };
            let solids = || {
                let shapes = geometry.shapes.iter();
                shapes.map(|shape| &shape.solid)
            };
            let points = view::points(&geometry.points);
            // (A wall is seen at its face, not as deep as it counts.)
            let mesh = view::mesh(solids(), [1.0; 3]);
            let bounds = [&mesh, &points]
                .into_iter()
                .filter_map(|mesh| mesh.get_aabb());
            let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
            for bounds in bounds {
                low = low.min(bounds.min().into());
                high = high.max(bounds.max().into());
            }
            if low.x > high.x {
                return nothing;
            }
            // (What's given in the car's frame is over the ground already.)
            let up = (0.03 - low.y).max(0.0);
            let walls =
                (geometry.shapes.iter()).all(|shape| matches!(shape.solid, Solid::Wall { .. }));
            let color = if walls { view::WALL } else { view::ROOM };
            assets.solids(commands, solids(), view::glass(color), up);
            commands.spawn((
                Shown,
                Mesh3d(assets.meshes.add(points)),
                MeshMaterial3d(assets.plain.add(StandardMaterial::default())),
                Transform::from_xyz(0.0, up, 0.0),
            ));
            let middle = (low + high) / 2.0 + Vec3::Y * up;
            (middle, (high - low).length().max(0.2) / 2.0)
        }
        Subject::Bay { car, .. } => {
            let bay = Bay::of(catalogue, car);
            let mut stripped = (**car).clone();
            strip(catalogue, &mut stripped);
            if let Some(setup) = CarSetup::looked_at(catalogue, &stripped, &[]) {
                let looks = Looks::of(&setup);
                let motion = crate::scene::at_rest(&looks);
                let place = Transform::from_translation(-looks.body_offset);
                commands.spawn((Shown, looks, motion, place));
            }
            assets.solids(commands, &bay.walls, view::glass(view::WALL), 0.0);
            assets.solids(commands, &bay.parts, view::glass(view::ROOM), 0.0);
            let hits: Vec<&Solid> = bay.hits.iter().flat_map(|hit| &hit.solids).collect();
            if !hits.is_empty() {
                assets.solids(commands, hits, view::through(view::RED), 0.0);
            }
            (bay.engine.unwrap_or(Vec3::Y * 0.4), 0.9)
        }
        Subject::Panel { trim, panel } => {
            let car = car(*trim);
            let mesh = chassis(car)
                .and_then(|chassis| crate::body::Model::get(chassis.body.model))
                .and_then(|model| model.panel_mesh(&items::dress(catalogue, car), *panel));
            let material = crate::visuals::body_material(materials);
            mesh.map_or(nothing, |mesh| {
                one(commands, mesh, meshes, MeshMaterial3d(material))
            })
        }
        Subject::Addon { def } => {
            let part = &catalogue.defs[*def];
            let items::Kind::Body(panel) = part.kind else {
                return nothing;
            };
            let mesh = part.addon.as_ref().map(|addon| {
                let angle = part.knobs.first().map_or(0.0, |knob| knob.default);
                crate::body::addons::Fitted {
                    panel,
                    addon: (**addon).clone(),
                    angle,
                    side: crate::body::Side::Right,
                    color: [0.35, 0.38, 0.42],
                }
                .mesh()
            });
            let material = crate::visuals::body_material(materials);
            mesh.map_or(nothing, |mesh| {
                one(commands, mesh, meshes, MeshMaterial3d(material))
            })
        }
        Subject::Brake { def } => {
            let mesh = match catalogue.defs[*def].does {
                items::Does::Disc(disc) => crate::rims::disc_mesh(&disc),
                items::Does::Caliper(caliper) => crate::rims::caliper_mesh(&caliper, false),
                _ => return nothing,
            };
            // (Its outside to the camera, as a wheel's.)
            let mesh = mesh.rotated_by(Quat::from_rotation_y(std::f32::consts::PI));
            let material = crate::visuals::body_material(materials);
            one(commands, mesh, meshes, MeshMaterial3d(material))
        }
        Subject::Spring { def, variant } => {
            let mesh = crate::springs::alone(&catalogue.defs[*def], *variant);
            let material = crate::visuals::body_material(materials);
            mesh.map_or(nothing, |mesh| {
                one(commands, mesh, meshes, MeshMaterial3d(material))
            })
        }
        Subject::Drive { def } => {
            let solids: Vec<Solid> = match catalogue.defs[*def].does {
                items::Does::Clutch(k) => {
                    crate::geometry::shafts::clutch(&catalogue.clutches[k]).into()
                }
                _ => (catalogue.geometry.of(*def).iter())
                    .flat_map(|geometry| &geometry.shapes)
                    .map(|shape| shape.solid.clone())
                    .collect(),
            };
            if solids.is_empty() {
                return nothing;
            }
            // (Mounts lie as in their car: about their own middle here.)
            let middle = solids.iter().map(Solid::middle).sum::<Vec3>() / solids.len() as f32;
            let here = Pose::shifted(-middle);
            let solids: Vec<Solid> = solids.iter().map(|solid| solid.placed(&here)).collect();
            let mesh = view::solid_mesh(&solids);
            let material = crate::visuals::body_material(materials);
            one(commands, mesh, meshes, MeshMaterial3d(material))
        }
        Subject::Exhaust { def } => {
            let (items::Kind::Piping(stage), items::Does::Piping(part)) =
                (catalogue.defs[*def].kind, &catalogue.defs[*def].does)
            else {
                return nothing;
            };
            let mesh = crate::mechanicals::exhaust_alone(stage, part);
            let material = crate::visuals::body_material(materials);
            one(commands, mesh, meshes, MeshMaterial3d(material))
        }
        Subject::Engine { trim } => {
            let car = car(*trim);
            let Some(chassis) = chassis(car) else {
                return nothing;
            };
            let mesh = crate::mechanicals::engine_alone(catalogue, chassis, car);
            let material = crate::visuals::body_material(materials);
            one(commands, mesh, meshes, MeshMaterial3d(material))
        }
        Subject::Wheel { design, rim, tire } => {
            let look = &catalogue.designs[*design].look;
            let mut top: f32 = 0.0;
            for (mesh, material, place) in
                crate::visuals::wheel_alone(look, *rim, *tire, &mut *meshes, &mut *materials)
            {
                top = top.max(2.0 * place.translation.y);
                commands.spawn((Shown, Mesh3d(mesh), MeshMaterial3d(material), place));
            }
            (Vec3::Y * top / 2.0, 0.62 * top)
        }
    }
}

/// Takes `item`'s body panels off, wherever they hang, as the shops would.
fn strip(catalogue: &crate::catalogue::Catalogue, item: &mut Item) {
    let slots = &item.def(catalogue).slots;
    for (slot, fitted) in slots.iter().zip(&mut item.slots) {
        if matches!(slot.kind, Kind::Body(_)) {
            *fitted = None;
        }
    }
}

/// Spawns one mesh, standing on the floor in its middle; its middle and radius.
fn one(
    commands: &mut Commands,
    mesh: Mesh,
    meshes: &mut Assets<Mesh>,
    material: MeshMaterial3d<CarMaterial>,
) -> (Vec3, f32) {
    let Some(size) = mesh.get_aabb() else {
        return (Vec3::ZERO, 1.0);
    };
    let (center, half) = (Vec3::from(size.center), Vec3::from(size.half_extents));
    let up = half.y + 0.05;
    let place = Transform::from_translation(Vec3::Y * up - center);
    commands.spawn((Shown, Mesh3d(meshes.add(mesh)), material, place));
    (Vec3::Y * up, half.length().max(0.1))
}

/// The camera round the subject, moved by the mouse over the picture, drawing where the
/// panels leave room.
fn turn(
    mut stage: ResMut<Stage>,
    (buttons, keys): (Res<ButtonInput<MouseButton>>, Res<ButtonInput<KeyCode>>),
    (motion, scroll): (Res<AccumulatedMouseMotion>, Res<AccumulatedMouseScroll>),
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&mut Camera, &mut Transform), With<Camera3d>>,
) {
    let (mut camera, mut transform) = camera.into_inner();
    let stage = &mut *stage;
    // (Over a panel the shield keeps the mouse from us.)
    let drag = motion.delta;
    if buttons.pressed(MouseButton::Left) {
        stage.yaw -= drag.x * TURN;
        stage.pitch = (stage.pitch + drag.y * TURN).clamp(-1.4, 1.5);
    }
    stage.zoom = (stage.zoom * (1.0 - NOTCH * scroll.delta.y.clamp(-3.0, 3.0)))
        .clamp(*ZOOM.start(), *ZOOM.end());
    if keys.just_pressed(KeyCode::KeyR) {
        stage.face();
    }
    // (The design frame's front is -z.)
    let turned = Quat::from_rotation_y(stage.yaw) * Quat::from_rotation_x(stage.pitch);
    // Farther off in a picture higher than it's wide, so the sides fit.
    let slim = (stage.rect).map_or(1.0, |rect| (rect.height() / rect.width().max(1.0)).max(1.0));
    let off = turned * Vec3::NEG_Z * STAND_OFF * slim * stage.radius * stage.zoom;
    let looking = Transform::from_translation(off).looking_at(Vec3::ZERO, Vec3::Y);
    if buttons.pressed(MouseButton::Right) || buttons.pressed(MouseButton::Middle) {
        let step = 0.0015 * STAND_OFF * stage.radius * stage.zoom;
        let moved = looking.rotation * Vec3::new(-drag.x, drag.y, 0.0) * step;
        stage.aside = (stage.aside + moved).clamp_length_max(3.0 * stage.radius);
    }
    let target = stage.middle + stage.aside;
    transform.set_if_neq(looking.with_translation(target + off));
    let scale = window.scale_factor();
    let view = stage
        .rect
        .filter(|rect| rect.width() > 8.0 && rect.height() > 8.0);
    let viewport = view.map(|rect| {
        let whole = window.physical_size();
        let from = (rect.min * scale).as_uvec2().min(whole);
        Viewport {
            physical_position: from,
            physical_size: (rect.size() * scale).as_uvec2().min(whole - from),
            ..default()
        }
    });
    let shown = (viewport.as_ref())
        .is_some_and(|view| view.physical_size.x > 0 && view.physical_size.y > 0);
    if camera.is_active != shown {
        camera.is_active = shown;
    }
    let same = |a: &Viewport, b: &Viewport| {
        (a.physical_position, a.physical_size) == (b.physical_position, b.physical_size)
    };
    let changed = match (&camera.viewport, &viewport) {
        (Some(had), Some(now)) => !same(had, now),
        (had, now) => had.is_some() != now.is_some(),
    };
    if shown && changed {
        camera.viewport = viewport;
    }
}
