//! The rocket drawn (the game's, cosmetic): every car whose states carry a rocket
//! (`CarState::rocket`, see `flight`) gets the shell round it, posed by the trip's clock as
//! of when the car is shown (`RemoteCar::rocket_at`), so the shell moves with the car
//! along the server's path: the shell growing round it from the ground up (the floor
//! rising, the petals folding up and closed), the flame, the parachute, the retro
//! rockets, the petals opening and the shell sinking away. Smoke goes into the tires'
//! particles (`spray::Plumes`, so it follows the particles setting), a scorch mark is
//! left where it took off (fading over `SCORCH_LIFE`, by handles of stepped materials,
//! never a material written).
//!
//! Its model comes from the server as any model (`Connection::rocket`); until it has come
//! nothing is drawn. Our own car's rocket is drawn the same way: while the server has our
//! car, the remote copy of it is what's seen (`client::spectate`).

use bevy::camera::visibility::{RenderLayers, VisibilityRange};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;

use super::flight::{
    ARCING, BURNOUT, CATCH, CAUGHT, GROW, LANDED, LAUNCHED, OPEN, OPENED, RETROS, TRIP,
};
use super::shell::{AXIS, Fit, LOWER_HINGE, RADIUS, REFERENCE, RISERS, TAIL, UPPER_HINGE};
use crate::body::model::ROCKET_PIECES;
use crate::graphics::{EndsInFog, Graphics};
use crate::looks::Looks;
use crate::maths;
use crate::net::client::{Connection, Leave, Leaving, RemoteCar};
use crate::spray::{Plume, Plumes};
use crate::terrain::Terrain;

/// The render layer of what's drawn above the cloud sea (`clouds`): the rocket, the car in
/// it, the sky, the sun and the clouds are on it as well as on the main layer.
pub const ALOFT: usize = 3;

/// The paint of the shell (linear: white), the red is the model's `TailLamp`.
const PAINT: [f32; 3] = [0.86, 0.87, 0.88];
/// How far the petals open (rad): the lower ones about their hinges on the floor, the top
/// ones about theirs on the lower ones' tops, lying out on the ground.
const LOWER_OPEN: f32 = 1.75;
const UPPER_OPEN: f32 = 1.3;
/// How far down the shell sinks into the ground falling away (its heights, reference).
const SINK: f32 = 2.6;
/// The flame: its length behind the nozzle and its radius at the nozzle (reference), how
/// fast it flickers (rad/s); the retro rockets' (straight down from under the floor).
const FLAME: (f32, f32) = (3.2, 0.5);
const FLICKER: f32 = 47.0;
const RETRO_FLAME: (f32, f32) = (1.1, 0.16);
/// The retro rockets under the floor (x, z, reference; as `rocket.py` puts them).
const RETRO_AT: [(f32, f32); 4] = [(-0.55, -1.6), (0.55, -1.6), (-0.55, 1.6), (0.55, 1.6)];
/// The engine burns from a little before the launch until this far into the arc (s).
const BURN: (f32, f32) = (LAUNCHED - 0.15, BURNOUT);
/// Smoke: puffs a second at the launch (where the flame meets the ground) and along the
/// climb, and the retro rockets' dust; how long a puff lives (s), its size (m, start and
/// grown), its colour.
const LAUNCH_SMOKE: f32 = 260.0;
const TRAIL_SMOKE: f32 = 90.0;
const RETRO_DUST: f32 = 120.0;
const SMOKE_LIFE: f32 = 4.5;
const SMOKE_SIZE: (f32, f32) = (1.6, 7.0);
const SMOKE: [f32; 4] = [0.78, 0.78, 0.77, 0.55];
const DUST: [f32; 4] = [0.55, 0.5, 0.42, 0.45];
/// The scorch mark: its radius (m), how long it fades (s), in how many steps.
const SCORCH_RADIUS: f32 = 3.2;
const SCORCH_LIFE: f32 = 90.0;
const SCORCH_STEPS: usize = 12;

pub struct ShowPlugin;

impl Plugin for ShowPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(bevy::app::HierarchyPropagatePlugin::<RenderLayers>::new(
            PostUpdate,
        ))
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (attach, pose, fade_scorches)
                .chain()
                .in_set(Posed)
                .after(crate::car::Placed)
                .run_if(resource_exists::<Connection>),
        )
        .add_systems(Leave, forget.in_set(Leaving::Gone));
    }
}

/// Where the rockets are posed for the frame (`Rocket::clock` read after it).
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Posed;

/// The shared look: the pieces' meshes (once the model has come), the materials.
#[derive(Resource)]
struct Kit {
    model: u64,
    pieces: Option<Pieces>,
    body: Handle<StandardMaterial>,
    flame: Handle<StandardMaterial>,
    flame_mesh: Handle<Mesh>,
    scorch_mesh: Handle<Mesh>,
    scorches: Vec<Handle<StandardMaterial>>,
}

struct Pieces {
    shell: Handle<Mesh>,
    /// `ROCKET_PIECES`' order: Petal.L, Petal.R, Petal.TL, Petal.TR, Chute.
    others: [Handle<Mesh>; 5],
}

/// On a car shut in a rocket's shell (from when it has grown round it until it opens):
/// its engine is heard faintly (`audio`).
#[derive(Component)]
pub struct ShutIn;

/// A rocket drawn round the remote car `car`.
#[derive(Component)]
pub struct Rocket {
    pub car: Entity,
    /// The trip's clock as drawn (s), and the cloud sea's base (m).
    pub clock: f32,
    pub clouds: f32,
    /// Whether it's left its scorch mark.
    scorched: bool,
    parts: Parts,
}

struct Parts {
    shell: Entity,
    /// Hinges: lower left, lower right, top left, top right.
    hinges: [Entity; 4],
    chute: Entity,
    flame: Entity,
    retros: [Entity; 4],
}

/// A scorch mark, and when it was made (our clock, s).
#[derive(Component)]
struct Scorch {
    made: f64,
    step: usize,
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let flame = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 0.62, 0.2, 0.85),
        emissive: LinearRgba::rgb(6.0, 2.6, 0.6),
        unlit: true,
        alpha_mode: AlphaMode::Add,
        cull_mode: None,
        ..default()
    });
    // A cone along -y from its base at the origin (turned to point where it burns).
    let flame_mesh = meshes.add(
        Cone {
            radius: 1.0,
            height: 1.0,
        }
        .mesh()
        .resolution(16)
        .build()
        .translated_by(Vec3::Y * 0.5)
        .rotated_by(Quat::from_rotation_x(std::f32::consts::PI)),
    );
    let scorch_mesh = meshes.add(
        Circle::new(SCORCH_RADIUS)
            .mesh()
            .resolution(24)
            .build()
            .rotated_by(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
    );
    let scorches = (0..SCORCH_STEPS)
        .map(|step| {
            let alpha = 0.8 * (1.0 - step as f32 / SCORCH_STEPS as f32);
            materials.add(StandardMaterial {
                base_color: Color::srgba(0.04, 0.035, 0.03, alpha),
                perceptual_roughness: 1.0,
                alpha_mode: AlphaMode::Blend,
                depth_bias: 20.0,
                ..default()
            })
        })
        .collect();
    let body = materials.add(StandardMaterial {
        perceptual_roughness: 0.45,
        ..default()
    });
    commands.insert_resource(Kit {
        model: 0,
        pieces: None,
        body,
        flame,
        flame_mesh,
        scorch_mesh,
        scorches,
    });
}

/// A rocket round every car whose states carry one (once the model is here), gone with
/// it; the model's meshes made once it comes.
#[allow(clippy::too_many_arguments)]
fn attach(
    mut commands: Commands,
    connection: Res<Connection>,
    graphics: Option<Res<Graphics>>,
    mut kit: ResMut<Kit>,
    mut meshes: ResMut<Assets<Mesh>>,
    cars: Query<(Entity, &RemoteCar, Option<&Looks>, Has<Propagate>)>,
    rockets: Query<(Entity, &Rocket)>,
) {
    if kit.model != connection.rocket {
        kit.model = connection.rocket;
        kit.pieces = None;
    }
    if kit.pieces.is_none()
        && let Some(model) = crate::body::Model::get(kit.model)
    {
        let mut piece = |name: &str| {
            let mesh = model.piece_mesh(name, PAINT).unwrap_or_else(empty);
            meshes.add(mesh)
        };
        kit.pieces = Some(Pieces {
            shell: piece("Shell"),
            others: ROCKET_PIECES.map(&mut piece),
        });
    }
    // Gone (or the car is): the rocket goes.
    for (entity, rocket) in &rockets {
        let flying = cars
            .get(rocket.car)
            .is_ok_and(|(_, car, ..)| car.latest().is_some_and(|state| state.rocket.is_some()));
        if !flying {
            commands.entity(entity).try_despawn();
            if let Ok((car, ..)) = cars.get(rocket.car) {
                commands.entity(car).try_remove::<(Propagate, ShutIn)>();
            }
        }
    }
    let Some(pieces) = &kit.pieces else {
        return;
    };
    for (entity, car, looks, layered) in &cars {
        let (Some(looks), Some(state)) = (looks, car.latest()) else {
            continue;
        };
        if state.rocket.is_none() || rockets.iter().any(|(_, rocket)| rocket.car == entity) {
            continue;
        }
        let fit = Fit::of(&looks.hull, looks.body_offset);
        let fogged = EndsInFog::with(graphics.as_deref());
        let parts = spawn_rocket(&mut commands, &kit, pieces, fogged);
        commands
            .spawn((
                Rocket {
                    car: entity,
                    clock: 0.0,
                    clouds: 0.0,
                    scorched: false,
                    parts: parts.1,
                },
                RocketFit(fit),
                Transform::default(),
                Visibility::Hidden,
                layers(),
            ))
            .add_children(&parts.0);
        // (The car in it is drawn above the clouds too.)
        if !layered {
            commands
                .entity(entity)
                .try_insert(bevy::app::Propagate(layers()));
        }
    }
}

type Propagate = bevy::app::Propagate<RenderLayers>;

/// The car's box the shell is stretched to.
#[derive(Component)]
struct RocketFit(Fit);

fn layers() -> RenderLayers {
    RenderLayers::from_layers(&[0, ALOFT])
}

fn empty() -> Mesh {
    crate::spray::empty_mesh()
}

/// The pieces under a rocket's root (in the reference frame: the root carries the fit).
fn spawn_rocket(
    commands: &mut Commands,
    kit: &Kit,
    pieces: &Pieces,
    fogged: (EndsInFog, VisibilityRange),
) -> (Vec<Entity>, Parts) {
    let solid = |commands: &mut Commands, mesh: &Handle<Mesh>, at: Transform| {
        commands
            .spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(kit.body.clone()),
                at,
                Visibility::Inherited,
                layers(),
                (EndsInFog, fogged.1.clone()),
            ))
            .id()
    };
    let shell = solid(commands, &pieces.shell, Transform::default());
    // The hinges: the lower ones on the floor's edges, the top ones on the lower ones'
    // tops; each piece's mesh under its hinge, put back by the hinge's place.
    let hinge = |commands: &mut Commands, mesh: &Handle<Mesh>, at: Vec3| {
        let piece = solid(commands, mesh, Transform::from_translation(-at));
        commands
            .spawn((Transform::from_translation(at), Visibility::Inherited))
            .add_child(piece)
            .id()
    };
    let [left, right, top_left, top_right, chute] = &pieces.others;
    let lower_left = hinge(commands, left, low(-1.0));
    let lower_right = hinge(commands, right, low(1.0));
    let upper_left = hinge(commands, top_left, high(-1.0));
    let upper_right = hinge(commands, top_right, high(1.0));
    // (The top hinges ride on the lower ones: their places relative to them.)
    commands
        .entity(upper_left)
        .insert(Transform::from_translation(hinges()[2]));
    commands
        .entity(upper_right)
        .insert(Transform::from_translation(hinges()[3]));
    commands.entity(lower_left).add_child(upper_left);
    commands.entity(lower_right).add_child(upper_right);
    let chute = solid(commands, chute, Transform::default());
    let glow = |commands: &mut Commands| {
        commands
            .spawn((
                Mesh3d(kit.flame_mesh.clone()),
                MeshMaterial3d(kit.flame.clone()),
                Transform::default(),
                Visibility::Hidden,
                NotShadowCaster,
                NotShadowReceiver,
                layers(),
                (EndsInFog, fogged.1.clone()),
            ))
            .id()
    };
    let flame = glow(commands);
    let retros = [
        glow(commands),
        glow(commands),
        glow(commands),
        glow(commands),
    ];
    let mut top = vec![shell, lower_left, lower_right, chute, flame];
    top.extend(retros);
    (
        top,
        Parts {
            shell,
            hinges: [lower_left, lower_right, upper_left, upper_right],
            chute,
            flame,
            retros,
        },
    )
}

/// Where a lower petal's hinge is on side `side` (-1 left, 1 right), and an upper one's
/// (reference frame).
fn low(side: f32) -> Vec3 {
    let (sin, cos) = (maths::sin(LOWER_HINGE), maths::cos(LOWER_HINGE));
    Vec3::new(side * RADIUS * cos, AXIS + RADIUS * sin, 0.0)
}

fn high(side: f32) -> Vec3 {
    let (sin, cos) = (maths::sin(UPPER_HINGE), maths::cos(UPPER_HINGE));
    Vec3::new(side * RADIUS * cos, AXIS + RADIUS * sin, 0.0)
}

/// The hinges' places under their parents: lower left and right on the root, upper left
/// and right on the lower ones.
fn hinges() -> [Vec3; 4] {
    [
        low(-1.0),
        low(1.0),
        high(-1.0) - low(-1.0),
        high(1.0) - low(1.0),
    ]
}

/// Each rocket posed by its trip's clock as its car is shown: the root on the car (its
/// box), the petals, the chute, the flames; smoke and the scorch mark.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn pose(
    mut commands: Commands,
    time: Res<Time>,
    real: Res<Time<Real>>,
    kit: Res<Kit>,
    terrain: Res<Terrain>,
    mut plumes: ResMut<Plumes>,
    cars: Query<(&RemoteCar, &Transform, Has<ShutIn>), Without<Rocket>>,
    mut rockets: Query<(&mut Rocket, &RocketFit, &mut Transform, &mut Visibility)>,
    mut parts: Query<(&mut Transform, &mut Visibility), (Without<Rocket>, Without<RemoteCar>)>,
) {
    let now = time.elapsed_secs();
    for (mut rocket, fit, mut root, mut shown) in &mut rockets {
        let Ok((car, drawn, shut)) = cars.get(rocket.car) else {
            continue;
        };
        let Some(state) = car.rocket_at(car.shown_at()) else {
            continue;
        };
        let fit = fit.0;
        let clock = state.clock;
        let closed = (GROW..LANDED).contains(&clock);
        if closed != shut {
            match closed {
                true => commands.entity(rocket.car).try_insert(ShutIn),
                false => commands.entity(rocket.car).try_remove::<ShutIn>(),
            };
        }
        (rocket.clock, rocket.clouds) = (clock, state.clouds);
        // Falling away: sunk into the ground, the car left standing on it.
        let away = smooth((clock - OPENED) / (TRIP - OPENED));
        let sunk = Vec3::Y * (-SINK * fit.scale().y * REFERENCE.y * away);
        let at = Transform {
            translation: drawn.translation + drawn.rotation * fit.center + sunk,
            rotation: drawn.rotation,
            scale: fit.scale(),
        };
        root.set_if_neq(at);
        shown.set_if_neq(Visibility::Inherited);
        // Growing: the floor rises from the ground, then the petals fold up, the lower
        // ones first; landed, the top ones open first and the lower ones lie down.
        let rise = smooth(clock / (0.35 * GROW));
        let mut set = |entity: Entity, transform: Transform, visible: bool| {
            if let Ok((mut t, mut v)) = parts.get_mut(entity) {
                t.set_if_neq(transform);
                v.set_if_neq(if visible {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        };
        let floor = Transform::from_translation(Vec3::Y * (-REFERENCE.y * (1.0 - rise)))
            .with_scale(Vec3::new(1.0, rise.max(0.02), 1.0));
        set(rocket.parts.shell, floor, true);
        let (lower, upper) = if clock < LANDED {
            (
                1.0 - smooth((clock - 0.3 * GROW) / (0.4 * GROW)),
                1.0 - smooth((clock - 0.6 * GROW) / (0.4 * GROW)),
            )
        } else {
            (
                smooth((clock - LANDED - 0.3 * OPEN) / (0.7 * OPEN)),
                smooth((clock - LANDED) / (0.6 * OPEN)),
            )
        };
        let [ll, lr, ul, ur] = rocket.parts.hinges;
        let [ll_at, lr_at, ul_at, ur_at] = hinges();
        let turned = |at: Vec3, angle: f32| {
            Transform::from_translation(at).with_rotation(Quat::from_rotation_z(angle))
        };
        let shut = rise > 0.98;
        set(
            ll,
            turned(ll_at, LOWER_OPEN * lower),
            shut || clock > 0.5 * GROW,
        );
        set(
            lr,
            turned(lr_at, -LOWER_OPEN * lower),
            shut || clock > 0.5 * GROW,
        );
        set(ul, turned(ul_at, UPPER_OPEN * upper), true);
        set(ur, turned(ur_at, -UPPER_OPEN * upper), true);
        // The chute: it opens over the rocket as it's caught, hangs, and folds as it lands.
        let opened = smooth((clock - CAUGHT) / CATCH);
        let folded = 1.0 - smooth((clock - LANDED) / 0.6);
        let open = opened * folded;
        let scale = fit.scale();
        let size = fit.length() / (TAIL - super::shell::NOSE) * (0.3 + 0.7 * open);
        let chute = Transform::from_translation(Vec3::Y * (REFERENCE.y + RISERS))
            .with_scale(Vec3::new(size / scale.x, size / scale.y, size / scale.z));
        set(rocket.parts.chute, chute, open > 0.01);
        // The flame behind the nozzle while the engine burns, flickering.
        let flicker = 1.0 + 0.12 * maths::sin(now * FLICKER) + 0.07 * maths::sin(now * 31.0);
        let burning = (BURN.0..BURN.1).contains(&clock);
        let thrust = smooth((clock - BURN.0) / 0.25) * (1.0 - smooth((clock - BURN.1 + 0.6) / 0.6));
        let length = FLAME.0 * thrust.max(0.05) * flicker;
        let flame = Transform::from_translation(Vec3::new(0.0, AXIS, TAIL))
            .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
            .with_scale(Vec3::new(FLAME.1, length, FLAME.1));
        set(rocket.parts.flame, flame, burning);
        let retro = (RETROS..LANDED).contains(&clock);
        for (k, &(x, z)) in RETRO_AT.iter().enumerate() {
            let length = RETRO_FLAME.0 * (flicker + 0.1 * k as f32);
            let at = Transform::from_translation(Vec3::new(x, -REFERENCE.y, z))
                .with_scale(Vec3::new(RETRO_FLAME.1, length, RETRO_FLAME.1));
            set(rocket.parts.retros[k], at, retro);
        }
        // Smoke where the flame meets the ground, and behind it as it climbs; the retros'
        // dust.
        let world = |p: Vec3| at.transform_point(p);
        let nozzle = world(Vec3::new(0.0, AXIS, TAIL));
        let ground = |p: Vec3| terrain.ground(p.x, p.z, p.y + 1.0).height;
        if burning {
            let below = Vec3::new(nozzle.x, ground(nozzle), nozzle.z);
            if nozzle.y - below.y < 25.0 {
                plumes.0.push(Plume {
                    at: below + Vec3::Y * 0.8,
                    velocity: Vec3::ZERO,
                    spread: 4.0,
                    rate: LAUNCH_SMOKE * thrust,
                    life: SMOKE_LIFE,
                    size: SMOKE_SIZE,
                    color: SMOKE,
                    lift: 0.6,
                });
            }
            let back = (at.rotation * Vec3::Z).normalize_or_zero();
            plumes.0.push(Plume {
                at: nozzle + back * FLAME.0 * fit.scale().z,
                velocity: back * 8.0,
                spread: 0.8,
                rate: TRAIL_SMOKE * thrust,
                life: SMOKE_LIFE * 0.7,
                size: (SMOKE_SIZE.0 * 0.6, SMOKE_SIZE.1 * 0.6),
                color: SMOKE,
                lift: 0.3,
            });
        }
        if retro {
            let middle = world(Vec3::new(0.0, -REFERENCE.y, 0.0));
            let below = Vec3::new(middle.x, ground(middle), middle.z);
            if middle.y - below.y < 15.0 {
                plumes.0.push(Plume {
                    at: below + Vec3::Y * 0.4,
                    velocity: Vec3::ZERO,
                    spread: 3.0,
                    rate: RETRO_DUST,
                    life: SMOKE_LIFE * 0.6,
                    size: (SMOKE_SIZE.0 * 0.7, SMOKE_SIZE.1 * 0.6),
                    color: DUST,
                    lift: 0.2,
                });
            }
        }
        // Lifting off, it leaves its scorch mark under the tail.
        if !rocket.scorched && clock > LAUNCHED + 0.2 && clock < ARCING {
            rocket.scorched = true;
            let pivot = drawn.translation;
            let p = Vec3::new(pivot.x, 0.0, pivot.z);
            let on = terrain.ground(p.x, p.z, pivot.y + 50.0);
            commands.spawn((
                Scorch {
                    made: real.elapsed_secs_f64(),
                    step: 0,
                },
                Mesh3d(kit.scorch_mesh.clone()),
                MeshMaterial3d(kit.scorches[0].clone()),
                Transform::from_translation(Vec3::new(p.x, on.height + 0.04, p.z))
                    .with_rotation(Quat::from_rotation_arc(Vec3::Y, on.normal)),
                NotShadowCaster,
            ));
        }
    }
}

/// Scorch marks fade in steps (a handle swapped when the step changes) and go.
fn fade_scorches(
    mut commands: Commands,
    real: Res<Time<Real>>,
    kit: Res<Kit>,
    mut scorches: Query<(Entity, &mut Scorch, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let now = real.elapsed_secs_f64();
    for (entity, mut scorch, mut material) in &mut scorches {
        let age = (now - scorch.made) as f32 / SCORCH_LIFE;
        let step = (age * SCORCH_STEPS as f32) as usize;
        if step >= SCORCH_STEPS {
            commands.entity(entity).try_despawn();
        } else if step != scorch.step {
            scorch.step = step;
            material.0 = kit.scorches[step].clone();
        }
    }
}

/// Leaving: no rockets or scorch marks.
fn forget(
    mut commands: Commands,
    rockets: Query<Entity, With<Rocket>>,
    scorches: Query<Entity, With<Scorch>>,
) {
    for entity in rockets.iter().chain(&scorches) {
        commands.entity(entity).try_despawn();
    }
}

/// 0 below 0, 1 above 1, eased between.
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
