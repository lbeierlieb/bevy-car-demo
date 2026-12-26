//! Camera on the active car: a chase view (drag with the left mouse button to orbit, scroll
//! or hold the zoom buttons, `Action::ZoomIn`/`ZoomOut`, to zoom; the map takes the scroll
//! wheel while it's open, and the zoom buttons it has bound, see `input::Mode`) and a driver's view from the seat (drag to look around). C switches views,
//! facing forward again (the chase view keeps its zoom); B (or the wheel's look-back
//! button) held looks backwards in either. A stick bound to looking around turns the head
//! (or swings the chase camera round the car) as far as it's pushed, on top of the mouse's,
//! and lets it come back to the front when let go. Watching another player, the chase
//! view follows their car instead (`Watched`). The chase view can widen with the car's
//! speed (`widening`, a display setting), the driver's view never.

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;

use crate::car::{Car, heading};
use crate::input::WheelInput;
use crate::terrain::Terrain;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Watched>().add_systems(
            Update,
            (look_from, apply_fov, switch_view, orbit, follow)
                .chain()
                .after(crate::car::Placed),
        );
    }
}

/// Vertical field of view in the chase and driver's views by default (the player sets
/// them in the menu, `menu::Display`).
pub const CHASE_FOV: f32 = std::f32::consts::FRAC_PI_4;
pub const DRIVER_FOV: f32 = 0.95;
/// How much wider the chase view gets at speed by default (user's decision; the player
/// sets it in the menu, `menu::Display`).
pub const SPEED_FOV: f32 = 15.0_f32.to_radians();
/// The chase view widens with speed from `WIDEN_FROM` to `WIDEN_TO` (m/s: town speed to
/// motorway speed), smoothly, by the display setting's amount at most.
const WIDEN_FROM: f32 = 50.0 / 3.6;
const WIDEN_TO: f32 = 200.0 / 3.6;
/// How quickly the widening follows the speed (1/s): slowly, so bumps, crashes and the
/// speed's own jitter don't make the view pump, and each frame's change is too small for
/// motion blur to smear (it isn't a cut either: `graphics::skip_cuts` looks only at
/// where the camera is and where it looks).
const WIDEN_RATE: f32 = 1.2;
/// The driver looks slightly down by default, so the gauges are in view.
const DRIVER_PITCH: f32 = -0.08;
/// The chase view's default height angle.
const CHASE_PITCH: f32 = 0.3;
/// The chase view's distance from the car (m): closest and farthest.
const CLOSEST: f32 = 3.0;
const FARTHEST: f32 = 40.0;
/// Zooming the chase view: e-folds of its distance per notch of a scroll wheel (a line; a
/// touchpad's or a browser's pixels count `PIXELS_PER_LINE` to the line), at most
/// `MOST_LINES` a frame, so a flick of a free-spinning wheel doesn't jump from one end to
/// the other; and per second with a zoom button held.
const SCROLL_ZOOM: f32 = 0.05;
const PIXELS_PER_LINE: f32 = 100.0;
const MOST_LINES: f32 = 2.0;
const BUTTON_ZOOM: f32 = 1.0;
/// How fast the head turns to something by itself (a share of what's left, 1/s).
const HEAD_RATE: f32 = 6.0;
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

/// Our car flown on a quick travel (`travel::clouds` sets it): the chase view, whatever
/// the camera was, from behind along the trip's `course` (a yaw, once known), farther
/// out; the driver's view comes back when it's over.
#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct TripView {
    pub on: bool,
    pub course: Option<f32>,
}

/// How far behind the rocket the chase view is at least (m).
const TRIP_DISTANCE: f32 = 16.0;

#[derive(Component)]
pub struct ChaseCamera {
    /// The driver's view is chosen. It's shown (`driver()`) unless there's something to see
    /// from outside.
    driver: bool,
    /// Watching another player or flying on a quick travel: the chase view, whichever is
    /// chosen (set by `look_from`).
    outside: bool,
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
    /// Where the eye is in our car's frame while in its driver's seat (set by `follow`;
    /// none in the chase view or watching another).
    seat: Option<Vec3>,
    /// Vertical fields of view (radians), from the display settings.
    chase_fov: f32,
    driver_fov: f32,
    /// How much the chase view widens at full speed, from the display settings, and how
    /// much it is widened now (radians).
    speed_fov: f32,
    widened: f32,
}

impl Default for ChaseCamera {
    fn default() -> Self {
        Self {
            driver: false,
            outside: false,
            yaw: 0.0,
            orbit_yaw: 0.0,
            pitch: CHASE_PITCH,
            distance: 9.0,
            look_yaw: 0.0,
            look_pitch: DRIVER_PITCH,
            back: false,
            stick: Vec2::ZERO,
            seat: None,
            chase_fov: CHASE_FOV,
            driver_fov: DRIVER_FOV,
            speed_fov: SPEED_FOV,
            widened: 0.0,
        }
    }
}

impl ChaseCamera {
    /// Puts the camera in the driver's seat.
    pub fn sit(&mut self) {
        self.driver = true;
    }

    /// Turns the driver's head some of the way to `yaw` (radians, left more than 0) and back to its
    /// usual height; whether it's there.
    pub fn turn_head(&mut self, yaw: f32, dt: f32) -> bool {
        let share = 1.0 - (-HEAD_RATE * dt).exp();
        self.look_yaw += (yaw - self.look_yaw) * share;
        self.look_pitch += (DRIVER_PITCH - self.look_pitch) * share;
        (yaw - self.look_yaw).abs() < 0.005
    }

    /// Whether the camera is in the driver's seat (not while it shows something from
    /// outside, though the driver's view is chosen).
    pub fn driver(&self) -> bool {
        self.driver && !self.outside
    }

    /// Where the eye is in our car's frame while it's in the driver's seat (none in the
    /// chase view, watching another, or without a car).
    pub fn seat_eye(&self) -> Option<Vec3> {
        self.seat
    }

    /// A camera in the driver's seat with its eye at `eye` in the car's frame (none: in
    /// the chase view), for tests.
    #[cfg(test)]
    pub(crate) fn seated(eye: Option<Vec3>) -> Self {
        Self {
            driver: eye.is_some(),
            seat: eye,
            ..default()
        }
    }

    /// Turns the driver's head (radians: yaw to the left, pitch up), for shots.
    #[cfg(feature = "shot")]
    pub fn look(&mut self, yaw: f32, pitch: f32) {
        (self.look_yaw, self.look_pitch) = (yaw, pitch);
    }

    /// The field of view and near plane for the view it's in.
    pub fn lens(&self) -> (f32, f32) {
        if self.driver() {
            (self.driver_fov, 0.02)
        } else {
            (self.chase_fov + self.widened, 0.1)
        }
    }
}

/// How much wider the chase view is at `speed` (m/s), for a setting of `amount` at most:
/// nothing up to town speed, all of it from motorway speed on, eased in between.
pub fn widening(speed: f32, amount: f32) -> f32 {
    let t = ((speed - WIDEN_FROM) / (WIDEN_TO - WIDEN_FROM)).clamp(0.0, 1.0);
    amount * t * t * (3.0 - 2.0 * t)
}

/// The widening `now` a frame of `dt` later, following `wanted` with a lag.
fn widen_towards(now: f32, wanted: f32, dt: f32) -> f32 {
    now + (wanted - now) * (1.0 - (-WIDEN_RATE * dt).exp())
}

/// Whether the cameras look from outside: at another player's car, or at ours flown on a
/// quick travel.
pub fn look_from(
    (watched, others): (Res<Watched>, OtherCars),
    trip: Option<Res<TripView>>,
    mut cameras: Query<&mut ChaseCamera>,
) {
    let watching = watched.0.is_some_and(|entity| others.contains(entity));
    let outside = watching || trip.is_some_and(|trip| trip.on);
    for mut camera in &mut cameras {
        camera.outside = outside;
    }
}

/// Takes the fields of view from the display settings and widens the chase view with the
/// speed of the car it follows, onto the lens unless a shop's scene has the camera (it
/// puts `lens` back on leaving).
fn apply_fov(
    time: Res<Time>,
    display: Option<Res<crate::menu::Display>>,
    away: Option<Res<crate::car::Away>>,
    (cars, remotes, watched): (
        Query<&Car>,
        Query<&crate::net::client::RemoteCar>,
        Res<Watched>,
    ),
    mut cameras: Query<(&mut ChaseCamera, &mut Projection)>,
) {
    let Some(display) = display else {
        return;
    };
    let away = away.is_some_and(|away| away.0);
    let body = match watched.0 {
        Some(entity) => remotes.get(entity).ok().and_then(|car| car.body.as_ref()),
        None => cars.single().ok().map(|car| &car.body),
    };
    let speed = body.map_or(0.0, |body| body.velocity.length());
    for (mut camera, mut projection) in &mut cameras {
        camera.driver_fov = display.driver_fov.to_radians();
        camera.chase_fov = display.chase_fov.to_radians();
        camera.speed_fov = display.speed_fov.to_radians();
        let wanted = widening(speed, camera.speed_fov);
        camera.widened = widen_towards(camera.widened, wanted, time.delta_secs());
        if !away && let Projection::Perspective(perspective) = &mut *projection {
            let (fov, near) = camera.lens();
            if (perspective.fov, perspective.near) != (fov, near) {
                (perspective.fov, perspective.near) = (fov, near);
            }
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
    (motion, scroll): (Res<AccumulatedMouseMotion>, Res<AccumulatedMouseScroll>),
    (wheel, map, time): (
        Option<Res<WheelInput>>,
        Option<Res<crate::map::MapView>>,
        Res<Time>,
    ),
    mut cameras: Query<&mut ChaseCamera>,
) {
    // Lines scrolled towards the car this frame (the map takes them while it's open), and
    // the zoom buttons (`read_wheel` leaves out those the map has while it's open).
    let lines = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / PIXELS_PER_LINE,
    };
    let buttons_zoom = wheel.map_or(0.0, |w| {
        f32::from(u8::from(w.zoom_in)) - f32::from(u8::from(w.zoom_out))
    });
    let scrolled = if map.is_some_and(|m| m.open) {
        0.0
    } else {
        lines.clamp(-MOST_LINES, MOST_LINES) * SCROLL_ZOOM
    };
    let zoom = scrolled + buttons_zoom * BUTTON_ZOOM * time.delta_secs().min(0.1);
    for mut camera in &mut cameras {
        if camera.driver() {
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
        if zoom != 0.0 {
            camera.distance = (camera.distance * (-zoom).exp()).clamp(CLOSEST, FARTHEST);
        }
    }
}

pub fn follow(
    time: Res<Time>,
    (terrain, spawn): (Res<Terrain>, Option<Res<crate::terrain::Spawn>>),
    cars: Query<(&Car, &Transform), Without<ChaseCamera>>,
    mut cameras: Query<(&mut ChaseCamera, &mut Transform)>,
    mut idle: Local<Option<(u64, Transform)>>,
    (watched, others): (Res<Watched>, OtherCars),
    trip: Option<Res<TripView>>,
) {
    let trip = trip.map_or(TripView::default(), |trip| *trip);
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
        for (mut camera, mut transform) in &mut cameras {
            camera.seat = None;
            transform.set_if_neq(*view);
        }
        return;
    };
    let target = drawn.translation + Vec3::Y * 0.5;
    for (mut camera, mut transform) in &mut cameras {
        // Trail the car's heading with a little lag, taking the short way around.
        let wanted = trip.course.unwrap_or_else(|| heading(drawn.rotation));
        let delta = (wanted - camera.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        camera.yaw += delta * (1.0 - (-3.0 * time.delta_secs()).exp());

        if let Some(car) = car.filter(|_| camera.driver()) {
            // Fixed to the seat: the view moves with every bump and roll of the body.
            // Looking back, the head turns all the way round, level, and leans over to the
            // centreline to see out between the seats.
            let rotation = drawn.rotation;
            let stick = camera.stick;
            let mut eye = car.setup.eye + car.setup.eyes_moved;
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
            camera.seat = Some(eye);
            *transform = Transform::from_translation(drawn.translation + rotation * eye)
                .with_rotation(
                    rotation * Quat::from_rotation_y(look_yaw) * Quat::from_rotation_x(look_pitch),
                );
            continue;
        }
        camera.seat = None;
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
        let distance = if trip.on {
            camera.distance.max(TRIP_DISTANCE)
        } else {
            camera.distance
        };
        let mut position = target + rotation * Vec3::new(0.0, 0.0, distance);
        position.y = position
            .y
            .max(terrain.sample(position.x, position.z).0 + 0.5);
        *transform = Transform::from_translation(position).looking_at(target, Vec3::Y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widening_eases_in_from_town_to_motorway_speed() {
        let amount = 10f32.to_radians();
        assert_eq!(widening(0.0, amount), 0.0);
        assert_eq!(widening(WIDEN_FROM, amount), 0.0);
        let half = widening((WIDEN_FROM + WIDEN_TO) / 2.0, amount);
        assert!((half - amount / 2.0).abs() < 1e-6, "{half}");
        assert_eq!(widening(WIDEN_TO, amount), amount);
        assert_eq!(widening(WIDEN_TO * 2.0, amount), amount, "saturates");
        assert_eq!(widening(WIDEN_TO, 0.0), 0.0, "off");
        // Rising all the way, gently at both ends.
        let at = |kmh: f32| widening(kmh / 3.6, amount);
        assert!((50..200).all(|kmh| at(kmh as f32 + 1.0) >= at(kmh as f32)));
        assert!(at(60.0) < amount * 0.05 && at(190.0) > amount * 0.95);
    }

    #[test]
    fn widening_follows_the_speed_with_a_lag() {
        let amount = 15f32.to_radians();
        let dt = 1.0 / 60.0;
        // A crash from motorway speed to a standstill: no frame's change is big enough
        // to see as a jump, and it settles in a few seconds.
        let mut now = amount;
        let mut largest: f32 = 0.0;
        for frame in 0..(60 * 4) {
            let next = widen_towards(now, widening(0.0, amount), dt);
            largest = largest.max((now - next).abs());
            now = next;
            if frame == 59 {
                assert!(now > amount * 0.25, "a second on: {now}");
            }
        }
        assert!(largest < 0.5f32.to_radians(), "{}", largest.to_degrees());
        assert!(now < amount * 0.01, "{now}");
        // A bump's one-frame drop of speed hardly shows.
        let after = widen_towards(amount, widening(WIDEN_FROM, amount), dt);
        assert!(amount - after < 0.3f32.to_radians());
        // The same however the frames come.
        let (fine, coarse) = (
            (0..10).fold(0.0, |now, _| widen_towards(now, amount, 0.01)),
            widen_towards(0.0, amount, 0.1),
        );
        assert!((fine - coarse).abs() < 1e-6);
    }

    /// The camera's systems on our car and another at `other`, with the camera in the
    /// driver's seat.
    fn seated_world() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, CameraPlugin))
            .init_resource::<WheelInput>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<TripView>()
            .init_resource::<crate::menu::Display>()
            .insert_resource(Terrain::empty());
        let car = Car::new(default(), Vec3::ZERO, Quat::IDENTITY);
        app.world_mut().spawn((car, Transform::default()));
        let other = app
            .world_mut()
            .spawn(Transform::from_xyz(50.0, 0.0, 0.0))
            .id();
        let mut camera = ChaseCamera::default();
        camera.sit();
        let perspective = Projection::Perspective(default());
        app.world_mut()
            .spawn((camera, Transform::default(), perspective));
        (app, other)
    }

    /// Sat in the driver's seat, watching another player or flying by rocket shows the chase
    /// view: dragging and zooming move that, through its lens, and the seat's look stays
    /// as it was for coming back.
    #[test]
    fn the_view_from_outside_moves_with_the_driver_seated() {
        for flying in [false, true] {
            let (mut app, other) = seated_world();
            let mut cameras = app.world_mut().query::<(&ChaseCamera, &Projection)>();
            app.update();
            let near = |projection: &Projection| match projection {
                Projection::Perspective(p) => p.near,
                _ => panic!("no perspective"),
            };
            let (camera, projection) = cameras.single(app.world()).unwrap();
            assert!(camera.driver() && camera.seat_eye().is_some());
            assert_eq!(near(projection), 0.02);
            if flying {
                app.world_mut().resource_mut::<TripView>().on = true;
            } else {
                app.world_mut().resource_mut::<Watched>().0 = Some(other);
            }
            let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            app.world_mut()
                .resource_mut::<AccumulatedMouseMotion>()
                .delta = Vec2::new(40.0, 0.0);
            app.world_mut()
                .resource_mut::<AccumulatedMouseScroll>()
                .delta = Vec2::new(0.0, 1.0);
            app.update();
            let (camera, projection) = cameras.single(app.world()).unwrap();
            assert!(!camera.driver() && camera.seat_eye().is_none(), "{flying}");
            assert_eq!(near(projection), 0.1);
            assert!(camera.orbit_yaw != 0.0 && camera.distance < 9.0);
            assert_eq!(camera.look_yaw, 0.0);
            // Back in the seat when it's over.
            app.world_mut().resource_mut::<TripView>().on = false;
            app.world_mut().resource_mut::<Watched>().0 = None;
            app.update();
            let (camera, projection) = cameras.single(app.world()).unwrap();
            assert!(camera.driver() && camera.seat_eye().is_some());
            assert_eq!(near(projection), 0.02);
        }
    }
}
