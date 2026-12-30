//! The cars' bodies (see `body`), and their wheels and suspension, made from each car's
//! `Looks` and posed every frame from its `Motion`; a rig's (a lorry's, `looks::Rig`)
//! body model and wheels from its `Rig`.
//!
//! Every car mesh has a `CarMaterial`: the standard material, wet after wading (darker
//! and glossier up to the water's line on the body and under it, all over the wheels and
//! suspension; `shaders/wet.wesl`), or all over in the rain (`rained`, from the shown
//! weather and the roads' wetness). The materials are shared: one set per `Finish` (a
//! ghost's, or how wet up to where, in a few steps, and what the body mirrors, `Around`),
//! made once when first needed, and a car's meshes take another set when its finish changes,
//! so cars still batch.

use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;

use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshTag;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::chassis::BarRun;
use crate::geometry::suspension::{Fitted, Stand, plated};
use crate::graphics::{EndsInFog, Graphics};
use crate::looks::{Ghost, Looks, Motion, Rig, Tint};
use crate::night::Lenses;
use crate::physics::springs::{Damper, Spring};
use crate::physics::suspension::{CornerPose, Linkage};
use crate::scene::InScene;
use crate::wading::Wade;
use crate::wheels::{Rim, TireSize};

/// How far from the camera another car's small parts are drawn (m): the arms, uprights,
/// springs, dampers, brakes and spokes (`PartKind::small`). Beyond, they're a pixel or two, and a moving
/// car's would all be posed and prepared again every frame; popping in is fine (user's
/// decision). Our own car's always are; every close view (the chase and driver's cameras,
/// the shops' scenes, watching) is well within.
const PARTS_RANGE: f32 = 40.0;
/// Another car's small parts are there only while it's near (`near_parts`): spawned once
/// it's within `PARTS_RANGE` and `PARTS_AHEAD` (so they're there before their range shows
/// them), despawned once it's beyond `PARTS_RANGE` and `PARTS_GONE` (a car at the edge
/// isn't spawned anew every frame).
const PARTS_AHEAD: f32 = 5.0;
const PARTS_GONE: f32 = 15.0;
/// Fore-aft spacing of each A-arm's two inner mounts.
const ARM_SPREAD: f32 = 0.18;
/// How far either way a trailing arm's two pivots are from its middle, and how thick a spring's seat
/// is (m).
const FORK: f32 = 0.13;
const SEAT: f32 = 0.006;
/// How opaque a ghost is.
const GHOST_ALPHA: f32 = 0.35;
/// How wet a car looks, in steps (of wet through), and its water's line on the body in
/// steps of this (m), up to `LINE_STEPS` of them.
const WET_STEPS: f32 = 8.0;
const LINE_STEP: f32 = 0.1;
const LINE_STEPS: f32 = 10.0;
/// The water's line on the wheels and suspension: all of them (m in their own frames).
const ALL_WET: f32 = 100.0;
/// A finish's line when the rain wets all of the car.
const RAINED: u8 = u8::MAX;
/// How grey the sky mirrored in the cars has gone, in steps.
const GREY_STEPS: f32 = 4.0;
/// How wet the rain makes a car, and the roads still wet after it.
const RAIN_WET: f32 = 0.55;
const DRYING_WET: f32 = 0.25;

/// The material of every car mesh (see the module).
pub type CarMaterial = ExtendedMaterial<StandardMaterial, WetLook>;

/// How wet a car mesh looks: wetness (x, 0..1), up to where (y, m in its own frame) and
/// how wet over that (z); what its paint and glass mirror (w, `Around::look`).
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
#[bind_group_data(Mirrors)]
pub struct WetLook {
    #[uniform(100)]
    pub look: Vec4,
    /// Whether they mirror the calculated surroundings at all (the shader is another).
    pub mirrors: bool,
}

/// `WetLook::mirrors`, by which the cars' pipelines differ.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Mirrors(bool);

impl From<&WetLook> for Mirrors {
    fn from(look: &WetLook) -> Self {
        Self(look.mirrors)
    }
}

impl MaterialExtension for WetLook {
    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/wet.wesl".into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.0
            && let Some(fragment) = &mut descriptor.fragment
        {
            fragment.shader_defs.push("CAR_REFLECTIONS".into());
        }
        Ok(())
    }
}

pub struct VisualsPlugin;

impl Plugin for VisualsPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/wet.wesl");
        app.add_plugins(MaterialPlugin::<CarMaterial>::default())
            .init_resource::<Shared>()
            .add_systems(
                Update,
                (
                    redraw_when_models_come,
                    retint,
                    add_car_meshes,
                    near_parts,
                    add_rig_meshes,
                    refinish,
                    pose_parts,
                    pose_rig_wheels,
                )
                    .chain()
                    // After the client's despawns (in `Placed`): these insert on cars.
                    .after(crate::looks::show_cars)
                    .after(crate::car::Placed),
            );
    }
}

#[derive(Clone, Copy)]
enum PartKind {
    /// Drawn popped (`rims::flat_tire_mesh`, flattened at the bottom) while
    /// `WheelMotion::flat`.
    Tire,
    /// A car's, of its design (`rims::rim_mesh`).
    Rim,
    /// A rig's rim, and one of its two crossed spokes, at this angle around the axle.
    Disc,
    Spoke(f32),
    Upright,
    /// The damper's body, its rod out of it, the seat its spring stands on, and the coil, which
    /// gets shorter (`geometry::suspension::stand`).
    Damper,
    Rod,
    Seat,
    Coil,
    /// Half of a live axle's leaf spring, ahead of the axle or behind it, and half of its beam.
    Leaf {
        rear: bool,
    },
    Beam,
    /// What holds the upper ends to the body.
    TopMount,
    /// An anti-roll bar's straight (at the left corners), and the lever to the arm.
    Bar,
    Lever,
    /// A brake's disc or drum, which turns with the wheel, and its caliper or backing plate,
    /// which doesn't (`rims`).
    Rotor,
    Caliper,
    /// A drive shaft and its two joints, which turn with the wheel (`geometry::shafts`).
    Shaft,
    InnerJoint,
    OuterJoint,
    /// A live axle's axle drive, and the prop shaft to it (at the left corner).
    AxleDrive,
    PropShaft,
    /// The two links of an A-arm: (upper arm?, front link?); a trailing arm's, side by side.
    ArmLink {
        upper: bool,
        front: bool,
    },
}

impl PartKind {
    /// Whether another car draws it only within `PARTS_RANGE`.
    fn small(self) -> bool {
        !matches!(self, PartKind::Tire | PartKind::Rim | PartKind::Disc)
    }
}

/// A car's body mesh, with what's under it.
#[derive(Component)]
struct Body;

#[derive(Component)]
struct Part {
    corner: usize,
    kind: PartKind,
    /// A tire's mesh whole and popped.
    tire: Option<[Handle<Mesh>; 2]>,
    /// How far out of the wheel's middle what its mesh is about is, along the axle (m).
    out: f32,
    /// Left unposed while no view saw it (`pose_parts`).
    stale: bool,
}

/// A brake's disc or caliper: its mesh, and how far out of the wheel's middle it's about
/// (`Part::out`).
type Brake = (Handle<Mesh>, f32);

/// What a car's corners have, to spawn its small parts (`PartKind::small`) when it comes
/// near (`near_parts`).
#[derive(Component)]
struct SmallParts {
    /// Each corner's spring and damper, with their meshes, and how far its wheel's middle is out of
    /// the bearing (m).
    springs: [Sprung; 4],
    /// Each axle's anti-roll bar: where it runs and its diameter (m).
    bars: [Option<(BarRun, f32)>; 2],
    /// Whether the front's top mounts are there.
    mounts: bool,
    /// Each corner's disc and caliper, each if there.
    brakes: [[Option<Brake>; 2]; 4],
    /// Each corner's drive shaft, if there's one that turns; a live axle's axle drive and prop shaft.
    shafts: [Option<Shaft>; 4],
    live: Option<LiveDrive>,
    /// Whether they're there.
    spawned: bool,
}

/// A drive shaft to draw: where its inner joint is (in the chassis' frame), how thick it is, and how
/// wide and long its joints are (m).
#[derive(Clone, Copy)]
struct Shaft {
    inner: Vec3,
    thick: f32,
    joints: [f32; 2],
}

/// A live axle's axle drive: its mesh about the axle's middle, how far ahead of that its pinion's
/// flange is, and the prop shaft's end at the gearbox (in the chassis' frame) and thickness (m).
#[derive(Clone)]
struct LiveDrive {
    mesh: Handle<Mesh>,
    nose: f32,
    prop: Option<(Vec3, f32)>,
}

/// A corner's spring and damper to draw: what they are, their meshes (a coil's, half a leaf
/// spring's; a damper's body),
/// and how far the wheel's middle is out of the knuckle's bearing (m).
#[derive(Clone, Default)]
struct Sprung {
    fitted: Fitted,
    spring: Option<Handle<Mesh>>,
    damper: Option<Handle<Mesh>>,
    out: f32,
}

/// A wheel as a car's is drawn, standing on the ground on its own (for the catalogue viewer):
/// each part's mesh, material and place.
#[cfg(editors)]
pub(crate) fn wheel_alone(
    look: &crate::rims::RimLook,
    rim: Rim,
    tire: Option<TireSize>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<CarMaterial>,
) -> Vec<(Handle<Mesh>, Handle<CarMaterial>, Transform)> {
    let of = Materials::parts(materials, Finish::default());
    let radius = tire.map_or(rim.radius() + 0.012, |tire| tire.radius());
    // (Its outside to the camera.)
    let place = Transform::from_translation(Vec3::Y * radius)
        .with_rotation(Quat::from_rotation_y(std::f32::consts::PI));
    let rim = (
        PartKind::Rim,
        crate::rims::rim_mesh(&rim, look, tire.is_none()),
    );
    let tire = tire.map(|tire| (PartKind::Tire, crate::rims::tire_mesh(&tire)));
    ([Some(rim), tire].into_iter().flatten())
        .map(|(kind, mesh)| (meshes.add(mesh), of.of(Some(kind)).clone(), place))
        .collect()
}

/// The material of a car's body, dry: its colours are in its mesh.
#[cfg(editors)]
pub(crate) fn body_material(materials: &mut Assets<CarMaterial>) -> Handle<CarMaterial> {
    let finish = Finish::default().among(Around::Sky(0));
    Materials::body(materials, finish)
}

/// Every rig's tire's and rim's mesh: a cylinder about y, scaled to each one's size.
fn wheel_mesh() -> Mesh {
    Cylinder::new(1.0, 1.0).mesh().resolution(14).build()
}

/// How much less far down a popped tire reaches than it rolls on (`tire::flat_radius`): what its
/// carcass gives under the car (m).
const FLAT_GIVES: f32 = 0.025;

/// Whether any view saw a car last frame, by its body's meshes (`Body`): a camera's, or
/// a light's for its shadow.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Sighted<'w, 's> {
    bodies: Query<'w, 's, &'static ViewVisibility, With<Body>>,
}

impl Sighted<'_, '_> {
    /// Whether a view saw the car with these `children` last frame: also a car with no
    /// body meshes (not drawn yet, or no visuals at all), where there's nothing to tell.
    pub fn saw(&self, children: Option<&Children>) -> bool {
        let mut bodies = children
            .into_iter()
            .flatten()
            .filter_map(|&child| self.bodies.get(child).ok())
            .peekable();
        bodies.peek().is_none() || bodies.any(|seen| seen.get())
    }
}

/// A corner as it stands: its linkage, and its spring and damper.
type Posed = (CornerPose, Stand);

/// A car's meshes (its body and parts), which go when its looks change.
type CarMeshes = Or<(With<Body>, With<Part>)>;

/// How many cars a frame get their meshes at most, nearest the camera first (our own car
/// always, besides): a batch coming at once (parked cars as their ground lands, traffic
/// appearing) made and uploaded all their meshes in one frame. A car waiting (`Undrawn`)
/// keeps the meshes it had, or isn't drawn yet for those frames.
const CARS_A_FRAME: usize = 3;

/// A car whose looks are new or changed but whose meshes wait for a later frame
/// (`CARS_A_FRAME`).
#[derive(Component)]
struct Undrawn;

/// A car whose looks are new or changed.
type NewCar = (
    Entity,
    &'static Looks,
    Option<&'static Children>,
    Has<Ghost>,
    Option<&'static Tint>,
);

/// What every car's meshes share: the materials (a set per finish), the wheel and bar
/// meshes, and each body (made once per chassis and dress), so that many cars (traffic)
/// cost little and batch.
#[derive(Resource, Default)]
struct Shared {
    materials: HashMap<Finish, Materials>,
    /// A rig's wheels'.
    wheel: Handle<Mesh>,
    bar: Handle<Mesh>,
    /// A rod a metre long and wide, for what's round and straight (`bar`).
    rod: Handle<Mesh>,
    /// A drive shaft's joint, as long and wide, with corners to see it turn by.
    joint: Handle<Mesh>,
    /// Each coil and each damper's body by its catalogue, part and size.
    springs: HashMap<(u64, usize, usize), Handle<Mesh>>,
    /// Each rim by its catalogue, design and size, bare or not, and each tire by its size, whole and popped.
    rims: HashMap<(u64, usize, Rim, bool), Handle<Mesh>>,
    tires: HashMap<TireSize, [Handle<Mesh>; 2]>,
    /// Each brake disc and caliper by its catalogue and part, a caliper with its pads or without; a
    /// live axle's axle drive.
    brakes: HashMap<(u64, usize, bool), Handle<Mesh>>,
    /// Each body with what's under it, one mesh (they share the material and the place):
    /// by catalogue, chassis, `Dress::key` (none before the game has the model) and the
    /// underside's `mechanicals::key`.
    shells: HashMap<(u64, usize, Option<u64>, u64), Handle<Mesh>>,
    /// What's under each body (see `mechanicals`), made once per chassis and tree, kept
    /// (its triangles' lists) to go with each body.
    unders: HashMap<(u64, usize, u64), crate::body::Builder>,
    /// Each chassis' lamp lenses, one mesh (`night::lenses_mesh`, lit by `night`).
    lamps: HashMap<(u64, usize, u64), Handle<Mesh>>,
    /// Rigs' bodies by model and paint, and their lamp lenses by model.
    rigs: HashMap<(u64, [u8; 3]), Handle<Mesh>>,
    rig_lamps: HashMap<u64, Handle<Mesh>>,
}

/// Every car's looks count as changed when a body model has come from the server, so the
/// cars drawn without a body before it are drawn again (and their head lights placed).
fn redraw_when_models_come(
    mut seen: Local<u32>,
    mut cars: Query<&mut Looks>,
    mut rigs: Query<&mut Rig>,
) {
    let came = crate::body::Model::came();
    if *seen != came {
        *seen = came;
        for mut looks in &mut cars {
            looks.set_changed();
        }
        for mut rig in &mut rigs {
            rig.set_changed();
        }
    }
}

impl Shared {
    fn materials(&mut self, assets: &mut Assets<CarMaterial>, finish: Finish) -> &Materials {
        // (Only the body mirrors: the other parts keep theirs whatever's around.)
        let bare = finish.among(Around::Nothing);
        (self.materials)
            .entry(bare)
            .or_insert_with(|| Materials::parts(assets, bare));
        if finish != bare && !self.materials.contains_key(&finish) {
            let made = Materials {
                paint: Materials::body(assets, finish),
                ..self.materials[&bare].clone()
            };
            self.materials.insert(finish, made);
        }
        &self.materials[&finish]
    }
}

/// What a car's paint and glass mirror (`Graphics::car_reflections`): nothing calculated
/// (the glass one colour of the sky), the open land under a sky that has gone grey this far
/// (of `GREY_STEPS`; the rest of the sky the shader takes from the view's fog and light),
/// or a lit room (the shops' scenes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Around {
    #[default]
    Nothing,
    Sky(u8),
    Room,
}

impl Around {
    /// As the weather `shown` makes the sky.
    fn sky(shown: &crate::weather::Conditions) -> Self {
        let grey = crate::weather::look::sky_look(shown).1;
        Self::Sky((grey.clamp(0.0, 1.0) * GREY_STEPS).round() as u8)
    }

    /// The shader's: how grey the sky is (0..1), below zero in a room.
    fn look(self) -> f32 {
        match self {
            Self::Nothing => 0.0,
            Self::Sky(grey) => f32::from(grey) / GREY_STEPS,
            Self::Room => -1.0,
        }
    }
}

/// How a car's meshes look: a ghost's (see-through, never wet), or solid and how wet up
/// to where, in steps (see `WET_STEPS`, `LINE_STEP`), and how wet over that line; and what's
/// mirrored in it (nothing in a ghost).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Finish {
    ghost: bool,
    wet: u8,
    line: u8,
    over: u8,
    around: Around,
}

impl Finish {
    /// The same with `around` mirrored in it.
    fn among(self, around: Around) -> Self {
        let around = if self.ghost { Around::Nothing } else { around };
        Self { around, ..self }
    }

    /// A car's: a ghost's, or as wet as the rain makes all of it (`rained`, 0..1), and up
    /// to the water's line as `wade` says where that's wetter.
    fn of(ghost: bool, wade: Option<&Wade>, rained: f32) -> Self {
        if ghost {
            return Self { ghost, ..default() };
        }
        let steps = |wet: f32| (wet.clamp(0.0, 1.0) * WET_STEPS).ceil() as u8;
        let rained = steps(rained);
        match wade {
            Some(wade) if steps(wade.wet) > rained => Self {
                ghost,
                wet: steps(wade.wet),
                line: (wade.line / LINE_STEP).ceil().clamp(1.0, LINE_STEPS) as u8,
                over: rained,
                ..default()
            },
            _ if rained > 0 => Self {
                ghost,
                wet: rained,
                line: RAINED,
                over: rained,
                ..default()
            },
            _ => Self::default(),
        }
    }

    /// The shader's wetness, line and wetness over it for the body (and what's under it),
    /// and for the wheels and suspension.
    fn looks(self) -> (Vec4, Vec4) {
        let wet = f32::from(self.wet) / WET_STEPS;
        let line = if self.line == RAINED {
            ALL_WET
        } else {
            f32::from(self.line) * LINE_STEP
        };
        (
            Vec4::new(
                wet,
                line,
                f32::from(self.over) / WET_STEPS,
                self.around.look(),
            ),
            Vec4::new(wet, ALL_WET, 0.0, 0.0),
        )
    }
}

/// How wet the rain makes a car (0..1): wet all over in rain, a little while the roads
/// are still wet after it.
pub fn rained(rain: f32, roads: f32) -> f32 {
    (RAIN_WET * crate::maths::smoothstep((0.0, 0.1), rain)).max(DRYING_WET * roads)
}

#[derive(Clone)]
struct Materials {
    paint: Handle<CarMaterial>,
    rubber: Handle<CarMaterial>,
    /// A car's rims (their colours are in their vertices), a rig's.
    rim: Handle<CarMaterial>,
    alloy: Handle<CarMaterial>,
    dark: Handle<CarMaterial>,
    metal: Handle<CarMaterial>,
}

impl Materials {
    fn material(ghost: bool, color: Color, roughness: f32, extension: WetLook) -> CarMaterial {
        ExtendedMaterial {
            base: StandardMaterial {
                base_color: if ghost {
                    color.with_alpha(GHOST_ALPHA)
                } else {
                    color
                },
                perceptual_roughness: roughness,
                alpha_mode: if ghost {
                    AlphaMode::Blend
                } else {
                    AlphaMode::Opaque
                },
                ..default()
            },
            extension,
        }
    }

    /// The body's (its colours are in its vertices).
    fn body(assets: &mut Assets<CarMaterial>, finish: Finish) -> Handle<CarMaterial> {
        let look = WetLook {
            look: finish.looks().0,
            mirrors: finish.around != Around::Nothing,
        };
        assets.add(Self::material(finish.ghost, Color::WHITE, 0.45, look))
    }

    /// All of a finish's.
    fn parts(assets: &mut Assets<CarMaterial>, finish: Finish) -> Self {
        let paint = Self::body(assets, finish);
        let look = WetLook {
            look: finish.looks().1,
            mirrors: false,
        };
        let mut flat = |color: Color, roughness: f32| {
            assets.add(Self::material(finish.ghost, color, roughness, look.clone()))
        };
        Self {
            paint,
            rubber: flat(Color::srgb(0.06, 0.06, 0.06), 0.9),
            rim: flat(Color::WHITE, 0.35),
            alloy: flat(Color::srgb(0.62, 0.64, 0.67), 0.4),
            dark: flat(Color::srgb(0.12, 0.12, 0.13), 0.6),
            metal: flat(Color::srgb(0.4, 0.42, 0.45), 0.7),
        }
    }

    /// A part's material (the body's without one).
    fn of(&self, part: Option<PartKind>) -> &Handle<CarMaterial> {
        match part {
            None => &self.paint,
            Some(PartKind::Tire) => &self.rubber,
            // (The brakes', dampers' and coils' colours are in their vertices too.)
            Some(
                PartKind::Rim
                | PartKind::Rotor
                | PartKind::Caliper
                | PartKind::Damper
                | PartKind::Coil
                | PartKind::Leaf { .. }
                | PartKind::AxleDrive,
            ) => &self.rim,
            Some(PartKind::Disc | PartKind::Rod) => &self.alloy,
            Some(
                PartKind::Spoke(_)
                | PartKind::TopMount
                | PartKind::InnerJoint
                | PartKind::OuterJoint,
            ) => &self.dark,
            Some(
                PartKind::Upright
                | PartKind::Seat
                | PartKind::Beam
                | PartKind::Bar
                | PartKind::Lever
                | PartKind::Shaft
                | PartKind::PropShaft
                | PartKind::ArmLink { .. },
            ) => &self.metal,
        }
    }
}

/// A car whose tint goes is drawn again (one that comes or changes is `add_car_meshes`'
/// own).
fn retint(mut gone: RemovedComponents<Tint>, mut cars: Query<&mut Looks>) {
    for entity in gone.read() {
        if let Ok(mut looks) = cars.get_mut(entity) {
            looks.set_changed();
        }
    }
}

/// The meshes of every car whose looks or tint are new or changed (the old ones go).
#[allow(clippy::type_complexity)]
fn add_car_meshes(
    mut commands: Commands,
    cars: Query<
        (NewCar, Has<crate::car::Car>, Option<&Transform>),
        Or<(Changed<Looks>, Changed<Tint>, With<Undrawn>)>,
    >,
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    old: Query<(), CarMeshes>,
    mut shared: ResMut<Shared>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<CarMaterial>>),
    (glow, graphics): (Option<Res<crate::night::Glow>>, Option<Res<Graphics>>),
) {
    let shared = &mut *shared;
    if shared.wheel == Handle::default() {
        shared.wheel = meshes.add(wheel_mesh());
        shared.bar = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        shared.rod = meshes.add(Cylinder::new(0.5, 1.0).mesh().resolution(10).build());
    }
    if shared.joint == Handle::default() {
        let joint = Cylinder::new(0.5, 1.0).mesh().resolution(6).build();
        let flat = joint
            .with_duplicated_vertices()
            .with_computed_flat_normals();
        shared.joint = meshes.add(flat);
    }
    let fogged = || EndsInFog::with(graphics.as_deref());
    // Ours first, then the others nearest the camera first.
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    let mut due: Vec<_> = (cars.iter())
        .map(|(car, ours, at)| {
            let away = (eye.zip(at)).map_or(0.0, |(eye, at)| eye.distance_squared(at.translation));
            (!ours, away, car)
        })
        .collect();
    due.sort_by(|a, b| {
        (a.0, a.1)
            .partial_cmp(&(b.0, b.1))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut drawn = 0;
    for (other, _, (entity, looks, children, ghost, tint)) in due {
        if other && drawn >= CARS_A_FRAME {
            commands.entity(entity).try_insert(Undrawn);
            continue;
        }
        drawn += usize::from(other);
        commands.entity(entity).try_remove::<Undrawn>();
        for &child in children.into_iter().flatten() {
            if old.contains(child) {
                commands.entity(child).despawn();
            }
        }
        let build = &looks.build;
        let mut dress = crate::items::dress(&build.catalogue, &looks.car);
        if let Some(tint) = tint {
            dress = dress.tinted(tint.0);
        }
        // The body with what's under it; no body until its model comes.
        let key = (build.catalogue.fingerprint(), build.chassis);
        let under_key = (key.0, key.1, crate::mechanicals::key(&looks.car));
        let shell_key = (key.0, key.1, Some(dress.key()), under_key.2);
        let (shell, body) = match shared.shells.get(&shell_key) {
            Some(shell) => (shell.clone(), true),
            None => {
                let under = shared.unders.entry(under_key).or_insert_with(|| {
                    let _span = crate::profile_span!("car meshes: an underside");
                    crate::mechanicals::underside(&build.catalogue, build.chassis(), &looks.car)
                });
                let (shell, drawn) = {
                    let _span = crate::profile_span!("car meshes: a body");
                    let holes =
                        crate::mechanicals::openings(&build.catalogue, build.chassis(), &looks.car);
                    build.chassis().body.shell(&dress, &holes, under)
                };
                let key = (
                    shell_key.0,
                    shell_key.1,
                    shell_key.2.filter(|_| drawn),
                    shell_key.3,
                );
                let shell = (shared.shells.entry(key))
                    .or_insert_with(|| meshes.add(shell))
                    .clone();
                (shell, drawn)
            }
        };
        // The lamps' lenses, one mesh. A ghost has them too, hidden (`night`), or a car
        // drawn while it was one (bought, or changed in a shop) would have none once it's
        // solid.
        // Those of a piece that isn't there go with it.
        let lamps = glow.as_ref().filter(|_| body).and_then(|glow| {
            let model = crate::body::model::Model::get(build.chassis().body.model)?;
            let off = model.lamps_off(&dress);
            let key = (key.0, key.1, off);
            let mesh = match shared.lamps.get(&key) {
                Some(mesh) => mesh.clone(),
                None => {
                    let _span = crate::profile_span!("car meshes: a chassis' lamps");
                    let lenses = crate::night::lenses_mesh(model.lamps_without(off));
                    let mesh = meshes.add(lenses);
                    shared.lamps.insert(key, mesh.clone());
                    mesh
                }
            };
            Some((mesh, glow.lamps.clone()))
        });
        // Each corner as it is: no wheel where there's none (the upright and the arms stay), a
        // rim without a tire bare.
        let parts = crate::items::corner_parts(&build.catalogue, &looks.car);
        let wheels = parts.map(|corner| {
            let (rim, tire) = corner.rim_and_tire(&build.catalogue);
            let bare = tire.is_none();
            let rim = rim.and_then(|rim| {
                let made = corner
                    .wheel?
                    .fitted(&build.catalogue, crate::items::Kind::Rim)
                    .next()?;
                let crate::items::Does::Rim(design) = made.def(&build.catalogue).does else {
                    return None;
                };
                let look = &build.catalogue.designs.get(design)?.look;
                let mesh = (shared.rims)
                    .entry((key.0, design, rim, bare))
                    .or_insert_with(|| meshes.add(crate::rims::rim_mesh(&rim, look, bare)));
                Some(mesh.clone())
            });
            let tire = tire.map(|tire| {
                let made = shared.tires.entry(tire).or_insert_with(|| {
                    let bead = tire.rim_radius();
                    let bottom = crate::physics::tire::flat_radius(tire.radius(), bead);
                    let bottom = (bottom - FLAT_GIVES).max(bead + 0.017);
                    let flat = crate::rims::flat_tire_mesh(&tire, bottom.min(tire.radius()));
                    [meshes.add(crate::rims::tire_mesh(&tire)), meshes.add(flat)]
                });
                made.clone()
            });
            (rim, tire)
        });
        // The brakes, where the knuckle and the hub hold them.
        let further = crate::items::wheels_out(&build.catalogue, &looks.car);
        let brakes: [_; 4] = std::array::from_fn(|n| {
            let (corner, axle) = (&parts[n], n / 2);
            let bearing = -(build.chassis().offset[axle] + further[axle]);
            let mut mesh = |part: Option<&crate::items::Item>, pads: bool| {
                let part = part?;
                let made = || match part.def(&build.catalogue).does {
                    crate::items::Does::Disc(disc) => Some(crate::rims::disc_mesh(&disc)),
                    crate::items::Does::Caliper(caliper) => {
                        Some(crate::rims::caliper_mesh(&caliper, pads))
                    }
                    _ => None,
                };
                let key = (key.0, part.def, pads);
                if let Some(mesh) = shared.brakes.get(&key) {
                    return Some(mesh.clone());
                }
                let mesh = meshes.add(made()?);
                shared.brakes.insert(key, mesh.clone());
                Some(mesh)
            };
            let face = corner.hub_of(&build.catalogue).map_or(0.0, |hub| hub.face);
            [
                mesh(corner.disc, false).map(|mesh| (mesh, bearing + face)),
                mesh(corner.caliper, corner.pads.is_some()).map(|mesh| (mesh, bearing)),
            ]
        });
        let top = (looks
            .car
            .fitted(&build.catalogue, crate::items::Kind::TopMounts)
            .next())
        .map(|mounts| &mounts.def(&build.catalogue).does);
        let plates = matches!(top, Some(crate::items::Does::TopMounts(Some(_))));
        let mounts = top.is_some();
        let springs = std::array::from_fn(|n| {
            let corner = &parts[n];
            let mut mesh = |part: Option<&crate::items::Item>, made: &dyn Fn() -> Option<Mesh>| {
                let part = part?;
                let key = (key.0, part.def, part.variant);
                if let Some(mesh) = shared.springs.get(&key) {
                    return Some(mesh.clone());
                }
                let mesh = meshes.add(made()?);
                shared.springs.insert(key, mesh.clone());
                Some(mesh)
            };
            let catalogue = &build.catalogue;
            let spring = corner.spring_of(catalogue);
            let damper = corner.damper_of(catalogue).map(|(damper, _)| damper);
            let coilover = |part: &crate::items::Item| {
                let does = &part.def(catalogue).does;
                matches!(does, crate::items::Does::Spring { coilover: true, .. })
            };
            Sprung {
                spring: mesh(corner.spring, &|| {
                    let (spring, size) = spring?;
                    let coilover = corner.spring.is_some_and(coilover);
                    Some(crate::springs::spring_mesh(&spring, &size, coilover))
                }),
                damper: mesh(corner.damper, &|| Some(crate::springs::body_mesh(&damper?))),
                fitted: Fitted {
                    spring,
                    damper,
                    perch: (corner.damper)
                        .and_then(|part| part.knob(catalogue, crate::items::PERCH))
                        .unwrap_or(0.0),
                    plated: match n < 2 {
                        true => plated(build, looks.axles[0].geometry.linkage, plates),
                        false => 0.0,
                    },
                },
                out: build.chassis().offset[n / 2] + further[n / 2],
            }
        });
        let bars = [0, 1].map(|axle| {
            let bar = crate::items::bar_of(&build.catalogue, &looks.car, axle)?;
            let bar = bar.roll_bar(&build.catalogue)?;
            Some((bar.run, f32::from(bar.diameter) / 1000.0))
        });
        let (shafts, live) = drive_looks(looks, build, |def, made| {
            (shared.brakes.entry((key.0, def, false)))
                .or_insert_with(|| meshes.add(made()))
                .clone()
        });
        let m = shared.materials(&mut materials, Finish::of(ghost, None, 0.0));
        let _span = crate::profile_span!("car meshes: spawned");
        // Dressed as it should be by `refinish`; the small parts come when it's near
        // (`near_parts`).
        commands
            .entity(entity)
            .remove::<Finish>()
            .insert((
                Visibility::default(),
                SmallParts {
                    springs,
                    bars,
                    mounts,
                    brakes,
                    shafts,
                    live,
                    spawned: false,
                },
            ))
            .with_children(|parent| {
                parent
                    .spawn((
                        Body,
                        Mesh3d(shell),
                        MeshMaterial3d(m.of(None).clone()),
                        Transform::from_translation(looks.body_offset),
                        fogged(),
                    ))
                    .with_children(|body| {
                        if let Some((mesh, material)) = lamps {
                            body.spawn((
                                Lenses { car: entity },
                                Mesh3d(mesh),
                                MeshMaterial3d(material),
                                MeshTag::new(0),
                                NotShadowCaster,
                                crate::night::lamp_shown(ghost),
                                fogged(),
                            ));
                        }
                    });
                for (corner, (rim, tire)) in wheels.into_iter().enumerate() {
                    let shod = tire.is_some();
                    if let Some(tire) = tire {
                        let (kind, mesh) = (PartKind::Tire, tire[0].clone());
                        let mut part =
                            spawn_part(parent, m, (corner, kind), mesh, other, &graphics);
                        part.entry::<Part>()
                            .and_modify(|mut part| part.tire = Some(tire));
                    }
                    if let Some(rim) = rim {
                        let kind = PartKind::Rim;
                        let mut part = spawn_part(parent, m, (corner, kind), rim, other, &graphics);
                        // (Inside the tire's shadow.)
                        if shod {
                            part.insert(NotShadowCaster);
                        }
                    }
                }
            });
    }
}

/// A part of a car's `corner`, as it looks there, with its range: another car's small
/// parts only within `PARTS_RANGE`, everything else to the fog's end.
fn spawn_part<'a>(
    parent: &'a mut bevy::ecs::hierarchy::ChildSpawnerCommands,
    m: &Materials,
    (corner, kind): (usize, PartKind),
    mesh: Handle<Mesh>,
    other: bool,
    graphics: &Option<Res<Graphics>>,
) -> EntityCommands<'a> {
    let mut part = parent.spawn((
        Part {
            corner,
            kind,
            tire: None,
            out: 0.0,
            stale: false,
        },
        Mesh3d(mesh),
        MeshMaterial3d(m.of(Some(kind)).clone()),
    ));
    if other && kind.small() {
        part.insert(VisibilityRange::abrupt(0.0, PARTS_RANGE));
    } else {
        part.insert(EndsInFog::with(graphics.as_deref()));
    }
    part
}

/// Another car's small parts (`PartKind::small`) are there only while it's near the
/// camera: spawned within `PARTS_RANGE` and `PARTS_AHEAD`, despawned beyond it and
/// `PARTS_GONE` (their range shows them from `PARTS_RANGE` in, as ever). Our own car's
/// always are, as are all of a car's where there's no camera.
#[allow(clippy::type_complexity)]
fn near_parts(
    mut commands: Commands,
    mut cars: Query<(
        Entity,
        &mut SmallParts,
        &Looks,
        Option<&Transform>,
        Has<crate::car::Car>,
        Option<&Finish>,
        Option<&Children>,
    )>,
    cameras: Query<&GlobalTransform, crate::mirrors::MainView>,
    parts: Query<&Part>,
    mut shared: ResMut<Shared>,
    mut materials: ResMut<Assets<CarMaterial>>,
    graphics: Option<Res<Graphics>>,
) {
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    for (entity, mut small, looks, at, ours, finish, children) in &mut cars {
        let away = (eye.zip(at)).map(|(eye, at)| eye.distance(at.translation));
        let near = |reach: f32| ours || away.is_none_or(|away| away < PARTS_RANGE + reach);
        if small.spawned && !near(PARTS_GONE) {
            small.spawned = false;
            for &child in children.into_iter().flatten() {
                if parts.get(child).is_ok_and(|part| part.kind.small()) {
                    commands.entity(child).try_despawn();
                }
            }
        } else if !small.spawned && near(PARTS_AHEAD) {
            small.spawned = true;
            // (A car drawn this frame has no finish yet: `refinish` dresses them all.)
            let (rod, joint) = (shared.rod.clone(), shared.joint.clone());
            let m = shared.materials(&mut materials, finish.copied().unwrap_or_default());
            let linkages = looks.axles.map(|axle| axle.geometry.linkage);
            let (bars, mounts) = (small.bars, small.mounts);
            let (shafts, live) = (small.shafts, small.live.clone());
            let (springs, brakes) = (small.springs.clone(), small.brakes.clone());
            commands.entity(entity).with_children(|parent| {
                for (corner, (spring, brake)) in springs.into_iter().zip(brakes).enumerate() {
                    for (kind, made) in [PartKind::Rotor, PartKind::Caliper].into_iter().zip(brake)
                    {
                        let Some((mesh, out)) = made else { continue };
                        let mut part =
                            spawn_part(parent, m, (corner, kind), mesh, !ours, &graphics);
                        part.entry::<Part>()
                            .and_modify(move |mut part| part.out = out);
                        // (In the tire's shadow, or the wheel well's.)
                        part.insert(NotShadowCaster);
                    }
                    let mut part = |kind, mesh: &Handle<Mesh>| {
                        let mesh = mesh.clone();
                        let mut part =
                            spawn_part(parent, m, (corner, kind), mesh, !ours, &graphics);
                        // (In the wheel's or the body's shadow.)
                        part.insert(NotShadowCaster);
                    };
                    let linkage = linkages[corner / 2];
                    match linkage {
                        Linkage::LiveAxle => part(PartKind::Beam, &rod),
                        Linkage::Arm => {}
                        _ => part(PartKind::Upright, &rod),
                    }
                    let arms: &[bool] = match linkage {
                        Linkage::Wishbone => &[false, true],
                        Linkage::Strut | Linkage::Arm => &[false],
                        Linkage::LiveAxle => &[],
                    };
                    for &upper in arms {
                        for front in [false, true] {
                            part(PartKind::ArmLink { upper, front }, &rod);
                        }
                    }
                    if let Some(body) = &spring.damper {
                        part(PartKind::Damper, body);
                        part(PartKind::Rod, &rod);
                    }
                    let coil = matches!(spring.fitted.spring, Some((Spring::Coil { .. }, _)));
                    match &spring.spring {
                        Some(mesh) if coil => {
                            part(PartKind::Coil, mesh);
                            part(PartKind::Seat, &rod);
                        }
                        Some(mesh) => {
                            part(PartKind::Leaf { rear: false }, mesh);
                            part(PartKind::Leaf { rear: true }, mesh);
                        }
                        None => {}
                    }
                    let held = spring.damper.is_some() || coil;
                    if held && (mounts || corner >= 2) {
                        part(PartKind::TopMount, &rod);
                    }
                    if shafts[corner].is_some() {
                        part(PartKind::Shaft, &rod);
                        part(PartKind::InnerJoint, &joint);
                        part(PartKind::OuterJoint, &joint);
                    }
                    if let Some(live) = live.as_ref().filter(|_| corner == 2) {
                        part(PartKind::AxleDrive, &live.mesh);
                        if live.prop.is_some() {
                            part(PartKind::PropShaft, &rod);
                        }
                    }
                    if bars[corner / 2].is_some() {
                        part(PartKind::Lever, &rod);
                        if corner % 2 == 0 {
                            part(PartKind::Bar, &rod);
                        }
                    }
                }
            });
        }
    }
}

/// A car whose finish changes (it becomes a ghost or stops being one, gets wetter or
/// dries a step, the sky goes a step greyer) gets that finish's materials, and so does one whose meshes are new; a rig
/// likewise (as wet as the rain makes it: it never wades).
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn refinish(
    mut commands: Commands,
    cars: Query<
        (
            Entity,
            Has<Ghost>,
            Option<&Wade>,
            Option<&Finish>,
            Option<&InScene>,
            &Children,
        ),
        With<Looks>,
    >,
    mut meshes: Query<(&mut MeshMaterial3d<CarMaterial>, Option<&Part>), CarMeshes>,
    rigs: Query<(Entity, Option<&Finish>, &Children), (With<Rig>, Without<Looks>)>,
    mut rig_meshes: Query<
        (&mut MeshMaterial3d<CarMaterial>, Option<&RigWheel>),
        (With<RigMesh>, Without<Body>, Without<Part>),
    >,
    mut shared: ResMut<Shared>,
    mut materials: ResMut<Assets<CarMaterial>>,
    weather: Option<Res<crate::weather::look::Shown>>,
    roads: Option<Res<crate::weather::look::Wet>>,
    graphics: Option<Res<Graphics>>,
) {
    // (Every car alike: the weather where the camera is.)
    let shown = weather.map(|weather| *weather).unwrap_or_default().0;
    let rained = rained(shown.rain, roads.map_or(0.0, |r| r.0));
    // (The catalogue viewer has no settings: all of it.)
    let on = graphics.is_none_or(|graphics| graphics.car_reflections);
    let outside = if on {
        Around::sky(&shown)
    } else {
        Around::Nothing
    };
    for (entity, ghost, wade, had, scene, children) in &cars {
        // (The gas station's scene is out in the open.)
        let around = match scene {
            Some(scene) if on && *scene != InScene::Gas => Around::Room,
            _ => outside,
        };
        let finish = Finish::of(ghost, wade, rained).among(around);
        if had == Some(&finish) {
            continue;
        }
        let m = shared.materials(&mut materials, finish);
        for &child in children {
            if let Ok((mut material, part)) = meshes.get_mut(child) {
                let of = m.of(part.map(|part| part.kind));
                material.set_if_neq(MeshMaterial3d(of.clone()));
            }
        }
        commands.entity(entity).insert(finish);
    }
    let finish = Finish::of(false, None, rained).among(outside);
    for (entity, had, children) in &rigs {
        if had == Some(&finish) {
            continue;
        }
        let m = shared.materials(&mut materials, finish);
        for &child in children {
            if let Ok((mut material, wheel)) = rig_meshes.get_mut(child) {
                let of = m.of(wheel.map(|wheel| wheel.kind));
                material.set_if_neq(MeshMaterial3d(of.clone()));
            }
        }
        commands.entity(entity).insert(finish);
    }
}

/// A rig's meshes (its body, lamps and wheels), which go when it changes.
#[derive(Component)]
struct RigMesh;

/// A rig's wheel: its axle (in `Rig::axles`), how far right of the middle (m), and which
/// part of it.
#[derive(Component)]
struct RigWheel {
    axle: usize,
    x: f32,
    kind: PartKind,
    /// Left unposed while no view saw it (`pose_rig_wheels`).
    stale: bool,
}

/// The meshes of every rig that's new or changed (the old ones go): its body model in its
/// paint, its lamps' lenses (lit by `night` as a car's) and its wheels, each a tire with a
/// rim and spokes to see it roll.
fn add_rig_meshes(
    mut commands: Commands,
    rigs: Query<(Entity, &Rig, Option<&Children>), Changed<Rig>>,
    old: Query<(), With<RigMesh>>,
    mut shared: ResMut<Shared>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<CarMaterial>>,
    (glow, graphics): (Option<Res<crate::night::Glow>>, Option<Res<Graphics>>),
) {
    let shared = &mut *shared;
    if shared.wheel == Handle::default() {
        shared.wheel = meshes.add(wheel_mesh());
        shared.bar = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        shared.rod = meshes.add(Cylinder::new(0.5, 1.0).mesh().resolution(10).build());
    }
    let fogged = || EndsInFog::with(graphics.as_deref());
    for (entity, rig, children) in &rigs {
        for &child in children.into_iter().flatten() {
            if old.contains(child) {
                commands.entity(child).despawn();
            }
        }
        // No body until its model comes.
        let model = crate::body::Model::get(rig.model);
        let body = model.as_ref().map(|model| {
            (shared.rigs.entry((rig.model, rig.paint)))
                .or_insert_with(|| {
                    let dress = crate::body::Dress {
                        shell: rig.paint.map(|c| f32::from(c) / 255.0),
                        pieces: Vec::new(),
                        wing: false,
                        wide: [false; 2],
                        sport: [false; 2],
                        flares: None,
                        addons: Vec::new(),
                    };
                    meshes.add(model.mesh(&dress))
                })
                .clone()
        });
        let lamps = (glow.as_ref().zip(model.as_ref())).map(|(glow, model)| {
            let mesh = (shared.rig_lamps)
                .entry(rig.model)
                .or_insert_with(|| meshes.add(crate::night::lenses_mesh(model.lamps())))
                .clone();
            (mesh, glow.lamps.clone())
        });
        let (wheel, bar) = (shared.wheel.clone(), shared.bar.clone());
        // (Dressed for the weather by `refinish`.)
        let m = shared.materials(&mut materials, Finish::default());
        commands
            .entity(entity)
            .remove::<Finish>()
            .insert(Visibility::default())
            .with_children(|parent| {
                let mut shell = parent.spawn((
                    RigMesh,
                    MeshMaterial3d(m.paint.clone()),
                    Transform::from_translation(rig.body_offset),
                    fogged(),
                ));
                if let Some(body) = body {
                    shell.insert(Mesh3d(body));
                }
                shell.with_children(|body| {
                    if let Some((mesh, material)) = lamps {
                        body.spawn((
                            RigMesh,
                            Lenses { car: entity },
                            Mesh3d(mesh),
                            MeshMaterial3d(material),
                            MeshTag::new(0),
                            NotShadowCaster,
                            crate::night::lamp_shown(false),
                            fogged(),
                        ));
                    }
                });
                for (axle, a) in rig.axles.iter().enumerate() {
                    // A twin's two tires side by side, a little apart.
                    let tires: &[f32] = if a.twin {
                        &[-0.5 - 0.02 / a.width, 0.5 + 0.02 / a.width]
                    } else {
                        &[0.0]
                    };
                    for side in [-1.0, 1.0] {
                        for &tire in tires {
                            let x = side * (a.track / 2.0 + tire * a.width);
                            let mut part = |kind: PartKind, mesh: &Handle<Mesh>| {
                                let mut part = parent.spawn((
                                    RigMesh,
                                    RigWheel {
                                        axle,
                                        x,
                                        kind,
                                        stale: false,
                                    },
                                    Mesh3d(mesh.clone()),
                                    MeshMaterial3d(m.of(Some(kind)).clone()),
                                ));
                                if kind.small() {
                                    part.insert(VisibilityRange::abrupt(0.0, PARTS_RANGE));
                                } else {
                                    part.insert(fogged());
                                }
                                // Inside the tire's shadow.
                                if !matches!(kind, PartKind::Tire) {
                                    part.insert(NotShadowCaster);
                                }
                            };
                            part(PartKind::Tire, &wheel);
                            part(PartKind::Disc, &wheel);
                            part(PartKind::Spoke(0.0), &bar);
                            part(PartKind::Spoke(FRAC_PI_2), &bar);
                        }
                    }
                }
            });
    }
}

/// A rig's wheels roll as its `Motion` says (the steered axle's as the first front
/// wheel, the others as the first rear one) and its steered ones steer. A wheel no view
/// saw last frame waits, as a car's parts do (`pose_parts`).
fn pose_rig_wheels(
    rigs: Query<(&Rig, Ref<Motion>)>,
    mut wheels: Query<(
        &mut RigWheel,
        &ChildOf,
        &mut Transform,
        Option<&ViewVisibility>,
    )>,
) {
    for (mut wheel, child_of, mut transform, seen) in &mut wheels {
        let Ok((rig, motion)) = rigs.get(child_of.parent()) else {
            continue;
        };
        if !motion.is_changed() && !wheel.is_added() && !wheel.stale {
            continue;
        }
        let unseen = !wheel.is_added() && seen.is_some_and(|seen| !seen.get());
        wheel.bypass_change_detection().stale = unseen;
        if unseen {
            continue;
        }
        let Some(a) = rig.axles.get(wheel.axle) else {
            continue;
        };
        let turning = if a.steered {
            motion.wheels[0]
        } else {
            motion.wheels[2]
        };
        let steer = if a.steered { turning.steer } else { 0.0 };
        let spinning = Quat::from_rotation_y(steer)
            * Quat::from_rotation_x(-turning.spin)
            * Quat::from_rotation_z(FRAC_PI_2);
        let (radius, width) = (a.radius, a.width);
        let rim = 0.62 * radius;
        let (rotation, scale) = match wheel.kind {
            PartKind::Tire => (spinning, Vec3::new(radius, width, radius)),
            PartKind::Disc => (spinning, Vec3::new(rim, width + 0.01, rim)),
            PartKind::Spoke(angle) => (
                spinning * Quat::from_rotation_y(angle),
                Vec3::new(1.9 * rim, width + 0.02, 0.22 * radius),
            ),
            _ => continue,
        };
        transform.set_if_neq(Transform {
            translation: rig.body_offset + Vec3::new(wheel.x, radius, a.z),
            rotation,
            scale,
        });
    }
}

/// Parts are children of the car, so they're posed directly in the chassis frame. Only
/// a part that's new or whose car's `Motion` changed is posed, and only what differs is
/// written: a car standing still (a parked car above all) costs next to nothing a frame.
/// Another car's part that no view saw last frame (beyond `PARTS_RANGE`, out of sight,
/// hidden) isn't posed (`stale`) until one does: it shows its last pose for that frame.
/// A car's corner is posed once a run for all its parts (`poses`, emptied every run).
#[allow(clippy::type_complexity)]
fn pose_parts(
    cars: Query<(
        &Looks,
        Ref<Motion>,
        Has<crate::car::Car>,
        Option<&SmallParts>,
    )>,
    mut parts: Query<(
        &mut Part,
        &ChildOf,
        &mut Transform,
        &mut Mesh3d,
        Option<&ViewVisibility>,
    )>,
    mut poses: Local<HashMap<Entity, [Option<Posed>; 4]>>,
) {
    poses.clear();
    for (mut part, child_of, mut transform, mut mesh, seen) in &mut parts {
        let car = child_of.parent();
        let Ok((looks, motion, ours, small)) = cars.get(car) else {
            continue;
        };
        if !motion.is_changed() && !part.is_added() && !part.stale {
            continue;
        }
        let wheel_motion = &motion.wheels[part.corner];
        let unseen = !ours && !part.is_added() && seen.is_some_and(|seen| !seen.get());
        part.bypass_change_detection().stale = unseen;
        if unseen {
            continue;
        }
        // A tire popped is drawn flat.
        let flat = wheel_motion.flat && part.tire.is_some();
        if let Some(tire) = &part.tire {
            let want = &tire[usize::from(flat)];
            if mesh.0 != *want {
                mesh.0 = want.clone();
            }
        }
        let corner = part.corner;
        let side = if corner.is_multiple_of(2) { -1.0 } else { 1.0 };
        let axle = &looks.axles[corner / 2];
        let linkage = axle.geometry.linkage;
        let sprung = small.map(|small| &small.springs[corner]);
        let (pose, stand) = *poses.entry(car).or_default()[corner].get_or_insert_with(|| {
            let pose = looks.corner_pose(corner, &motion.wheels);
            let (fitted, out) =
                sprung.map_or((Fitted::default(), 0.0), |made| (made.fitted, made.out));
            let stand = crate::geometry::suspension::stand(linkage, &pose, side, out, &fitted);
            (pose, stand)
        });
        let mm = |of: fn(&Damper) -> f32| {
            sprung
                .and_then(|made| made.fitted.damper)
                .map_or(0.0, |damper| of(&damper) / 1000.0)
        };
        let run = small.and_then(|small| small.bars[corner / 2]);
        let end = |side: f32| {
            let (run, _) = run.unwrap_or_default();
            let middle = Vec3::new(0.0, looks.body_offset.y, axle.z);
            crate::geometry::suspension::bar_end(&run, linkage, &pose, middle, side)
        };
        // Spinning about the axle (x); its outside is x, turned round on the left.
        let outwards = match corner % 2 {
            0 => Quat::from_rotation_y(std::f32::consts::PI),
            _ => Quat::IDENTITY,
        };
        let spinning = pose.upright * Quat::from_rotation_x(-wheel_motion.spin) * outwards;
        let wheel = |rotation: Quat| Transform {
            translation: pose.wheel_center,
            rotation,
            ..default()
        };
        transform.set_if_neq(match part.kind {
            // A flat one unspun (its flat stays on the road).
            PartKind::Tire if flat => wheel(pose.upright),
            PartKind::Tire | PartKind::Rim => wheel(spinning),
            PartKind::Rotor | PartKind::Caliper => {
                // (A left caliper turned over: its outside out, and still behind the axle.)
                let over = match corner % 2 {
                    0 => Quat::from_rotation_z(std::f32::consts::PI),
                    _ => Quat::IDENTITY,
                };
                let axle = pose.upright * outwards * Vec3::X;
                Transform {
                    translation: pose.wheel_center + axle * part.out,
                    rotation: match part.kind {
                        PartKind::Rotor => spinning,
                        _ => pose.upright * over,
                    },
                    ..default()
                }
            }
            PartKind::Shaft | PartKind::InnerJoint | PartKind::OuterJoint => {
                let Some(shaft) = small.and_then(|small| small.shafts[corner]) else {
                    continue;
                };
                let out = sprung.map_or(0.0, |made| made.out);
                let outer = crate::geometry::shafts::outer_joint(&pose, side, out);
                let [across, long] = shaft.joints;
                // (Its length along the output's or the hub's axis, turning with the wheel.)
                let joint = |at: Vec3, on: Quat| Transform {
                    translation: at,
                    rotation: on
                        * Quat::from_rotation_x(-wheel_motion.spin)
                        * Quat::from_rotation_z(-FRAC_PI_2),
                    scale: Vec3::new(across, long, across),
                };
                match part.kind {
                    PartKind::Shaft => bar(shaft.inner, outer, shaft.thick),
                    PartKind::InnerJoint => joint(shaft.inner, Quat::IDENTITY),
                    _ => joint(outer, pose.upright),
                }
            }
            PartKind::AxleDrive | PartKind::PropShaft => {
                let Some(live) = small.and_then(|small| small.live.as_ref()) else {
                    continue;
                };
                let [left, right] =
                    [2, 3].map(|n| looks.corner_pose(n, &motion.wheels).wheel_center);
                let along = (right - left).normalize_or(Vec3::X);
                let rotation = Quat::from_rotation_arc(Vec3::X, along);
                let middle = (left + right) / 2.0;
                match (part.kind, live.prop) {
                    (PartKind::PropShaft, Some((from, thick))) => {
                        bar(from, middle + rotation * Vec3::NEG_Z * live.nose, thick)
                    }
                    _ => Transform {
                        translation: middle,
                        rotation,
                        ..default()
                    },
                }
            }
            // (A rig's.)
            PartKind::Disc | PartKind::Spoke(_) => continue,
            // (A strut's is clamped to it, and goes on up.)
            PartKind::Upright => {
                let top = match linkage {
                    Linkage::Strut => stand.foot,
                    _ => pose.upper_ball,
                };
                bar(pose.lower_ball, top, 0.045)
            }
            PartKind::Damper => along(stand.foot, stand.body),
            PartKind::Coil => along(stand.coil[0], stand.coil[1]),
            PartKind::Rod => bar(stand.body, stand.head, mm(|damper| damper.rod)),
            PartKind::Seat => {
                let (at, up) = (stand.coil[0], stand.along());
                bar(
                    at - up * SEAT,
                    at,
                    crate::springs::seat(sprung.map(|made| &made.fitted)),
                )
            }
            PartKind::TopMount => {
                let (from, to, radius) = crate::geometry::suspension::mount(&stand);
                bar(from, to, 2.0 * radius)
            }
            PartKind::Leaf { rear } => {
                crate::springs::leaf(&stand, sprung.map(|made| &made.fitted), rear)
            }
            PartKind::Beam => bar(pose.upper_pivot, pose.wheel_center, 0.075),
            PartKind::Bar => bar(
                end(-1.0)[0],
                end(1.0)[0],
                run.map_or(0.0, |(_, across)| across),
            ),
            PartKind::Lever => {
                let [bush, link] = end(side);
                bar(bush, link, run.map_or(0.0, |(_, across)| across))
            }
            // (A trailing arm is a fork, its pivots side by side.)
            PartKind::ArmLink { front, .. } if linkage == Linkage::Arm => {
                let apart = Vec3::X * if front { -FORK } else { FORK };
                bar(pose.lower_pivot + apart, pose.lower_ball, 0.045)
            }
            PartKind::ArmLink { upper, front } => {
                let (pivot, ball) = if upper {
                    (pose.upper_pivot, pose.upper_ball)
                } else {
                    (pose.lower_pivot, pose.lower_ball)
                };
                let offset = Vec3::Z * if front { -ARM_SPREAD } else { ARM_SPREAD };
                bar(pivot + offset, ball, 0.035)
            }
        });
    }
}

/// The drive shafts of a car's corners to draw, where their ends go into what turns them, and a live
/// axle's axle drive (`mechanicals` draws the others').
fn drive_looks(
    looks: &Looks,
    build: &crate::chassis::CarBuild,
    mesh: impl FnOnce(usize, &dyn Fn() -> Mesh) -> Handle<Mesh>,
) -> ([Option<Shaft>; 4], Option<LiveDrive>) {
    use crate::geometry::shafts::{axle_drive, drive, in_the_axle, inner_joint, prop_joints};
    use crate::items::{Does, Kind};
    let (catalogue, car) = (&build.catalogue, &looks.car);
    let runs = drive(catalogue, build.chassis(), car);
    let fitted = crate::items::shafts(catalogue, car);
    let misfits = crate::items::shaft_misfits(catalogue, car);
    let does = |n: usize| {
        let item = fitted[n].filter(|_| misfits[n].is_none())?;
        Some(&item.def(catalogue).does)
    };
    let live = [0, 1].map(|axle| in_the_axle(looks.axles[axle].geometry.linkage));
    let shafts = std::array::from_fn(|n| {
        let axle = n / 2;
        let Some(Does::DriveShafts(made)) = does(axle).filter(|_| !live[axle]) else {
            return None;
        };
        let side = if n % 2 == 0 { -1.0 } else { 1.0 };
        Some(Shaft {
            inner: inner_joint(runs.sides[axle]?[n % 2], side) + looks.body_offset,
            thick: made.diameter / 1000.0,
            joints: made.joints.map(|mm| mm / 1000.0),
        })
    });
    let subframe = car.fitted(catalogue, Kind::RearSubframe).next();
    let made = subframe.and_then(|subframe| subframe.fitted(catalogue, Kind::AxleDrive).next());
    let made = made
        .filter(|_| live[1])
        .and_then(|item| match &item.def(catalogue).does {
            Does::AxleDrive(made) => Some((item.def, made)),
            _ => None,
        });
    let live = made.map(|(def, made)| {
        let at = crate::geometry::shafts::axle_drive_at(build.chassis(), 1);
        let about = crate::geometry::Pose {
            at: Vec3::ZERO,
            ..at
        };
        let solids: Vec<_> = (axle_drive(&made.case).iter())
            .map(|shape| shape.solid.placed(&about))
            .collect();
        let prop = match (does(crate::physics::drivetrain::PROP_SHAFT), runs.prop) {
            (Some(Does::PropShaft(made)), Some(ends)) => {
                let [from, _] = prop_joints(ends);
                Some((from + looks.body_offset, made.diameter / 1000.0))
            }
            _ => None,
        };
        LiveDrive {
            mesh: mesh(def, &|| crate::geometry::view::solid_mesh(&solids)),
            nose: made.case.nose / 1000.0,
            prop,
        }
    });
    (shafts, live)
}

/// A mesh a metre high, about its middle, stretched to go from `a` to `b`.
fn along(a: Vec3, b: Vec3) -> Transform {
    Transform {
        scale: Vec3::new(1.0, a.distance(b).max(1e-3), 1.0),
        ..bar(a, b, 1.0)
    }
}

/// A unit cube (or rod) stretched into a bar from `a` to `b`.
pub(crate) fn bar(a: Vec3, b: Vec3, thickness: f32) -> Transform {
    let d = b - a;
    Transform {
        translation: (a + b) / 2.0,
        rotation: Quat::from_rotation_arc(Vec3::Y, d.normalize_or(Vec3::Y)),
        scale: Vec3::new(thickness, d.length(), thickness),
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::night::{Glow, LampMaterial, Lenses, lamp_tag, light_lamps};

    /// A car bought or changed in a shop is drawn while it's a ghost: once it's solid it
    /// has its lamps, and they light.
    #[test]
    fn a_car_drawn_as_a_ghost_has_its_lamps_once_solid() {
        let catalogue = crate::catalogue::builtin();
        for trim in catalogue.trims.iter().map(|trim| trim.id.as_str()) {
            let setup = crate::car::CarSetup::of_trim(&catalogue, trim).expect("the trim");
            let mut world = World::new();
            world.init_resource::<Shared>();
            world.init_resource::<Assets<Mesh>>();
            world.init_resource::<Assets<CarMaterial>>();
            let lamps = Assets::<LampMaterial>::default().add(LampMaterial::default());
            world.insert_resource(Glow { lamps });
            world.init_resource::<Time>();
            let car = (world.spawn((Looks::of(&setup), Motion::default(), Ghost))).id();
            let pass = |world: &mut World| {
                world.run_system_once(add_car_meshes).unwrap();
                world.run_system_once(light_lamps).unwrap();
            };
            pass(&mut world);
            let shown = |world: &mut World| {
                let mut lenses = world.query::<(&Lenses, &Visibility, &MeshTag)>();
                (lenses.iter(world))
                    .map(|(_, v, tag)| (*v != Visibility::Hidden, tag.value))
                    .collect::<Vec<_>>()
            };
            // The lenses are there, hidden.
            assert_eq!(shown(&mut world), vec![(false, 0)], "{trim}");
            world.entity_mut(car).remove::<Ghost>();
            let lamps = crate::looks::Lamps {
                braking: true,
                reversing: true,
                indicators: [true, false],
                horn: false,
            };
            world.get_mut::<Motion>(car).unwrap().lamps = lamps;
            pass(&mut world);
            // The left ones blink (lit or not as this car's phase is now).
            let lit = crate::night::blink_lit(0.0, car);
            let tag = lamp_tag(lamps, false, lit);
            assert_eq!(shown(&mut world), vec![(true, tag)], "{trim}");
        }
    }

    /// What a car mirrors: with the setting on the sky (greyer in steps as it clouds over), a
    /// room in a shop's scene, nothing in a ghost or with it off. Only the body's material
    /// goes with it: the wheels and what else a car has isn't written.
    #[test]
    fn only_the_body_changes_with_what_it_mirrors() {
        use crate::weather::look::Shown;
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap();
        let mut world = World::new();
        world.init_resource::<Shared>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<CarMaterial>>();
        world.init_resource::<Shown>();
        world.insert_resource(Graphics {
            car_reflections: false,
            ..Graphics::NICEST
        });
        let car = (world.spawn((Looks::of(&setup), Motion::default()))).id();
        let mut frame = Schedule::default();
        frame.add_systems((add_car_meshes, near_parts, refinish).chain());
        // What the body mirrors, and how many of the car's other parts were written.
        let mut look = |world: &mut World| {
            let before = world.change_tick();
            world.increment_change_tick();
            frame.run(world);
            let now = world.change_tick();
            let mut others =
                world.query_filtered::<Ref<MeshMaterial3d<CarMaterial>>, Without<Body>>();
            let written = (others.iter(world))
                .filter(|m| m.last_changed().is_newer_than(before, now))
                .count();
            let mut bodies = world.query_filtered::<&MeshMaterial3d<CarMaterial>, With<Body>>();
            let body = bodies.single(world).unwrap().0.clone();
            let materials = world.resource::<Assets<CarMaterial>>();
            let look = &materials.get(&body).unwrap().extension;
            (look.mirrors.then_some(look.look.w), written)
        };
        look(&mut world);
        assert_eq!(look(&mut world), (None, 0));
        world.resource_mut::<Graphics>().car_reflections = true;
        assert_eq!(look(&mut world), (Some(0.0), 0));
        let sets = world.resource::<Assets<CarMaterial>>().len();
        world.resource_mut::<Shown>().0.cover = 1.0;
        assert_eq!(look(&mut world), (Some(1.0), 0));
        // (One more, the body's.)
        assert_eq!(world.resource::<Assets<CarMaterial>>().len(), sets + 1);
        world.entity_mut(car).insert(InScene::Workshop);
        assert_eq!(look(&mut world), (Some(-1.0), 0));
        world.entity_mut(car).insert(InScene::Gas);
        assert_eq!(look(&mut world), (Some(1.0), 0));
        world.entity_mut(car).insert(Ghost);
        assert_eq!(look(&mut world).0, None);
    }

    /// Cars coming all at once get their meshes `CARS_A_FRAME` a frame, the nearest the
    /// camera first, until every one has them.
    #[test]
    fn cars_coming_at_once_get_their_meshes_a_few_a_frame_nearest_first() {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap();
        let mut world = World::new();
        world.init_resource::<Shared>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<CarMaterial>>();
        world.spawn((Camera3d::default(), GlobalTransform::default()));
        let cars: Vec<Entity> = (0..10)
            .map(|k| {
                let at = Transform::from_xyz(10.0 * (10 - k) as f32, 0.0, 0.0);
                (world.spawn((Looks::of(&setup), Motion::default(), at))).id()
            })
            .collect();
        let mut frame = Schedule::default();
        frame.add_systems(add_car_meshes);
        let drawn = |world: &mut World| -> Vec<bool> {
            let mut bodies = world.query_filtered::<&ChildOf, With<Body>>();
            let parents: Vec<Entity> = bodies.iter(world).map(ChildOf::parent).collect();
            cars.iter().map(|car| parents.contains(car)).collect()
        };
        frame.run(&mut world);
        // The last ones spawned are the nearest.
        let first: Vec<bool> = (0..10).map(|k| k >= 10 - CARS_A_FRAME).collect();
        assert_eq!(drawn(&mut world), first);
        for _ in 0..10 / CARS_A_FRAME {
            frame.run(&mut world);
        }
        assert_eq!(drawn(&mut world), vec![true; 10]);
        assert_eq!(world.query::<&Undrawn>().iter(&world).count(), 0);
    }

    /// A car standing still (a parked car above all) has its meshes posed and lit once:
    /// on later frames nothing of it is written, so bevy prepares none of them again; one
    /// whose wheels turn has its wheels posed again.
    #[test]
    fn a_car_standing_still_touches_none_of_its_meshes() {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap();
        let mut world = World::new();
        world.init_resource::<Shared>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<CarMaterial>>();
        let lamps = Assets::<LampMaterial>::default().add(LampMaterial::default());
        world.insert_resource(Glow { lamps });
        world.init_resource::<Time>();
        // (A mesh has its visibility as in the game, where bevy's plugins require it.)
        world.register_required_components::<Mesh3d, Visibility>();
        let car = (world.spawn((Looks::of(&setup), Motion::default()))).id();
        let mut frame = Schedule::default();
        frame.add_systems(
            (
                add_car_meshes,
                near_parts,
                refinish,
                pose_parts,
                light_lamps,
            )
                .chain(),
        );
        frame.run(&mut world);
        frame.run(&mut world);
        // What a frame wrote of the car's meshes.
        let written = |world: &mut World, frame: &mut Schedule| {
            let before = world.change_tick();
            world.increment_change_tick();
            frame.run(world);
            let now = world.change_tick();
            let mut meshes = world.query::<(
                Entity,
                Ref<Transform>,
                Ref<Visibility>,
                Option<Ref<MeshMaterial3d<CarMaterial>>>,
                Option<Ref<MeshTag>>,
            )>();
            let new = |tick: bevy::ecs::change_detection::Tick| tick.is_newer_than(before, now);
            (meshes.iter(world))
                .filter(|(entity, ..)| *entity != car)
                .filter(|(_, transform, visibility, car, lamp)| {
                    new(transform.last_changed())
                        || new(visibility.last_changed())
                        || car.as_ref().is_some_and(|m| new(m.last_changed()))
                        || lamp.as_ref().is_some_and(|m| new(m.last_changed()))
                })
                .count()
        };
        assert_eq!(written(&mut world, &mut frame), 0);
        world.increment_change_tick();
        world.get_mut::<Motion>(car).unwrap().wheels[0].spin = 1.0;
        // No view has seen its parts (bevy's visibility doesn't run here): they wait.
        assert_eq!(written(&mut world, &mut frame), 0);
        // Once seen they're posed, though the car hasn't moved since.
        let mut parts = world.query_filtered::<&mut ViewVisibility, With<Part>>();
        for mut seen in parts.iter_mut(&mut world) {
            *seen = ViewVisibility::VISIBLE;
        }
        assert!(written(&mut world, &mut frame) > 0);
        assert_eq!(written(&mut world, &mut frame), 0);
        // Seen, its wheels are posed as they turn.
        world.get_mut::<Motion>(car).unwrap().wheels[0].spin = 2.0;
        assert!(written(&mut world, &mut frame) > 0);
        assert_eq!(written(&mut world, &mut frame), 0);
    }

    /// A brake's disc turns with its wheel, inside of it; the caliper stays where it is, behind the
    /// axle, its outside out on either side of the car.
    #[test]
    fn a_disc_turns_and_its_caliper_doesnt() {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "vireo.2-0").unwrap();
        let mut world = World::new();
        world.init_resource::<Shared>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<CarMaterial>>();
        let car = (world.spawn((Looks::of(&setup), Motion::default()))).id();
        let mut frame = Schedule::default();
        frame.add_systems((add_car_meshes, near_parts, pose_parts).chain());
        frame.run(&mut world);
        // (Everything's looked at.)
        let mut parts = world.query_filtered::<&mut ViewVisibility, With<Part>>();
        for mut seen in parts.iter_mut(&mut world) {
            *seen = ViewVisibility::VISIBLE;
        }
        let mut turned = |world: &mut World, spin: f32| {
            for wheel in &mut world.get_mut::<Motion>(car).unwrap().wheels {
                wheel.spin = spin;
            }
            frame.run(world);
            let mut parts = world.query::<(&Part, &Transform)>();
            let mut at = [[Transform::IDENTITY; 4]; 3];
            let mut found = 0;
            for (part, transform) in parts.iter(world) {
                let kind = match part.kind {
                    PartKind::Rim => 0,
                    PartKind::Rotor => 1,
                    PartKind::Caliper => 2,
                    _ => continue,
                };
                at[kind][part.corner] = *transform;
                found += 1;
            }
            assert_eq!(found, 12);
            at
        };
        let [_, still, held] = turned(&mut world, 0.0);
        let [rims, discs, calipers] = turned(&mut world, 1.0);
        assert_eq!(calipers, held);
        for corner in 0..4 {
            let out = if corner % 2 == 0 { -1.0 } else { 1.0 };
            assert_eq!(discs[corner].rotation, rims[corner].rotation);
            assert!(discs[corner].rotation.angle_between(still[corner].rotation) > 0.9);
            // The hub's face is out of the wheel's middle by its offset, 45 mm.
            let face = discs[corner].translation - rims[corner].translation;
            assert!((face.x * out - 0.045).abs() < 0.001, "{face}");
            let caliper = calipers[corner].rotation;
            assert!((caliper * Vec3::X).x * out > 0.99);
            assert!((caliper * Vec3::Z).z > 0.99);
        }
    }

    /// A wheel going up shortens its spring as drawn, and the damper's rod, not its body; the bar's
    /// straight stays on the body, its lever goes with the arm. Every linkage has its parts.
    #[test]
    fn a_spring_is_drawn_shorter_as_its_wheel_goes_up() {
        for (trim, corner) in [
            ("vireo.2-0", 1),
            ("harlow.5-0", 1),
            ("bothy.2-4", 3),
            ("corwin.4-7", 3),
        ] {
            let catalogue = crate::catalogue::builtin();
            let setup = crate::car::CarSetup::of_trim(&catalogue, trim).unwrap();
            let theta = |up: f32| setup.axle(corner < 2).geometry.angle_at(up);
            let mut world = World::new();
            world.init_resource::<Shared>();
            world.init_resource::<Assets<Mesh>>();
            world.init_resource::<Assets<CarMaterial>>();
            let car = (world.spawn((Looks::of(&setup), Motion::default()))).id();
            let mut frame = Schedule::default();
            frame.add_systems((add_car_meshes, near_parts, pose_parts).chain());
            frame.run(&mut world);
            let mut parts = world.query_filtered::<&mut ViewVisibility, With<Part>>();
            for mut seen in parts.iter_mut(&mut world) {
                *seen = ViewVisibility::VISIBLE;
            }
            let mut drawn = |up: f32| {
                for n in [corner - 1, corner] {
                    world.get_mut::<Motion>(car).unwrap().wheels[n].theta = theta(up);
                }
                frame.run(&mut world);
                let mut parts = world.query::<(&Part, &Transform)>();
                let mut long = [0.0; 6];
                for (part, at) in parts.iter(&world) {
                    if part.corner != corner && !matches!(part.kind, PartKind::Bar) {
                        continue;
                    }
                    let (n, long_as) = match part.kind {
                        PartKind::Coil => (0, at.scale.y),
                        PartKind::Rod => (1, at.scale.y),
                        PartKind::Damper => (2, at.scale.y),
                        PartKind::Leaf { rear: false } => (3, at.scale.z),
                        PartKind::Bar if part.corner / 2 == corner / 2 => (4, at.translation.y),
                        PartKind::Lever => (5, at.translation.y),
                        _ => continue,
                    };
                    long[n] = long_as;
                }
                long
            };
            let (low, high) = (drawn(0.0), drawn(0.06));
            assert!(low[1] > high[1] + 0.03, "{trim}: {low:?} {high:?}");
            assert!((low[2] - high[2]).abs() < 0.003 && low[2] > 0.1, "{trim}");
            match trim {
                "corwin.4-7" => assert!(low[0] == 0.0 && low[3] > 0.6, "{low:?}"),
                _ => {
                    assert!(low[0] > high[0] + 0.03, "{trim}: {low:?} {high:?}");
                    assert_eq!(low[4], high[4], "{trim}");
                    assert!(high[5] > low[5] + 0.01, "{trim}: {low:?} {high:?}");
                }
            }
        }
    }

    /// A drive shaft goes from the gearbox to its hub however its wheel is: its outer end up with the
    /// wheel, its inner one where it was; its joints turn with the wheel. The Corwin's axle drive goes
    /// up with its live axle, its prop shaft's end with it.
    #[test]
    fn a_drive_shaft_follows_its_wheel() {
        for (trim, corner) in [("vireo.2-0", 1), ("shrike.3-6", 3), ("corwin.4-7", 2)] {
            let catalogue = crate::catalogue::builtin();
            let setup = crate::car::CarSetup::of_trim(&catalogue, trim).unwrap();
            let theta = |up: f32| setup.axle(corner < 2).geometry.angle_at(up);
            let mut world = World::new();
            world.init_resource::<Shared>();
            world.init_resource::<Assets<Mesh>>();
            world.init_resource::<Assets<CarMaterial>>();
            let car = (world.spawn((Looks::of(&setup), Motion::default()))).id();
            let mut frame = Schedule::default();
            frame.add_systems((add_car_meshes, near_parts, pose_parts).chain());
            frame.run(&mut world);
            let mut parts = world.query_filtered::<&mut ViewVisibility, With<Part>>();
            for mut seen in parts.iter_mut(&mut world) {
                *seen = ViewVisibility::VISIBLE;
            }
            // Where a part of the corner is, and which way it's turned about its length.
            let mut drawn = |up: f32, spin: f32| {
                let mut motion = world.get_mut::<Motion>(car).unwrap();
                for wheel in &mut motion.wheels[corner / 2 * 2..corner / 2 * 2 + 2] {
                    (wheel.theta, wheel.spin) = (theta(up), spin);
                }
                frame.run(&mut world);
                let mut parts = world.query::<(&Part, &Transform)>();
                let of = |kind: PartKind| {
                    (parts.iter(&world))
                        .find(|(part, _)| {
                            part.corner == corner
                                && std::mem::discriminant(&part.kind)
                                    == std::mem::discriminant(&kind)
                        })
                        .map(|(_, at)| *at)
                };
                [
                    PartKind::Shaft,
                    PartKind::InnerJoint,
                    PartKind::OuterJoint,
                    PartKind::AxleDrive,
                    PartKind::PropShaft,
                ]
                .map(of)
            };
            let (low, high) = (drawn(0.0, 0.0), drawn(0.06, 0.4));
            if trim == "corwin.4-7" {
                assert!(
                    low[0].is_none() && low[1].is_none(),
                    "{trim}'s are in its axle"
                );
                let [drive, prop] = [3, 4].map(|n| (low[n].unwrap(), high[n].unwrap()));
                let up = drive.1.translation.y - drive.0.translation.y;
                assert!((up - 0.06).abs() < 0.005, "{up}");
                let up = prop.1.translation.y - prop.0.translation.y;
                assert!((up - 0.03).abs() < 0.005, "{up}");
                continue;
            }
            let [shaft, inner, outer] = [0, 1, 2].map(|n| (low[n].unwrap(), high[n].unwrap()));
            assert_eq!(inner.0.translation, inner.1.translation, "{trim}");
            let up = outer.1.translation.y - outer.0.translation.y;
            assert!((up - 0.06).abs() < 0.01, "{trim}: {up}");
            for ((shaft, outer), inner) in [(shaft.0, outer.0), (shaft.1, outer.1)]
                .into_iter()
                .zip([inner.0, inner.1])
            {
                let long = inner.translation.distance(outer.translation);
                assert!((shaft.scale.y - long).abs() < 1e-4, "{trim}");
            }
            let turned = inner.0.rotation.angle_between(inner.1.rotation);
            assert!((turned - 0.4).abs() < 1e-3, "{trim}: {turned}");
        }
    }

    /// Another car's small parts are drawn only near the camera, its tires and rims to the
    /// fog's end.
    #[test]
    fn another_cars_small_parts_have_a_range() {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap();
        let mut world = World::new();
        world.init_resource::<Shared>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<CarMaterial>>();
        world.spawn((Looks::of(&setup), Motion::default()));
        world.run_system_once(add_car_meshes).unwrap();
        world.run_system_once(near_parts).unwrap();
        let mut parts = world.query::<(&Part, &VisibilityRange, Has<EndsInFog>)>();
        let mut kinds = 0;
        for (part, range, fogged) in parts.iter(&world) {
            assert_eq!(range.end_margin.end == PARTS_RANGE, part.kind.small());
            assert_eq!(fogged, !part.kind.small());
            kinds |= 1 << u8::from(part.kind.small());
        }
        assert_eq!(kinds, 3, "both kinds");
    }

    /// Another car's small parts are there only while it's near the camera, staying a
    /// little beyond where they're spawned; a popped tire is the same entity drawn flat.
    #[test]
    fn another_cars_small_parts_come_and_go_with_the_camera() {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap();
        let mut world = World::new();
        world.init_resource::<Shared>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<CarMaterial>>();
        let camera = world
            .spawn((Camera3d::default(), GlobalTransform::default()))
            .id();
        let at = Transform::from_xyz(PARTS_RANGE + 2.0 * PARTS_AHEAD, 0.0, 0.0);
        let car = (world.spawn((Looks::of(&setup), Motion::default(), at))).id();
        let mut frame = Schedule::default();
        frame.add_systems((add_car_meshes, near_parts, pose_parts).chain());
        let parts = |world: &mut World| {
            let mut parts = world.query::<&Part>();
            let small = parts.iter(world).filter(|part| part.kind.small()).count();
            (parts.iter(world).count() - small, small)
        };
        frame.run(&mut world);
        // Tires and rims only.
        assert_eq!(parts(&mut world), (8, 0));
        let mut eye = |world: &mut World, x: f32| {
            *world.get_mut::<GlobalTransform>(camera).unwrap() =
                GlobalTransform::from_xyz(x, 0.0, 0.0);
            frame.run(world);
            parts(world).1
        };
        let all = eye(&mut world, 2.0 * PARTS_AHEAD);
        assert!(all > 0);
        // Beyond where they came, not yet where they go: still there.
        assert_eq!(eye(&mut world, PARTS_AHEAD), all);
        assert_eq!(eye(&mut world, 2.0 * PARTS_AHEAD - PARTS_GONE - 1.0), 0);
        // A flat tire: its mesh is the flat one, and back when it's mended.
        assert_eq!(eye(&mut world, 2.0 * PARTS_AHEAD), all);
        let tire_meshes = |world: &mut World| {
            let mut tires = world.query::<(&Part, &Mesh3d)>();
            (tires.iter(world))
                .filter(|(part, _)| matches!(part.kind, PartKind::Tire))
                .map(|(part, mesh)| (part.corner, part.tire.as_ref().unwrap()[1] == mesh.0))
                .collect::<Vec<_>>()
        };
        world.get_mut::<Motion>(car).unwrap().wheels[1].flat = true;
        frame.run(&mut world);
        let mut flat = tire_meshes(&mut world);
        flat.sort();
        assert_eq!(flat, vec![(0, false), (1, true), (2, false), (3, false)]);
        world.get_mut::<Motion>(car).unwrap().wheels[1].flat = false;
        frame.run(&mut world);
        assert!(tire_meshes(&mut world).iter().all(|(_, flat)| !flat));
    }

    /// A car wetter from wading than the rain makes it is as wet over the water's line as
    /// the rain makes it, and dry there without rain.
    #[test]
    fn a_waded_car_is_wet_all_over_in_the_rain() {
        let mut wade = Wade::default();
        (wade.wet, wade.line) = (1.0, 0.4);
        let over = |rained: f32| Finish::of(false, Some(&wade), rained).looks().0;
        assert_eq!((over(0.0).x, over(0.0).z), (1.0, 0.0));
        let look = over(0.5);
        assert!(look.x == 1.0 && look.y < 1.0 && look.z >= 0.5, "{look}");
        let ghost = Finish::of(true, Some(&wade), 0.5).looks().0;
        assert_eq!((ghost.x, ghost.z), (0.0, 0.0));
    }

    /// A lorry or a tractor is as wet in the rain as a car, its body and its wheels, also
    /// once drawn anew; and dry again after.
    #[test]
    fn rigs_get_wet_in_the_rain() {
        let mut world = World::new();
        world.init_resource::<Shared>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<CarMaterial>>();
        let mut shown = crate::weather::look::Shown::default();
        shown.0.rain = 1.0;
        world.insert_resource(shown);
        let rig = world.spawn(crate::traffic::a_rig()).id();
        let mut draw = Schedule::default();
        draw.add_systems((add_rig_meshes, refinish).chain());
        let wet = |world: &mut World| -> Vec<f32> {
            let mut meshes = world.query::<&MeshMaterial3d<CarMaterial>>();
            let materials = world.resource::<Assets<CarMaterial>>();
            (meshes.iter(world))
                .map(|m| materials.get(&m.0).unwrap().extension.look.x)
                .collect()
        };
        for _ in 0..2 {
            draw.run(&mut world);
            let looks = wet(&mut world);
            assert!(
                looks.len() > 4 && looks.iter().all(|&w| w > 0.5),
                "{looks:?}"
            );
            world.get_mut::<Rig>(rig).unwrap().set_changed();
        }
        world.resource_mut::<crate::weather::look::Shown>().0.rain = 0.0;
        draw.run(&mut world);
        assert!(wet(&mut world).iter().all(|&w| w == 0.0));
    }
}
