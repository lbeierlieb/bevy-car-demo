//! The cars' bodies (see `body`), and their wheels and suspension, made from each car's
//! `Looks` and posed every frame from its `Motion`; a rig's (a lorry's, `looks::Rig`)
//! body model and wheels from its `Rig`.
//!
//! Every car mesh has a `CarMaterial`: the standard material, wet after wading (darker
//! and glossier up to the water's line on the body and under it, all over the wheels and
//! suspension; `shaders/wet.wesl`). The materials are shared: one set per `Finish` (a
//! ghost's, or how wet up to where, in a few steps), made once when first needed, and a
//! car's meshes take another set when its finish changes, so cars still batch.

use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;

use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use crate::graphics::{EndsInFog, Graphics};
use crate::looks::{Ghost, Looks, Motion, Rig, Tint};
use crate::night::{HeadLamp, Indicator, RearLamp};
use crate::physics::suspension::CornerPose;
use crate::wading::Wade;

/// How far from the camera another car's small parts are drawn (m): the arms, uprights,
/// coilovers and spokes (`PartKind::small`). Beyond, they're a pixel or two, and a moving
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
/// How far the rim's flange stands out past its bead seat (m).
const FLANGE: f32 = 0.012;
/// How opaque a ghost is.
const GHOST_ALPHA: f32 = 0.35;
/// How wet a car looks, in steps (of wet through), and its water's line on the body in
/// steps of this (m), up to `LINE_STEPS` of them.
const WET_STEPS: f32 = 8.0;
const LINE_STEP: f32 = 0.1;
const LINE_STEPS: f32 = 10.0;
/// The water's line on the wheels and suspension: all of them (m in their own frames).
const ALL_WET: f32 = 100.0;

/// The material of every car mesh (see the module).
pub type CarMaterial = ExtendedMaterial<StandardMaterial, WetLook>;

/// How wet a car mesh looks: wetness (x, 0..1) and up to where (y, m in its own frame).
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct WetLook {
    #[uniform(100)]
    pub look: Vec4,
}

impl MaterialExtension for WetLook {
    fn fragment_shader() -> ShaderRef {
        "embedded://car_sim/shaders/wet.wesl".into()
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
    /// Drawn popped (`flat_tire_mesh`, flattened at the bottom) while `WheelMotion::flat`.
    Tire,
    Rim,
    /// One of the rim's two crossed spokes, at this angle around the axle.
    Spoke(f32),
    Upright,
    Coilover,
    /// The two links of an A-arm: (upper arm?, front link?).
    ArmLink {
        upper: bool,
        front: bool,
    },
}

impl PartKind {
    /// Whether another car draws it only within `PARTS_RANGE`.
    fn small(self) -> bool {
        !matches!(self, PartKind::Tire | PartKind::Rim)
    }
}

/// A car's body mesh, with what's under it.
#[derive(Component)]
struct Body;

#[derive(Component)]
struct Part {
    corner: usize,
    kind: PartKind,
    wheel: WheelLooks,
    /// A tire's mesh popped (the tire's own is `Shared::wheel`).
    flat: Option<Handle<Mesh>>,
    /// Left unposed while no view saw it (`pose_parts`).
    stale: bool,
}

/// What a car's corners have, to spawn its small parts (`PartKind::small`) when it comes
/// near (`near_parts`).
#[derive(Component)]
struct SmallParts {
    corners: [Corner; 4],
    /// Whether they're there.
    spawned: bool,
}

/// A corner's wheel as it looks and what's fitted there.
#[derive(Clone, Copy)]
struct Corner {
    wheel: WheelLooks,
    tire: bool,
    rim: bool,
    coilover: bool,
}

/// How big a corner's wheel is drawn: its rolling radius, its width, and its rim's radius
/// with the flange (m). A tire on a rim is its axle's (as the simulation rolls it); a bare
/// rim is its own, rolling on its flange.
#[derive(Clone, Copy)]
struct WheelLooks {
    radius: f32,
    width: f32,
    rim: f32,
}

/// How far down a popped tire reaches, as a share of its radius: to where it rolls flat
/// (`tire::flat_radius`) less what its carcass gives under the car, never into the rim.
const FLAT_GIVES: f32 = 0.025;
/// How much wider than the tire a flat's squashed bottom bulges.
const FLAT_BULGE: f32 = 0.25;

/// The tire's mesh popped: the shared wheel's cylinder (axis y, radius 1, `bottom` the
/// share of the radius left under the axle) cut flat at the bottom, bulging out there.
/// Posed as the tire is, unspun (the local -x is down), so the flat stays on the road.
fn flat_tire_mesh(bottom: f32) -> Mesh {
    use bevy::mesh::VertexAttributeValues;
    let mut mesh = Cylinder::new(1.0, 1.0).mesh().resolution(36).build();
    if let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    {
        for p in positions.iter_mut() {
            // Down from the bottom's height to the tire's: 0 to 1.
            let squashed = ((-p[0] - (bottom - 0.15)) / (1.15 - bottom)).clamp(0.0, 1.0);
            p[1] *= 1.0 + FLAT_BULGE * squashed;
            p[0] = p[0].max(-bottom);
        }
    }
    mesh
}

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
/// Which of a car's lamp lenses one is: the head lamps, a tail lamp's part (the inner
/// one, the reverse lamp, or not) or an indicator (by corner).
#[derive(Clone, Copy)]
enum Lens {
    Head,
    Rear(bool),
    Indicator(usize),
}

#[derive(Resource, Default)]
struct Shared {
    materials: HashMap<Finish, Materials>,
    wheel: Handle<Mesh>,
    bar: Handle<Mesh>,
    /// Flat tires' meshes by how far down they reach (hundredths of the radius).
    flats: HashMap<u32, Handle<Mesh>>,
    /// Each body with what's under it, one mesh (they share the material and the place):
    /// by catalogue, chassis, `Dress::key` (none before the game has the model) and the
    /// underside's `mechanicals::key`.
    shells: HashMap<(u64, usize, Option<u64>, u64), Handle<Mesh>>,
    /// What's under each body (see `mechanicals`), made once per chassis and tree, kept
    /// to go with each body.
    unders: HashMap<(u64, usize, u64), Mesh>,
    /// Each chassis' lamp lenses: head, tail, reverse and the four indicators (lit by
    /// `night`).
    lamps: HashMap<(u64, usize), [Handle<Mesh>; 7]>,
    /// Rigs' bodies by model and paint, and their lamp lenses by model.
    rigs: HashMap<(u64, [u8; 3]), Handle<Mesh>>,
    rig_lamps: HashMap<u64, [Handle<Mesh>; 7]>,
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
        (self.materials)
            .entry(finish)
            .or_insert_with(|| Materials::new(assets, finish))
    }
}

/// How a car's meshes look: a ghost's (see-through, never wet), or solid and how wet up
/// to where, in steps (see `WET_STEPS`, `LINE_STEP`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Finish {
    ghost: bool,
    wet: u8,
    line: u8,
}

impl Finish {
    /// A car's: a ghost's, or as wet as `wade` says.
    fn of(ghost: bool, wade: Option<&Wade>) -> Self {
        match wade {
            Some(wade) if !ghost && wade.wet > 0.0 => Self {
                ghost,
                wet: (wade.wet * WET_STEPS).ceil() as u8,
                line: (wade.line / LINE_STEP).ceil().clamp(1.0, LINE_STEPS) as u8,
            },
            _ => Self { ghost, ..default() },
        }
    }

    /// The shader's wetness and line for the body (and what's under it), and for the
    /// wheels and suspension.
    fn looks(self) -> (Vec4, Vec4) {
        let wet = f32::from(self.wet) / WET_STEPS;
        let line = f32::from(self.line) * LINE_STEP;
        (
            Vec4::new(wet, line, 0.0, 0.0),
            Vec4::new(wet, ALL_WET, 0.0, 0.0),
        )
    }
}

struct Materials {
    paint: Handle<CarMaterial>,
    rubber: Handle<CarMaterial>,
    alloy: Handle<CarMaterial>,
    dark: Handle<CarMaterial>,
    metal: Handle<CarMaterial>,
    spring: Handle<CarMaterial>,
}

impl Materials {
    fn new(assets: &mut Assets<CarMaterial>, finish: Finish) -> Self {
        let ghost = finish.ghost;
        let (body, parts) = finish.looks();
        let mut material = |color: Color, roughness: f32, look: Vec4| {
            assets.add(ExtendedMaterial {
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
                extension: WetLook { look },
            })
        };
        let paint = material(Color::WHITE, 0.45, body);
        let mut flat = |color: Color, roughness: f32| material(color, roughness, parts);
        Self {
            // The body's colours are in its vertices.
            paint,
            rubber: flat(Color::srgb(0.06, 0.06, 0.06), 0.9),
            alloy: flat(Color::srgb(0.62, 0.64, 0.67), 0.4),
            dark: flat(Color::srgb(0.12, 0.12, 0.13), 0.6),
            metal: flat(Color::srgb(0.4, 0.42, 0.45), 0.7),
            spring: flat(Color::srgb(0.90, 0.30, 0.10), 0.7),
        }
    }

    /// A part's material (the body's without one).
    fn of(&self, part: Option<PartKind>) -> &Handle<CarMaterial> {
        match part {
            None => &self.paint,
            Some(PartKind::Tire) => &self.rubber,
            Some(PartKind::Rim) => &self.alloy,
            Some(PartKind::Spoke(_)) => &self.dark,
            Some(PartKind::Coilover) => &self.spring,
            Some(PartKind::Upright | PartKind::ArmLink { .. }) => &self.metal,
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
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    old: Query<(), CarMeshes>,
    mut shared: ResMut<Shared>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<CarMaterial>>),
    (glow, graphics): (Option<Res<crate::night::Glow>>, Option<Res<Graphics>>),
) {
    let shared = &mut *shared;
    if shared.wheel == Handle::default() {
        shared.wheel = meshes.add(Cylinder::new(1.0, 1.0).mesh().resolution(14).build());
        shared.bar = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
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
                    crate::mechanicals::mesh(&build.catalogue, build.chassis(), &looks.car)
                });
                let body = {
                    let _span = crate::profile_span!("car meshes: a body");
                    build.chassis().body.mesh(&dress)
                };
                let drawn = body.is_some();
                let key = (
                    shell_key.0,
                    shell_key.1,
                    shell_key.2.filter(|_| drawn),
                    shell_key.3,
                );
                let shell = (shared.shells.entry(key))
                    .or_insert_with(|| {
                        let shell = match body {
                            Some(mut body) => {
                                (body.merge(under))
                                    .expect("a body's attributes are its underside's");
                                body
                            }
                            None => under.clone(),
                        };
                        meshes.add(shell)
                    })
                    .clone();
                (shell, drawn)
            }
        };
        // The lamps' lenses: the head lamps', the tail lamps' middle parts and their
        // inner ones, and the indicators. A ghost has them too, hidden (`night`), or a car
        // drawn while it was one (bought, or changed in a shop) would have none once it's
        // solid.
        let lamps = glow.as_ref().filter(|_| body).and_then(|glow| {
            let [head, tail, reverse, indicators @ ..] = match shared.lamps.get(&key) {
                Some(lamps) => lamps.clone(),
                None => {
                    let _span = crate::profile_span!("car meshes: a chassis' lamps");
                    let lamps = build.chassis().body.lamps()?;
                    let [fl, fr, rl, rr] = lamps.indicators;
                    let lamps = [lamps.head, lamps.tail, lamps.reverse, fl, fr, rl, rr]
                        .map(|m| meshes.add(m));
                    shared.lamps.insert(key, lamps.clone());
                    lamps
                }
            };
            let lens =
                |mesh, material: &Handle<StandardMaterial>, kind| (mesh, material.clone(), kind);
            let mut lenses = vec![
                lens(head, &glow.head, Lens::Head),
                lens(tail, &glow.tail, Lens::Rear(false)),
                lens(reverse, &glow.tail, Lens::Rear(true)),
            ];
            for (corner, mesh) in indicators.into_iter().enumerate() {
                let material = if corner < 2 { &glow.head } else { &glow.tail };
                lenses.push(lens(mesh, material, Lens::Indicator(corner)));
            }
            Some(lenses)
        });
        let wheel = shared.wheel.clone();
        // Each axle's tire popped.
        let flats = [0, 1].map(|axle| {
            let size = &build.wheels[axle];
            let radius = looks.axles[axle].radius;
            let rim = size.rim.radius();
            let bottom = crate::physics::tire::flat_radius(radius, rim) - FLAT_GIVES;
            let bottom = (bottom.max(rim + FLANGE + 0.005) / radius).min(1.0);
            (shared.flats)
                .entry((bottom * 100.0).round() as u32)
                .or_insert_with(|| meshes.add(flat_tire_mesh(bottom)))
                .clone()
        });
        let m = shared.materials(&mut materials, Finish::of(ghost, None));
        let _span = crate::profile_span!("car meshes: spawned");
        // Each corner as it is: no wheel where there's none (the upright and the arms
        // stay), a rim without a tire bare, no coilover without a spring or a damper.
        let parts = crate::items::corner_parts(&build.catalogue, &looks.car);
        let corners = std::array::from_fn(|corner| {
            let fitted = &parts[corner];
            let axle = corner / 2;
            let size = &build.wheels[axle];
            let (rim, tire) = fitted.rim_and_tire(&build.catalogue);
            let wheel = match (rim, tire) {
                (Some(rim), None) => WheelLooks {
                    radius: rim.radius() + FLANGE,
                    width: rim.width_inches() * 0.0254,
                    rim: rim.radius() + FLANGE,
                },
                _ => WheelLooks {
                    radius: looks.axles[axle].radius,
                    width: size.tire.width_m(),
                    rim: size.rim.radius() + FLANGE,
                },
            };
            Corner {
                wheel,
                tire: tire.is_some(),
                rim: rim.is_some(),
                coilover: fitted.spring.is_some() || fitted.damper.is_some(),
            }
        });
        // Dressed as it should be by `refinish`; the small parts come when it's near
        // (`near_parts`).
        commands
            .entity(entity)
            .remove::<Finish>()
            .insert((
                Visibility::default(),
                SmallParts {
                    corners,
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
                        for (mesh, material, kind) in lamps.into_iter().flatten() {
                            let mut lamp = body.spawn((
                                Mesh3d(mesh),
                                MeshMaterial3d(material),
                                NotShadowCaster,
                                crate::night::lamp_shown(ghost),
                                fogged(),
                            ));
                            let car = entity;
                            match kind {
                                Lens::Rear(inner) => lamp.insert(RearLamp { car, inner }),
                                Lens::Head => lamp.insert(HeadLamp { car }),
                                Lens::Indicator(corner) => lamp.insert(Indicator { car, corner }),
                            };
                        }
                    });
                for (corner, c) in corners.iter().enumerate() {
                    if c.tire {
                        let flat = Some(flats[corner / 2].clone());
                        spawn_part(
                            parent,
                            m,
                            (corner, c),
                            PartKind::Tire,
                            &wheel,
                            flat,
                            other,
                            &graphics,
                        );
                    }
                    if c.rim {
                        spawn_part(
                            parent,
                            m,
                            (corner, c),
                            PartKind::Rim,
                            &wheel,
                            None,
                            other,
                            &graphics,
                        );
                    }
                }
            });
    }
}

/// A part of a car's `corner`, as it looks there, with its range: another car's small
/// parts only within `PARTS_RANGE`, everything else to the fog's end. A rim and its spokes
/// with a tire on cast no shadow: the tire's covers theirs from any side.
#[allow(clippy::too_many_arguments)]
fn spawn_part(
    parent: &mut bevy::ecs::hierarchy::ChildSpawnerCommands,
    m: &Materials,
    (corner, c): (usize, &Corner),
    kind: PartKind,
    mesh: &Handle<Mesh>,
    flat: Option<Handle<Mesh>>,
    other: bool,
    graphics: &Option<Res<Graphics>>,
) {
    let mut part = parent.spawn((
        Part {
            corner,
            kind,
            wheel: c.wheel,
            flat,
            stale: false,
        },
        Mesh3d(mesh.clone()),
        MeshMaterial3d(m.of(Some(kind)).clone()),
    ));
    if other && kind.small() {
        part.insert(VisibilityRange::abrupt(0.0, PARTS_RANGE));
    } else {
        part.insert(EndsInFog::with(graphics.as_deref()));
    }
    if c.tire && matches!(kind, PartKind::Rim | PartKind::Spoke(_)) {
        part.insert(NotShadowCaster);
    }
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
        Option<&Transform>,
        Has<crate::car::Car>,
        Option<&Finish>,
        Option<&Children>,
    )>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    parts: Query<&Part>,
    mut shared: ResMut<Shared>,
    mut materials: ResMut<Assets<CarMaterial>>,
    graphics: Option<Res<Graphics>>,
) {
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    for (entity, mut small, at, ours, finish, children) in &mut cars {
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
            let bar = shared.bar.clone();
            let m = shared.materials(&mut materials, finish.copied().unwrap_or_default());
            let corners = small.corners;
            commands.entity(entity).with_children(|parent| {
                for (corner, c) in corners.iter().enumerate() {
                    let mut part = |kind| {
                        let corner = (corner, c);
                        spawn_part(parent, m, corner, kind, &bar, None, !ours, &graphics);
                    };
                    if c.rim {
                        part(PartKind::Spoke(0.0));
                        part(PartKind::Spoke(FRAC_PI_2));
                    }
                    part(PartKind::Upright);
                    if c.coilover {
                        part(PartKind::Coilover);
                    }
                    for upper in [false, true] {
                        for front in [false, true] {
                            part(PartKind::ArmLink { upper, front });
                        }
                    }
                }
            });
        }
    }
}

/// A car whose finish changes (it becomes a ghost or stops being one, gets wetter or
/// dries a step) gets that finish's materials, and so does one whose meshes are new.
#[allow(clippy::type_complexity)]
fn refinish(
    mut commands: Commands,
    cars: Query<
        (
            Entity,
            Has<Ghost>,
            Option<&Wade>,
            Option<&Finish>,
            &Children,
        ),
        With<Looks>,
    >,
    mut meshes: Query<(&mut MeshMaterial3d<CarMaterial>, Option<&Part>), CarMeshes>,
    mut shared: ResMut<Shared>,
    mut materials: ResMut<Assets<CarMaterial>>,
) {
    for (entity, ghost, wade, had, children) in &cars {
        let finish = Finish::of(ghost, wade);
        if had == Some(&finish) {
            continue;
        }
        let m = shared.materials(&mut materials, finish);
        for &child in children {
            if let Ok((mut material, part)) = meshes.get_mut(child) {
                material.0 = m.of(part.map(|part| part.kind)).clone();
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
        shared.wheel = meshes.add(Cylinder::new(1.0, 1.0).mesh().resolution(14).build());
        shared.bar = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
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
                        flares: None,
                    };
                    meshes.add(model.mesh(&dress))
                })
                .clone()
        });
        let lamps = (glow.as_ref().zip(model.as_ref())).map(|(glow, model)| {
            let [head, tail, reverse, indicators @ ..] = (shared.rig_lamps)
                .entry(rig.model)
                .or_insert_with(|| {
                    let lamps = model.lamps();
                    let [fl, fr, rl, rr] = lamps.indicators;
                    [lamps.head, lamps.tail, lamps.reverse, fl, fr, rl, rr].map(|m| meshes.add(m))
                })
                .clone();
            let mut lenses = vec![
                (head, glow.head.clone(), Lens::Head),
                (tail, glow.tail.clone(), Lens::Rear(false)),
                (reverse, glow.tail.clone(), Lens::Rear(true)),
            ];
            for (corner, mesh) in indicators.into_iter().enumerate() {
                let material = if corner < 2 { &glow.head } else { &glow.tail };
                lenses.push((mesh, material.clone(), Lens::Indicator(corner)));
            }
            lenses
        });
        let (wheel, bar) = (shared.wheel.clone(), shared.bar.clone());
        let m = shared.materials(&mut materials, Finish::default());
        commands
            .entity(entity)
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
                    for (mesh, material, kind) in lamps.into_iter().flatten() {
                        let mut lamp = body.spawn((
                            RigMesh,
                            Mesh3d(mesh),
                            MeshMaterial3d(material),
                            NotShadowCaster,
                            crate::night::lamp_shown(false),
                            fogged(),
                        ));
                        let car = entity;
                        match kind {
                            Lens::Rear(inner) => lamp.insert(RearLamp { car, inner }),
                            Lens::Head => lamp.insert(HeadLamp { car }),
                            Lens::Indicator(corner) => lamp.insert(Indicator { car, corner }),
                        };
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
                            part(PartKind::Rim, &wheel);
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
            PartKind::Rim => (spinning, Vec3::new(rim, width + 0.01, rim)),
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
fn pose_parts(
    cars: Query<(&Looks, Ref<Motion>, Has<crate::car::Car>)>,
    mut parts: Query<(
        &mut Part,
        &ChildOf,
        &mut Transform,
        &mut Mesh3d,
        Option<&ViewVisibility>,
    )>,
    mut poses: Local<HashMap<Entity, [Option<CornerPose>; 4]>>,
    shared: Res<Shared>,
) {
    poses.clear();
    for (mut part, child_of, mut transform, mut mesh, seen) in &mut parts {
        let car = child_of.parent();
        let Ok((looks, motion, ours)) = cars.get(car) else {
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
        let flat = (part.flat.as_ref()).filter(|_| wheel_motion.flat);
        if let PartKind::Tire = part.kind {
            let want = flat.unwrap_or(&shared.wheel);
            if mesh.0 != *want {
                mesh.0 = want.clone();
            }
        }
        let corner = part.corner;
        let pose = *poses.entry(car).or_default()[corner]
            .get_or_insert_with(|| looks.corner_pose(corner, &motion.wheels));
        let WheelLooks { radius, width, rim } = part.wheel;
        // Spinning about the axle (x); a cylinder's own axis is y.
        let spinning = pose.upright
            * Quat::from_rotation_x(-wheel_motion.spin)
            * Quat::from_rotation_z(FRAC_PI_2);
        let wheel = |rotation: Quat, scale: Vec3| Transform {
            translation: pose.wheel_center,
            rotation,
            scale,
        };
        transform.set_if_neq(match part.kind {
            // A flat one unspun (its flat stays on the road).
            PartKind::Tire if flat.is_some() => wheel(
                pose.upright * Quat::from_rotation_z(FRAC_PI_2),
                Vec3::new(radius, width, radius),
            ),
            PartKind::Tire => wheel(spinning, Vec3::new(radius, width, radius)),
            // The rim and its spokes stand a little proud of the tire's sides.
            PartKind::Rim => wheel(spinning, Vec3::new(rim, width + 0.01, rim)),
            PartKind::Spoke(angle) => wheel(
                spinning * Quat::from_rotation_y(angle),
                Vec3::new(1.9 * rim, width + 0.02, 0.22 * radius),
            ),
            PartKind::Upright => bar(pose.lower_ball, pose.upper_ball, 0.06),
            PartKind::Coilover => bar(pose.spring_bottom, pose.spring_top, 0.07),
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

/// A unit cube stretched into a bar from `a` to `b`.
pub(crate) fn bar(a: Vec3, b: Vec3, thickness: f32) -> Transform {
    let d = b - a;
    Transform {
        translation: (a + b) / 2.0,
        rotation: Quat::from_rotation_arc(Vec3::Y, d.normalize()),
        scale: Vec3::new(thickness, d.length(), thickness),
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::night::{Glow, hide_a_ghosts_head_lamps, light_indicators, light_rear_lamps};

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
            let mut lenses = Assets::<StandardMaterial>::default();
            let mut lens = || lenses.add(StandardMaterial::default());
            let glow = Glow {
                head: lens(),
                tail: lens(),
                brake: lens(),
                reverse: lens(),
                indicator: lens(),
                dark_head: lens(),
                dark_tail: lens(),
            };
            let (brake, reverse) = (glow.brake.clone(), glow.reverse.clone());
            let (head, indicator) = (glow.head.clone(), glow.indicator.clone());
            world.insert_resource(glow);
            world.init_resource::<Time>();
            let car = (world.spawn((Looks::of(&setup), Motion::default(), Ghost))).id();
            let pass = |world: &mut World| {
                world.run_system_once(add_car_meshes).unwrap();
                world.run_system_once(light_rear_lamps).unwrap();
                world.run_system_once(light_indicators).unwrap();
                world.run_system_once(hide_a_ghosts_head_lamps).unwrap();
            };
            pass(&mut world);
            let shown = |world: &mut World| {
                let mut rear = world.query::<(&RearLamp, &Visibility)>();
                let mut head = world.query::<(&HeadLamp, &Visibility)>();
                let mut indicators = world.query::<(&Indicator, &Visibility)>();
                let rear: Vec<bool> = (rear.iter(world))
                    .map(|(_, v)| *v != Visibility::Hidden)
                    .collect();
                let head: Vec<bool> = (head.iter(world))
                    .map(|(_, v)| *v != Visibility::Hidden)
                    .collect();
                let indicators: Vec<bool> = (indicators.iter(world))
                    .map(|(_, v)| *v != Visibility::Hidden)
                    .collect();
                (head, rear, indicators)
            };
            // The lenses are there, hidden.
            let hidden = (vec![false], vec![false; 2], vec![false; 4]);
            assert_eq!(shown(&mut world), hidden, "{trim}");
            world.entity_mut(car).remove::<Ghost>();
            world.get_mut::<Motion>(car).unwrap().lamps = crate::looks::Lamps {
                braking: true,
                reversing: true,
                indicators: [true, false],
                horn: false,
            };
            pass(&mut world);
            let solid = (vec![true], vec![true; 2], vec![true; 4]);
            assert_eq!(shown(&mut world), solid, "{trim}");
            let mut lamps = world.query::<(&RearLamp, &MeshMaterial3d<StandardMaterial>)>();
            for (lamp, material) in lamps.iter(&world) {
                let want = if lamp.inner { &reverse } else { &brake };
                assert_eq!(material.0, *want, "{trim}");
            }
            // The left ones blink (lit or not as this car's phase is now), the right ones
            // are their lamps.
            let lit = crate::night::blink_lit(0.0, car);
            let mut lamps = world.query::<(&Indicator, &MeshMaterial3d<StandardMaterial>)>();
            for (lamp, material) in lamps.iter(&world) {
                let want = match (lamp.corner, lit) {
                    (0 | 2, true) => &indicator,
                    (0 | 1, _) => &head,
                    _ => &brake,
                };
                assert_eq!(material.0, *want, "{trim}: corner {}", lamp.corner);
            }
        }
    }

    /// Cars coming all at once get their meshes `CARS_A_FRAME` a frame, the nearest the
    /// camera first, until every one has them.
    #[test]
    fn cars_coming_at_once_get_their_meshes_a_few_a_frame_nearest_first() {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, &catalogue.trims[0].id).unwrap();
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
        let setup = crate::car::CarSetup::of_trim(&catalogue, &catalogue.trims[0].id).unwrap();
        let mut world = World::new();
        world.init_resource::<Shared>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<CarMaterial>>();
        let mut lenses = Assets::<StandardMaterial>::default();
        let mut lens = || lenses.add(StandardMaterial::default());
        world.insert_resource(Glow {
            head: lens(),
            tail: lens(),
            brake: lens(),
            reverse: lens(),
            indicator: lens(),
            dark_head: lens(),
            dark_tail: lens(),
        });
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
                light_rear_lamps,
                light_indicators,
                hide_a_ghosts_head_lamps,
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
                Option<Ref<MeshMaterial3d<StandardMaterial>>>,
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

    /// Another car's small parts are drawn only near the camera, its tires and rims to the
    /// fog's end.
    #[test]
    fn another_cars_small_parts_have_a_range() {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, &catalogue.trims[0].id).unwrap();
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
        let setup = crate::car::CarSetup::of_trim(&catalogue, &catalogue.trims[0].id).unwrap();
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
                .map(|(part, mesh)| (part.corner, part.flat.as_ref() == Some(&mesh.0)))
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
}
