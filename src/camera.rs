//! Camera on the active car: a chase view (drag with the left mouse button to orbit, scroll
//! to zoom) and a driver's view from the seat (drag to look around). C switches views,
//! facing forward again (the chase view keeps its zoom); B (or the wheel's look-back
//! button) held looks backwards in either. A stick bound to looking around turns the head
//! (or swings the chase camera round the car) as far as it's pushed, on top of the mouse's,
//! and lets it come back to the front when let go. Watching another player, the chase
//! view follows their car instead (`Watched`).

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;

use crate::car::{Car, heading};
use crate::input::WheelInput;
use crate::terrain::Terrain;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Watched>().add_systems(
            Update,
            (apply_fov, switch_view, orbit, follow)
                .chain()
                .after(crate::car::Placed),
        );
    }
}

/// Vertical field of view in the chase and driver's views by default (the player sets
/// them in the menu, `menu::Display`).
pub const CHASE_FOV: f32 = std::f32::consts::FRAC_PI_4;
pub const DRIVER_FOV: f32 = 0.95;
/// The driver looks slightly down by default, so the gauges are in view.
const DRIVER_PITCH: f32 = -0.08;
/// The chase view's default height angle.
const CHASE_PITCH: f32 = 0.3;
/// How far a look stick pushed all the way turns the head (radians): to the side, up
/// and down.
const STICK_YAW: f32 = 2.2;
const STICK_UP: f32 = 0.6;
const STICK_DOWN: f32 = 0.7;
/// How far it swings the chase camera round the car (all the way to the front) and up
/// or down.
const STICK_ORBIT: f32 = std::f32::consts::PI;
const STICK_PITCH: f32 = 0.6;
/// How quickly the view follows the stick (1/s): a little smoothing, so a flick doesn't jerk.
const STICK_RATE: f32 = 12.0;
/// How far towards the car's centreline the driver's view moves while looking back (1:
/// all the way), so it looks between the front seats instead of into the headrest.
const BACK_CENTRE: f32 = 1.0;

/// Where other cars are drawn (a remote car's, for `Watched`).
type OtherCars<'w, 's> = Query<'w, 's, &'static Transform, (Without<ChaseCamera>, Without<Car>)>;

/// Another car the camera follows instead of ours (a remote car's entity: watching
/// another player), in the chase view whichever view it's in.
#[derive(Resource, Default)]
pub struct Watched(pub Option<Entity>);

#[derive(Component)]
pub struct ChaseCamera {
    driver: bool,
    /// Smoothed car heading the camera trails behind.
    yaw: f32,
    orbit_yaw: f32,
    pitch: f32,
    distance: f32,
    /// Head turn in the driver's view.
    look_yaw: f32,
    look_pitch: f32,
    /// Looking backwards (held).
    back: bool,
    /// The look stick's push, smoothed.
    stick: Vec2,
    /// Vertical fields of view (radians), from the display settings.
    chase_fov: f32,
    driver_fov: f32,
}

impl Default for ChaseCamera {
    fn default() -> Self {
        Self {
            driver: false,
            yaw: 0.0,
            orbit_yaw: 0.0,
            pitch: CHASE_PITCH,
            distance: 9.0,
            look_yaw: 0.0,
            look_pitch: DRIVER_PITCH,
            back: false,
            stick: Vec2::ZERO,
            chase_fov: CHASE_FOV,
            driver_fov: DRIVER_FOV,
        }
    }
}

impl ChaseCamera {
    /// Whether the camera is in the driver's seat.
    pub fn driver(&self) -> bool {
        self.driver
    }

    /// Turns the driver's head (radians: yaw to the left, pitch up), for shots.
    #[cfg(feature = "shot")]
    pub fn look(&mut self, yaw: f32, pitch: f32) {
        (self.look_yaw, self.look_pitch) = (yaw, pitch);
    }

    /// The field of view and near plane for the view it's in.
    pub fn lens(&self) -> (f32, f32) {
        if self.driver {
            (self.driver_fov, 0.02)
        } else {
            (self.chase_fov, 0.1)
        }
    }
}

/// Takes the fields of view from the display settings, onto the lens at once unless a
/// shop's scene has the camera (it puts `lens` back on leaving).
fn apply_fov(
    display: Option<Res<crate::menu::Display>>,
    away: Option<Res<crate::car::Away>>,
    mut cameras: Query<(&mut ChaseCamera, &mut Projection)>,
) {
    let Some(display) = display else {
        return;
    };
    let away = away.is_some_and(|away| away.0);
    for (mut camera, mut projection) in &mut cameras {
        let (driver, chase) = (
            display.driver_fov.to_radians(),
            display.chase_fov.to_radians(),
        );
        if camera.driver_fov == driver && camera.chase_fov == chase {
            continue;
        }
        (camera.driver_fov, camera.chase_fov) = (driver, chase);
        if !away && let Projection::Perspective(perspective) = &mut *projection {
            (perspective.fov, perspective.near) = camera.lens();
        }
    }
}

fn switch_view(
    time: Res<Time>,
    wheel: Res<WheelInput>,
    mut cameras: Query<(&mut ChaseCamera, &mut Projection)>,
) {
    let back = wheel.look_back;
    let follow = 1.0 - (-STICK_RATE * time.delta_secs()).exp();
    for (mut camera, _) in &mut cameras {
        camera.back = back;
        camera.stick = camera.stick.lerp(wheel.look, follow);
    }
    if !wheel.view {
        return;
    }
    for (mut camera, mut projection) in &mut cameras {
        // Facing forward again, at the same zoom.
        camera.driver = !camera.driver;
        camera.orbit_yaw = 0.0;
        camera.pitch = CHASE_PITCH;
        camera.look_yaw = 0.0;
        camera.look_pitch = DRIVER_PITCH;
        if let Projection::Perspective(perspective) = &mut *projection {
            // The roof lining is only a few centimetres above the driver's eyes.
            (perspective.fov, perspective.near) = camera.lens();
        }
    }
}

fn orbit(
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut cameras: Query<&mut ChaseCamera>,
) {
    for mut camera in &mut cameras {
        if camera.driver {
            if buttons.pressed(MouseButton::Left) {
                camera.look_yaw = (camera.look_yaw - motion.delta.x * 0.005).clamp(-2.2, 2.2);
                camera.look_pitch = (camera.look_pitch - motion.delta.y * 0.005).clamp(-0.8, 0.6);
            }
            continue;
        }
        if buttons.pressed(MouseButton::Left) {
            camera.orbit_yaw -= motion.delta.x * 0.005;
            camera.pitch = (camera.pitch + motion.delta.y * 0.005).clamp(-0.1, 1.4);
        }
        camera.distance = (camera.distance * (1.0 - scroll.delta.y * 0.1)).clamp(3.0, 40.0);
    }
}

pub fn follow(
    time: Res<Time>,
    (terrain, spawn): (Res<Terrain>, Option<Res<crate::terrain::Spawn>>),
    cars: Query<(&Car, &Transform), Without<ChaseCamera>>,
    mut cameras: Query<(&mut ChaseCamera, &mut Transform)>,
    mut idle: Local<Option<(u64, Transform)>>,
    (watched, others): (Res<Watched>, OtherCars),
) {
    let watched = watched.0.and_then(|entity| others.get(entity).ok());
    // Where the car is drawn (see `car::Correction`).
    let ours = cars.single().ok();
    let Some((car, drawn)) = ours
        .map(|(car, drawn)| (Some(car), watched.unwrap_or(drawn)))
        .or(watched.map(|drawn| (None, drawn)))
    else {
        // No car yet (the server gives it): down the road where players start (worked out
        // again when the map changes, joining a server on another).
        if idle.is_some_and(|(map, _)| map != terrain.fingerprint) {
            *idle = None;
        }
        let (_, view) = idle.get_or_insert_with(|| {
            let spawn = spawn
                .as_deref()
                .copied()
                .unwrap_or(crate::terrain::Spawn::DEFAULT);
            // A map without roads (the web's before the server's comes): over its middle.
            let (p, yaw) =
                (terrain.road_spawns(&spawn, 1, 0.0).first().copied()).unwrap_or((Vec2::ZERO, 0.0));
            let ahead = Vec2::new(-yaw.sin(), -yaw.cos());
            let at = |p: Vec2, up: f32| Vec3::new(p.x, terrain.sample(p.x, p.y).0 + up, p.y);
            let (eye, target) = (at(p - ahead * 9.0, 3.0), at(p + ahead * 10.0, 0.5));
            let view = Transform::from_translation(eye).looking_at(target, Vec3::Y);
            (terrain.fingerprint, view)
        });
        for (_, mut transform) in &mut cameras {
            *transform = *view;
        }
        return;
    };
    let target = drawn.translation + Vec3::Y * 0.5;
    for (mut camera, mut transform) in &mut cameras {
        // Trail the car's heading with a little lag, taking the short way around.
        let delta = (heading(drawn.rotation) - camera.yaw + std::f32::consts::PI)
            .rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        camera.yaw += delta * (1.0 - (-3.0 * time.delta_secs()).exp());

        if let (Some(car), true, None) = (car, camera.driver, watched) {
            // Fixed to the seat: the view moves with every bump and roll of the body.
            // Looking back, the head turns all the way round, level, and leans over to the
            // centreline to see out between the seats.
            let rotation = drawn.rotation;
            let stick = camera.stick;
            let mut eye = car.setup.eye;
            let (look_yaw, look_pitch) = if camera.back {
                eye.x += (car.setup.body_offset.x - eye.x) * BACK_CENTRE;
                (std::f32::consts::PI, 0.0)
            } else {
                let up = if stick.y > 0.0 { STICK_UP } else { STICK_DOWN };
                (
                    (camera.look_yaw + stick.x * STICK_YAW).clamp(-2.6, 2.6),
                    (camera.look_pitch + stick.y * up).clamp(-0.9, 0.7),
                )
            };
            *transform = Transform::from_translation(drawn.translation + rotation * eye)
                .with_rotation(
                    rotation * Quat::from_rotation_y(look_yaw) * Quat::from_rotation_x(look_pitch),
                );
            continue;
        }
        // Looking back, from ahead of the car.
        let (yaw, pitch) = if camera.back {
            (camera.yaw + std::f32::consts::PI, camera.pitch)
        } else {
            (
                camera.yaw + camera.orbit_yaw + camera.stick.x * STICK_ORBIT,
                (camera.pitch - camera.stick.y * STICK_PITCH).clamp(-0.1, 1.4),
            )
        };
        let rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch);
        let mut position = target + rotation * Vec3::new(0.0, 0.0, camera.distance);
        position.y = position
            .y
            .max(terrain.sample(position.x, position.z).0 + 0.5);
        *transform = Transform::from_translation(position).looking_at(target, Vec3::Y);
    }
}
