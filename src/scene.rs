//! What the scenes share: the shops' rooms (the pump, the lifts, the booth, the
//! showroom, the dyno's room, the garage hall) and the parents' house. Each is
//! built far over or under its marker and drawn alone while the driven car waits there
//! (`car::Away`, its engine hushed), the car in it drawn from its looks. Each keeps its
//! room, its window and its plugin; here are where a scene is and its camera (`Scene`,
//! `Orbit`), the marker on everything in it (`InScene`), going in and out (`Stage`,
//! `door`, `entering`, `leave`, `leave_when_gone`), what every room's plugin adds (`room`,
//! `update`), spawning its pieces (`Builder`) and the camera's update (`look`).

use std::f32::consts::TAU;
use std::ops::RangeInclusive;

use bevy::ecs::component::Mutable;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::{ScheduleSystem, SystemParam};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;

use crate::audio::{EngineAudio, EngineRun};
use crate::camera::ChaseCamera;
use crate::car::{Away, Car};
use crate::looks::{Looks, Motion};
use crate::shops::{AtShop, ShopKind, Shops};
use crate::terrain::Terrain;

/// Everything in a scene, which goes when it's left; which scene it's in (the parents'
/// house is over the garage hall, which waits meanwhile).
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum InScene {
    Gas,
    Alignment,
    Paint,
    Workshop,
    Showroom,
    Garage,
    Gift,
    Dyno,
}

/// A scene, while it's up: where its frame is in the world, and its camera.
#[derive(Default)]
pub struct Scene {
    pub inside: bool,
    pub origin: Vec3,
    pub orbit: Orbit,
}

impl Scene {
    /// Up at `origin`, the camera as `orbit` has it.
    pub fn at(origin: Vec3, orbit: Orbit) -> Self {
        Self {
            inside: true,
            origin,
            orbit,
        }
    }
}

/// A scene's resource: its `Scene`, and what else goes on leaving it.
pub trait Room: Resource<Mutability = Mutable> + Default {
    const PART: InScene;
    fn scene(&self) -> &Scene;
    fn scene_mut(&mut self) -> &mut Scene;
    /// Left: everything as before going in (by default nothing kept).
    fn left(&mut self) {
        *self = Self::default();
    }
}

/// How far the camera swings round its target: either way up to an angle (rad), or all
/// the way round.
#[derive(Clone, Copy)]
pub enum Swing {
    Within(f32),
    Round,
}

/// What keeps the camera's eye in (in the scene's frame): nothing, a box (the walls,
/// the floor), or a distance from the target across the floor.
#[derive(Clone, Copy)]
pub enum Walls {
    Open,
    Box(Vec3, Vec3),
    Reach(f32),
}

/// The camera round a scene: it looks at `target` from `eye` away from it (in the
/// scene's frame; at no swing and zoom 1), dragging swings it round, the mouse wheel takes
/// it nearer or farther, and it eases to where it's to be. With `aside`, it looks that far
/// (m, by the zoom) to the right of the target, so the window on the right leaves the
/// target in view; it eases over on going in.
#[derive(Clone)]
pub struct Orbit {
    pub target: Vec3,
    pub eye: Vec3,
    pub swing: Swing,
    pub zoom: RangeInclusive<f32>,
    pub walls: Walls,
    pub aside: f32,
    /// How quickly it eases (1/s).
    pub ease: f32,
    swung: f32,
    zoomed: f32,
    /// Where the eye is now, and what it's looking at.
    at: Option<[Vec3; 2]>,
    over: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self::new(Vec3::ZERO, Vec3::ONE)
    }
}

impl Orbit {
    /// Looking at `target` from `eye` away from it, not swinging nor zooming.
    pub fn new(target: Vec3, eye: Vec3) -> Self {
        Self {
            target,
            eye,
            swing: Swing::Within(0.0),
            zoom: 1.0..=1.0,
            walls: Walls::Open,
            aside: 0.0,
            ease: 6.0,
            swung: 0.0,
            zoomed: 1.0,
            at: None,
            over: 0.0,
        }
    }

    pub fn swing(self, swing: Swing) -> Self {
        Self { swing, ..self }
    }

    /// Zooming within `zoom`, at `start` on going in.
    pub fn zoom(self, zoom: RangeInclusive<f32>, start: f32) -> Self {
        Self {
            zoom,
            zoomed: start,
            ..self
        }
    }

    pub fn walls(self, walls: Walls) -> Self {
        Self { walls, ..self }
    }

    pub fn aside(self, aside: f32) -> Self {
        Self { aside, ..self }
    }

    pub fn ease(self, ease: f32) -> Self {
        Self { ease, ..self }
    }

    /// Looks at `target` from `eye` away from it from now on, easing over, `aside` to the right of
    /// it: how the player had swung and zoomed is forgotten.
    pub fn turn(&mut self, target: Vec3, eye: Vec3, aside: f32) {
        (self.target, self.eye, self.aside) = (target, eye, aside);
        (self.swung, self.zoomed) = (0.0, 1.0);
    }

    /// The camera after `dt`, dragged `drag` (points across, if the button's held) and the
    /// wheel turned `wheel`, in a scene at `origin`.
    fn update(&mut self, origin: Vec3, drag: Option<f32>, wheel: f32, dt: f32) -> Transform {
        if let Some(drag) = drag {
            let swing = self.swung - drag * 0.005;
            self.swung = match self.swing {
                Swing::Within(most) => swing.clamp(-most, most),
                Swing::Round => swing.rem_euclid(TAU),
            };
        }
        let zoom = self.zoomed * (1.0 - 0.1 * wheel.clamp(-3.0, 3.0));
        self.zoomed = zoom.clamp(*self.zoom.start(), *self.zoom.end());
        let offset = Quat::from_rotation_y(self.swung) * self.eye * self.zoomed;
        let eye = match self.walls {
            Walls::Open => self.target + offset,
            Walls::Box(least, most) => (self.target + offset).clamp(least, most),
            Walls::Reach(most) => {
                let across = offset.with_y(0.0).clamp_length_max(most);
                self.target + across.with_y(offset.y)
            }
        };
        let (eye, target) = (origin + eye, origin + self.target);
        let ease = 1.0 - (-self.ease * dt).exp();
        let [now, target] = (self.at).map_or([eye, target], |[was, at]| {
            [was.lerp(eye, ease), at.lerp(target, ease)]
        });
        self.at = Some([now, target]);
        self.over += (1.0 - self.over) * ease * 0.5;
        let right = (target - now).cross(Vec3::Y).normalize_or_zero();
        let looked_at = target + right * self.aside * self.over * self.zoomed;
        Transform::from_translation(now).looking_at(looked_at, Vec3::Y)
    }
}

/// Going into a scene and out of it: the scene's things, the camera's lens, the driven
/// car away (its input held) and its engine hushed.
#[derive(SystemParam)]
pub struct Stage<'w, 's> {
    pub commands: Commands<'w, 's>,
    things: Query<'w, 's, (Entity, &'static InScene)>,
    away: ResMut<'w, Away>,
    audio: ResMut<'w, EngineAudio>,
    cameras: Query<'w, 's, (&'static ChaseCamera, &'static mut Projection)>,
}

impl Stage<'_, '_> {
    /// Into a scene seen through a lens of `fov` (rad).
    pub fn enter(&mut self, fov: f32) {
        for (_, mut projection) in &mut self.cameras {
            if let Projection::Perspective(perspective) = &mut *projection {
                (perspective.fov, perspective.near) = (fov, 0.05);
            }
        }
        self.away.0 = true;
        self.audio.hushed = true;
    }

    /// Out of scene `part`, back to the driven car.
    pub fn leave(&mut self, part: InScene) {
        clear(&mut self.commands, &self.things, part);
        for (camera, mut projection) in &mut self.cameras {
            if let Projection::Perspective(perspective) = &mut *projection {
                (perspective.fov, perspective.near) = camera.lens();
            }
        }
        self.away.0 = false;
        self.audio.hushed = false;
    }
}

/// Despawns what's in scene `part`.
pub fn clear(commands: &mut Commands, things: &Query<(Entity, &InScene)>, part: InScene) {
    for (entity, &of) in things {
        if of == part {
            commands.entity(entity).despawn();
        }
    }
}

/// The marker of the shop the car just came into, if it `is` one of some kind (once): a
/// shop with a scene goes straight into it.
pub fn door(at: &mut AtShop, shops: &Shops, is: impl Fn(&ShopKind) -> bool) -> Option<Vec2> {
    let marker = at.shop.and_then(|i| shops.list.get(i)).map(|p| p.marker);
    let enter = at.door(shops, is);
    marker.filter(|_| enter)
}

/// Coming into a shop that `is` one, whose scene is `room`: the driven car and the
/// shop's marker (`door`: once), unless we're in the room already or there's no car.
pub fn entering<'a, R: Room>(
    room: &R,
    cars: &'a Query<&Car>,
    at: &mut AtShop,
    shops: &Shops,
    is: impl Fn(&ShopKind) -> bool,
) -> Option<(&'a Car, Vec2)> {
    if room.scene().inside {
        return None;
    }
    let car = cars.single().ok()?;
    Some((car, door(at, shops, is)?))
}

/// Where a scene `up` m over the ground at `marker` is (under it, negative).
pub fn over(terrain: &Terrain, marker: Vec2, up: f32) -> Vec3 {
    Vec3::new(
        marker.x,
        terrain.sample(marker.x, marker.y).0 + up,
        marker.y,
    )
}

/// Out of the scene, back to the driven car.
pub fn leave<R: Room>(stage: &mut Stage, room: &mut R) {
    stage.leave(R::PART);
    room.left();
}

/// The car left the shop (or the server, and with it the shop) while in its scene: out.
pub fn leave_when_gone<R: Room>(mut stage: Stage, at: Res<AtShop>, mut room: ResMut<R>) {
    if room.scene().inside && at.shop.is_none() {
        leave(&mut stage, &mut *room);
    }
}

pub fn inside<R: Room>(room: Res<R>) -> bool {
    room.scene().inside
}

/// Room `R` in an app: its resource, and out of the room when the server's left.
pub fn room<R: Room>(app: &mut App) -> &mut App {
    use crate::net::client::{Leave, Leaving};
    app.add_systems(Leave, leave_when_gone::<R>.in_set(Leaving::Out))
        .init_resource::<R>()
}

/// Room `R`'s systems in `Update`: out of it when the car left the shop, then, while
/// inside, the room's `own` and the camera's.
pub fn update<R: Room, M>(
    own: impl IntoScheduleConfigs<ScheduleSystem, M>,
) -> ScheduleConfigs<ScheduleSystem> {
    (
        leave_when_gone::<R>,
        (own, look::<R>.after(crate::camera::follow)).run_if(inside::<R>),
    )
        .chain()
}

/// The scene's camera (`Orbit`), run after the chase camera's.
pub fn look<R: Room>(
    time: Res<Time>,
    buttons: Res<ButtonInput<MouseButton>>,
    (motion, scroll): (Res<AccumulatedMouseMotion>, Res<AccumulatedMouseScroll>),
    mut room: ResMut<R>,
    mut cameras: Query<&mut Transform, With<ChaseCamera>>,
) {
    let drag = buttons.pressed(MouseButton::Left).then_some(motion.delta.x);
    let scene = room.scene_mut();
    let at = (scene.orbit).update(scene.origin, drag, scroll.delta.y, time.delta_secs());
    for mut transform in &mut cameras {
        *transform = at;
    }
}

/// The driven car standing in a scene: its looks and its suspension as the driven car's,
/// the front wheels straight, nothing turning, the engine off.
pub fn still(car: &Car) -> (Looks, Motion) {
    let mut motion = Motion::parked(car);
    for wheel in &mut motion.wheels {
        (wheel.steer, wheel.spin) = (0.0, 0.0);
    }
    motion.engine = EngineRun::default();
    (Looks::of(&car.setup), motion)
}

/// A scene's model of a car drawn as `looks` and `motion`, placed `at`: only what
/// changed is written.
pub fn show_model(
    (mut shown, mut moved, mut transform): (Mut<Looks>, Mut<Motion>, Mut<Transform>),
    at: Transform,
    looks: &Looks,
    motion: Motion,
) {
    transform.set_if_neq(at);
    if *shown != *looks {
        *shown = looks.clone();
    }
    moved.set_if_neq(motion);
}

/// A car that isn't the driven one, standing still: its wheels at their design height,
/// straight and not turning, the engine off.
pub fn at_rest(looks: &Looks) -> Motion {
    let mut motion = Motion::default();
    for (corner, wheel) in motion.wheels.iter_mut().enumerate() {
        wheel.theta = looks.axles[corner / 2].geometry.design_angle();
    }
    motion
}

/// Spawns a scene's boxes and meshes, placed in its frame.
pub struct Builder<'a, 'w, 's> {
    pub commands: &'a mut Commands<'w, 's>,
    pub part: InScene,
    pub origin: Vec3,
    pub cube: Handle<Mesh>,
}

impl<'a, 'w, 's> Builder<'a, 'w, 's> {
    /// For scene `part` at `origin`, with a unit cube.
    pub fn new(
        commands: &'a mut Commands<'w, 's>,
        part: InScene,
        origin: Vec3,
        meshes: &mut Assets<Mesh>,
    ) -> Self {
        let cube = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
        Self {
            commands,
            part,
            origin,
            cube,
        }
    }

    /// A box of `size` with its middle at `at`.
    pub fn block(&mut self, at: Vec3, size: Vec3, material: &Handle<StandardMaterial>) -> Entity {
        let transform = Transform::from_translation(at).with_scale(size);
        self.put(&self.cube.clone(), material, transform)
    }

    /// A box of `size` with its middle at `at`, turned by `rotation`.
    pub fn turned(
        &mut self,
        at: Vec3,
        rotation: Quat,
        size: Vec3,
        material: &Handle<StandardMaterial>,
    ) -> Entity {
        let transform = Transform::from_translation(at)
            .with_rotation(rotation)
            .with_scale(size);
        self.put(&self.cube.clone(), material, transform)
    }

    /// A bar of `thickness` (across, up) from `a` to `b`.
    pub fn bar(
        &mut self,
        a: Vec3,
        b: Vec3,
        thickness: Vec2,
        material: &Handle<StandardMaterial>,
    ) -> Entity {
        let length = a.distance(b).max(1e-3);
        let up = if (b - a).normalize().y.abs() > 0.99 {
            Vec3::X
        } else {
            Vec3::Y
        };
        let transform = Transform::from_translation((a + b) / 2.0)
            .looking_at(b, up)
            .with_scale(thickness.extend(length));
        self.put(&self.cube.clone(), material, transform)
    }

    /// `mesh` where `transform` (in the scene's frame) puts it.
    pub fn put(
        &mut self,
        mesh: &Handle<Mesh>,
        material: &Handle<StandardMaterial>,
        mut transform: Transform,
    ) -> Entity {
        transform.translation += self.origin;
        (self.commands)
            .spawn((
                self.part,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                transform,
            ))
            .id()
    }
}
