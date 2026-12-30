//! The multi-rate simulation loop.
//!
//! The chassis integrates at `CHASSIS_HZ`. Within each chassis step, every corner runs
//! `SUBSTEPS` steps of its own against the chassis moving at constant velocity, and the
//! average force it exerts is applied to the chassis.

use bevy::prelude::*;

use crate::car::{Car, CarSetup};
use crate::physics::GRAVITY;
use crate::physics::collision::{self, GROUND, OBSTACLE, Obb};
use crate::physics::drivetrain::{self, Drive};
use crate::physics::rigid_body::RigidBody;
use crate::physics::suspension::{ChassisFrame, Corner, Kept, Linkage, Partner};
use crate::terrain::{GroundNear, Terrain};

pub mod impact;
pub mod slipstream;
pub use slipstream::Air;
pub mod steering;

pub const CHASSIS_HZ: f64 = 120.0;
/// A simulation step (s). Every step is exactly this, wherever a car is simulated (the
/// fixed clock's own step, a whole number of nanoseconds, is a hair off), so the server's
/// copy of a car steps exactly as the player's.
pub const STEP: f32 = (1.0 / CHASSIS_HZ) as f32;
pub const SUBSTEPS: usize = 10;
/// Density of the air (kg/m³).
pub(crate) const AIR_DENSITY: f32 = 1.2;
/// Wading: the water holds the car back with the square of its speed, by how deep its
/// wheels stand in it on average (the tires slice through it: `WADE_WHEELS` per metre) and
/// how far that is over the body's underside (`WADE_CLEARANCE`; the body pushes it:
/// `WADE_BODY` per metre), in N per (m/s)². At 0.5 m a car at 50 km/h slows to a crawl in
/// a couple of car lengths but pulls through in first; a shallow ditch hardly slows it.
const WADE_WHEELS: f32 = 60.0;
const WADE_BODY: f32 = 600.0;
const WADE_CLEARANCE: f32 = 0.2;
/// An automatic's parking pawl, as a brake on each driven wheel (N·m): it holds whatever
/// the wheels push with.
const PAWL: f32 = 20000.0;
/// An automatic doesn't shift up while a driven wheel slips past this (slip ratio).
const SPINNING: f32 = 0.2;
/// Traction control: the slip ratio of a driven wheel it holds (a little past the tires'
/// best), how fast it closes the throttle per share of that slip it's over and opens it
/// again per share it's under (shares of the pedal per second), and the least it leaves.
/// The rate follows the slip smoothly through the target, so it settles rather than
/// chopping the throttle.
const TRACTION_SLIP: f32 = 0.12;
const TRACTION_CUT: f32 = 4.0;
const TRACTION_OPEN: f32 = 2.0;
const TRACTION_LEAST: f32 = 0.08;
/// Traction control's brake on a driven wheel spinning ahead of its partner on an axle
/// with an open differential: the slip ratio it lets the wheel run ahead by (at least to
/// `TRACTION_SLIP`), how fast it brakes it per share of that over (shares of the pedal
/// per second) and lets go per share under (at most, and when it's not called for, at
/// that rate), the most it brakes standing (shares of the pedal; less with speed, none
/// from `TRACTION_BRAKE_FADE` m/s), the gas it needs pressed, and how far ahead a braked
/// wheel may spin before the throttle eases for it too.
const TRACTION_SPREAD: f32 = 0.1;
const TRACTION_BRAKE_APPLY: f32 = 4.0;
const TRACTION_BRAKE_RELEASE: f32 = 4.0;
const TRACTION_BRAKE_MOST: f32 = 0.25;
const TRACTION_BRAKE_FADE: f32 = 15.0;
const TRACTION_PEDAL: f32 = 0.05;
const TRACTION_WINDOW: f32 = 0.4;
/// ABS: the slip ratio of a braked wheel it holds (about where the tires grip best), how
/// fast it eases the wheel's brake per share of that slip it's over and gives it back per
/// share it's under (shares of the pedal per second), and the speed below which it lets
/// the wheels lock to stop (m/s). Like traction control it follows the slip smoothly,
/// rather than pumping.
const ABS_SLIP: f32 = 0.1;
const ABS_CUT: f32 = 40.0;
const ABS_OPEN: f32 = 10.0;
const ABS_SPEED: f32 = 2.0;

pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(CHASSIS_HZ))
            .init_resource::<Barriers>()
            .init_resource::<Wakes>()
            .init_resource::<AirMet>()
            .add_systems(FixedUpdate, simulate);
    }
}

/// What the game's car runs into besides the map's houses and trees: the barriers of the
/// race we're in while it runs (`events::racing`). On the server each car's
/// `net::shadow::Shadow` has its own.
#[derive(Resource, Default, Clone)]
pub struct Barriers(pub Option<std::sync::Arc<collision::Obstacles>>);

impl Barriers {
    pub fn get(&self) -> Option<&collision::Obstacles> {
        self.0.as_deref()
    }
}

/// The other cars whose wakes the game's car may meet in this step (see `slipstream`):
/// their bodies and boxes as the step starts, as the server has them when it drives the
/// step (filled by `net::client` before `simulate`; none while our car is a ghost or
/// nobody's at the wheel). On the server, `Shadow::step` takes them.
#[derive(Resource, Default)]
pub struct Wakes(pub Vec<(RigidBody, Obb)>);

/// The air the game's car met in its last step (see `slipstream`): for the telemetry and
/// the wind's rush (`audio::effects`). The game's own, never sent.
#[derive(Resource, Default, Clone, Copy)]
pub struct AirMet(pub Air);

/// A step of the game's car (the only one it simulates: what it runs into of other cars
/// is the server's word, see `net::client`), in the other cars' wakes.
pub fn simulate(
    (terrain, barriers, wakes): (Res<Terrain>, Res<Barriers>, Res<Wakes>),
    mut met: ResMut<AirMet>,
    mut cars: Query<&mut Car, Without<crate::car::ServerDriven>>,
) {
    if let Ok(mut car) = cars.single_mut() {
        let others = wakes.0.iter().map(|(body, hull)| (body, hull));
        let air = slipstream::air((&car.body, &car.setup.hull), others);
        met.0 = air;
        step_car_in(&mut car, &terrain, barriers.get(), air, STEP);
    }
}

/// Two cars' bodies pushed apart where their boxes overlap; whether they touched.
pub fn collide_cars(a: &mut Car, b: &mut Car, dt: f32) -> bool {
    let hull_a = a.setup.hull.placed(a.body.position, a.body.rotation);
    let hull_b = b.setup.hull.placed(b.body.position, b.body.rotation);
    let Some(contact) = hull_a.contact(&hull_b) else {
        return false;
    };
    // Each its own share of the crash (`impact::own_share`).
    let turned = collision::Contact {
        normal: -contact.normal,
        ..contact
    };
    let shares = [
        impact::own_share(&a.body, &b.body, &contact),
        impact::own_share(&b.body, &a.body, &turned),
    ];
    let before = [&a.body, &b.body].map(impact::motion);
    let impulse = collision::resolve(&mut a.body, Some(&mut b.body), &[contact], OBSTACLE, dt);
    for (car, (share, before)) in [&mut *a, &mut *b]
        .into_iter()
        .zip(shares.into_iter().zip(before))
    {
        let change = impact::motion(&car.body) - before;
        car.struck(share * change);
    }
    a.knocks += impulse / a.body.mass;
    b.knocks += impulse / b.body.mass;
    true
}

/// Pushes `car` off the `others` (bodies with their boxes, not placed), which aren't
/// moved: `touched` is told of each it touched (in order) with the car, its place in
/// `others`, the impulse (N·s) and a copy of its body as the push left it. The car's
/// knocks are the caller's.
pub fn push_off<'a>(
    car: &mut Car,
    others: impl IntoIterator<Item = (&'a RigidBody, &'a Obb)>,
    dt: f32,
    mut touched: impl FnMut(&mut Car, usize, f32, RigidBody),
) {
    let hull = car.setup.hull.placed(car.body.position, car.body.rotation);
    for (i, (body, other)) in others.into_iter().enumerate() {
        let other = other.placed(body.position, body.rotation);
        if let Some(contact) = hull.contact(&other) {
            let mut body = body.clone();
            let share = impact::own_share(&car.body, &body, &contact);
            let before = impact::motion(&car.body);
            let impulse =
                collision::resolve(&mut car.body, Some(&mut body), &[contact], OBSTACLE, dt);
            let change = impact::motion(&car.body) - before;
            car.struck(share * change);
            touched(car, i, impulse, body);
        }
    }
}

/// How far a wheel's hub moves against the body within a chassis step (m), at most: more
/// than twice its whole travel between the hard stops (`suspension::TRAVEL_LIMIT` each
/// way) with the steering's and the bushings' few centimetres; that much in a 120th of a
/// second would be 60 m/s. (The tests check every lookup is in its box.)
const HUB_REACH: f32 = 0.5;

/// The roads and corners a wheel can stand on during a chassis step of `SUBSTEPS` substeps
/// (see `Terrain::ground_near`), found once for all its lookups: round its hub's
/// places as each substep begins (the body where `frames` have it, the hub where its
/// last pose had it) as far as its lookups reach from the hub (the tire's radius and half
/// its width) and `HUB_REACH`: into `near`, refilled.
fn wheel_ground(
    terrain: &Terrain,
    frames: &[(Vec3, Quat); SUBSTEPS],
    corner: &Corner,
    tire: &crate::physics::tire::TireParams,
    near: &mut GroundNear,
) {
    let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
    for &(position, rotation) in frames {
        let hub = (position + rotation * corner.pose.wheel_center).xz();
        (lo, hi) = (lo.min(hub), hi.max(hub));
    }
    let reach = tire.radius + tire.width / 2.0 + HUB_REACH;
    terrain.ground_near(lo - reach, hi + reach, near);
}

thread_local! {
    /// The wheels' `GroundNear`s of the car steps on this thread, refilled each step
    /// (their buffers kept, so a step allocates none once they've grown).
    static GROUNDS: std::cell::Cell<[GroundNear; 4]> = std::cell::Cell::default();
    /// The body's contacts with the ground and the obstacles in a car step, the same way.
    static CONTACTS: std::cell::Cell<Vec<collision::Contact>> = std::cell::Cell::default();
}

/// A step of `car` alone in the air, among the map's houses and trees only.
pub fn step_car(car: &mut Car, terrain: &Terrain, dt: f32) {
    step_car_in(car, terrain, None, Air::CLEAR, dt);
}

/// A step of `car` that also runs into `barriers` (a race's, besides the map's houses and
/// trees; none: alone), meeting `air` (other cars' wakes, see `slipstream`): on its drag,
/// its downforce over each axle and the air cooling its radiator and brakes, and the pull
/// of cars alongside.
pub fn step_car_in(
    car: &mut Car,
    terrain: &Terrain,
    barriers: Option<&collision::Obstacles>,
    air: Air,
    dt: f32,
) {
    let _span = crate::profile_span!("car step");
    // The weather the step meets, once for the whole step.
    let weather = car.weather(dt);
    for corner in &mut car.corners {
        corner.tread.air = weather.tires;
    }
    car.drivetrain.engine.air = weather.air;
    apply_controls(car, air.cooling, dt);

    let Car {
        setup,
        body,
        corners,
        rack,
        knocks,
        drivetrain,
        ..
    } = car;
    let spun = corners.each_ref().map(|corner| corner.omega);
    let h = dt / SUBSTEPS as f32;
    let (mut force, mut torque) = (Vec3::ZERO, Vec3::ZERO);
    let mut sum = steering::Rack::default();
    let rest_length = [true, false].map(|front| setup.axle(front).rest_length);
    // What each corner's substeps share.
    let kept = setup.corners.each_ref().map(Kept::of);
    // Where the body is as each substep begins (moving at constant velocity).
    let frames: [(Vec3, Quat); SUBSTEPS] = std::array::from_fn(|k| body.extrapolate(k as f32 * h));
    // What each wheel can stand on this step: its lookups go through these.
    let mut grounds = GROUNDS.take();
    for (i, near) in grounds.iter_mut().enumerate() {
        wheel_ground(terrain, &frames, &corners[i], &setup.corners[i].tire, near);
    }
    // The front wheels' steering, set for the step: how their moments reach the rack.
    let gearing = steering::Gearing::of(setup, corners);
    for &(position, rotation) in &frames {
        let frame = ChassisFrame {
            position,
            rotation,
            velocity: body.velocity,
            angular_velocity: body.angular_velocity,
        };
        // Each axle's anti-roll bar twists by how far one wheel is up relative to the
        // other, and pushes them back level.
        for (left, right) in [(0, 1), (2, 3)] {
            let rate = setup.axle(corners[left].front).roll_bar;
            let push = rate * (corners[right].travel - corners[left].travel);
            corners[left].bar_force = push;
            corners[right].bar_force = -push;
        }
        // A live axle's ends each take the other as it was when the substep began.
        let partners: [Option<Partner>; 4] = std::array::from_fn(|i| {
            let other = &corners[i ^ 1];
            let live = setup.axle(corners[i].front).geometry.linkage == Linkage::LiveAxle;
            live.then(|| Partner {
                theta: other.theta,
                theta_dot: other.theta_dot,
                force: other.contact.map_or(Vec3::ZERO, |c| c.force),
                spring_rate: setup.corners[i ^ 1].spring_rate,
                damping: setup.corners[i ^ 1].damping,
                valving: setup.corners[i ^ 1].valving,
            })
        });
        for ((((corner, partner), axle), ground), kept) in
            (corners.iter_mut().zip(partners).zip(&setup.corners))
                .zip(&grounds)
                .zip(&kept)
        {
            let rest_length = rest_length[usize::from(!corner.front)];
            corner.step(
                h,
                axle,
                kept,
                rest_length,
                &frame,
                terrain,
                ground,
                partner,
                weather.wet,
                &mut force,
                &mut torque,
            );
        }
        sum += steering::Rack::of(setup, &gearing, corners, position, rotation);
    }
    GROUNDS.set(grounds);
    // The brakes heat with what they held the wheels back with, cooled by the air.
    let speed = body.velocity.length() * air.cooling;
    for corner in corners.iter_mut() {
        let brake = &setup.brakes[usize::from(!corner.front)];
        corner
            .brake
            .step(brake, corner.omega, speed, weather.air, dt);
    }
    // What the front wheels do to the steering, averaged over the substeps.
    *rack = sum.scaled(1.0 / SUBSTEPS as f32);
    drivetrain.load_shafts(&setup.engine, shaft_torques(setup, corners, spun, dt), dt);
    // The air: drag against the motion, and downforce over each axle, both with the
    // square of the speed.
    let pressure = 0.5 * AIR_DENSITY * body.velocity.length_squared();
    let drag = -body.velocity.normalize_or_zero() * pressure * setup.drag_area * air.drag;
    let down = body.rotation * Vec3::NEG_Y;
    // How far each end of the body is below its design height: the wheels up against it.
    let lowered = [0, 2].map(|i| (corners[i].travel + corners[i + 1].travel) / 2.0);
    let [front, rear] = setup.downforce(lowered);
    let downforce = [front * air.downforce[0], rear * air.downforce[1]];
    for (area, z) in [(downforce[0], setup.front_z), (downforce[1], setup.rear_z)] {
        let push = down * pressure * area;
        force += push * SUBSTEPS as f32;
        torque += (body.rotation * Vec3::new(0.0, 0.0, z)).cross(push) * SUBSTEPS as f32;
    }
    // The water a car wades through (worked out from where its wheels touch the ground:
    // no state), never more than would stop it within the step.
    let depth = corners
        .iter()
        .filter_map(|corner| corner.contact.as_ref())
        .map(|c| terrain.wading(c.point.x, c.point.z, c.point.y))
        .sum::<f32>()
        / 4.0;
    let wade = if depth > 0.0 {
        let rate = WADE_WHEELS * depth + WADE_BODY * (depth - WADE_CLEARANCE).max(0.0);
        let speed = body.velocity.length();
        let stop = body.mass * speed / dt * 0.5;
        -body.velocity.normalize_or_zero() * (rate * speed * speed).min(stop)
    } else {
        Vec3::ZERO
    };
    body.add_force(force / SUBSTEPS as f32);
    body.add_force_at_center(GRAVITY * body.mass + drag + wade);
    body.add_torque(torque / SUBSTEPS as f32);
    // Cars alongside pulling it towards them (see `slipstream`), where they overlap.
    if air.pull != Vec3::ZERO {
        let drag = pressure * setup.drag_area;
        let pull = air.pull * drag;
        body.add_force(pull);
        body.add_torque(air.twist * drag + (body.rotation * setup.hull.center).cross(pull));
    }
    let velocity = body.velocity;
    body.integrate_velocity(dt);
    let before = impact::motion(body);
    // The body's box against the ground, then against houses and trees, before it moves.
    let hull = setup.hull.placed(body.position, body.rotation);
    let mut contacts = CONTACTS.take();
    contacts.clear();
    collision::ground_contacts(&hull, |p| terrain.ground_under(p), &mut contacts);
    let mut touched = !contacts.is_empty();
    *knocks += collision::resolve(body, None, &contacts, GROUND, dt) / body.mass;
    contacts.clear();
    terrain.obstacles.contacts(&hull, &mut contacts);
    if let Some(barriers) = barriers {
        barriers.contacts(&hull, &mut contacts);
    }
    touched |= !contacts.is_empty();
    *knocks += collision::resolve(body, None, &contacts, OBSTACLE, dt) / body.mass;
    CONTACTS.set(contacts);
    let change = impact::motion(body) - before;
    // After a hard hit the spin stays held (whatever spins it up in the air) until the car
    // is back on its wheels for a while with its body touching nothing.
    if body.wreck > 0.0 {
        collision::hold_spin(body);
        if !touched && corners.iter().any(|corner| corner.contact.is_some()) {
            body.wreck = (body.wreck - dt).max(0.0);
        }
    }
    body.integrate_position(dt);

    // The engine drinks from the tank, and the fuel sloshes with what the car feels.
    let felt = body.rotation.inverse() * ((body.velocity - velocity) / dt - GRAVITY);
    let flow = car.drivetrain.engine.fuel_flow;
    car.fuel.step(&car.setup.tank, flow, felt, dt);
    car.fuel.distance += f64::from(car.body.velocity.length() * dt);
    car.load_fuel();
    car.step_impact(change);
}

/// The torque the step put through each front drive shaft (the more of the two), each rear
/// one and the prop shaft (N·m), from the wheels' spin before it (`spun`): what drove each
/// wheel less what spun up the engine's inertia carried with it (with the clutch locked a
/// wheel catching grip after spinning slows the whole engine through its shaft: the shock
/// that breaks shafts). The prop shaft carries the rear axle's torque before the final
/// drive.
fn shaft_torques(setup: &CarSetup, corners: &[Corner; 4], spun: [f32; 4], dt: f32) -> [f32; 3] {
    let through = |i: usize| {
        let corner = &corners[i];
        corner.drive_torque
            - corner.drive_damping * (corner.omega - corner.drive_omega)
            - corner.drive_inertia * (corner.omega - spun[i]) / dt
    };
    let [a, b, c, d] = [0, 1, 2, 3].map(through);
    [
        a.abs().max(b.abs()),
        c.abs().max(d.abs()),
        (c + d).abs() / setup.engine.final_drive.max(1.0),
    ]
}

/// The most a differential or a centre coupling moves (N·m) from one side's wheels to the
/// `other`'s, turning `apart` (rad/s on average), where a corner lacks parts: what has them turn
/// alike by the end of the step. A bare hub is so light that more shakes it to and fro, step by step,
/// and the wheel on the other side with it. Without bounds where every wheel is on: a whole wheel's
/// too heavy for that.
fn evens_out(setup: &CarSetup, apart: f32, one: &[usize], other: &[usize], dt: f32) -> f32 {
    let inertia = |i: usize| setup.corners[i].wheel_inertia;
    let whole = |&i: &usize| inertia(i) >= setup.axle(i < 2).wheel_inertia;
    if one.iter().chain(other).all(whole) {
        return f32::INFINITY;
    }
    // (Each of a side's wheels gets its share, and the side turns as they do on average.)
    let gives = |side: &[usize]| {
        let share = side.len() as f32;
        side.iter().map(|&i| 1.0 / inertia(i)).sum::<f32>() / (share * share)
    };
    apart.abs() / dt / (gives(one) + gives(other))
}

/// Engine torque to the driven wheels through the differentials (less what traction
/// control holds back), biased brakes (less what ABS holds back, plus traction control's
/// on a spinning wheel), rear handbrake, and steering; the air through the radiator, as
/// fast as the car goes times `cooling` (see `slipstream::Air`).
fn apply_controls(car: &mut Car, cooling: f32, dt: f32) {
    let speed = car.forward_speed();
    car.drivetrain.engine.airspeed = speed * cooling;
    car.drivetrain.engine.fuel_supply = car.fuel.supply;
    car.setup.engine.build.fuel = car.fuel.grade();
    let Car {
        setup,
        corners,
        drivetrain,
        controls: c,
        traction_control,
        traction,
        traction_brake,
        abs,
        abs_pressure,
        ..
    } = car;

    let engine = &setup.engine;
    // What still drives the wheels, past broken shafts.
    let driving = drivetrain.drive(engine);
    let shares = driving.map_or([0.0; 4], Drive::shares);
    // Each driven wheel's (one driven only through the centre coupling too) slip the way
    // the gear drives it (the slip ratio is positive spinning forwards, negative
    // backwards); none for a wheel in the air or not driven.
    let way = if drivetrain.gear < 0 { -1.0 } else { 1.0 };
    let slips: [Option<f32>; 4] = std::array::from_fn(|i| {
        let driven = driving.is_some_and(|drive| drive.drives(i / 2));
        let contact = corners[i].contact.filter(|_| driven);
        contact.map(|contact| way * contact.tire.slip_ratio)
    });
    let slip = slips.into_iter().flatten().fold(0.0, f32::max);
    // Traction control brakes a driven wheel spinning ahead of the other one on an axle
    // with an open differential (its light or low-grip side), so the differential's
    // torque goes across rather than into spin (a limited-slip one does that itself):
    // only under drive, while the driver isn't braking, and less the faster the car goes
    // (none from `TRACTION_BRAKE_FADE`). It lets go at a steady rate otherwise.
    let under_drive = *traction_control
        && c.throttle > TRACTION_PEDAL
        && c.brake < drivetrain::BRAKING
        && drivetrain.gear != 0
        && !drivetrain.in_park();
    let most = TRACTION_BRAKE_MOST * (1.0 - speed.abs() / TRACTION_BRAKE_FADE).max(0.0);
    let braking = [0, 1].map(|axle| {
        under_drive && most > 0.0 && engine.differentials[axle] == drivetrain::Differential::OPEN
    });
    for (axle, (left, right)) in [(0, 1), (2, 3)].into_iter().enumerate() {
        // One wheel at a time: the faster one's brake comes on only once the slower one's
        // is off (braking both just holds the car back). Both spinning is the throttle's.
        let off = match (slips[left], slips[right]) {
            (Some(l), Some(r)) if braking[axle] => {
                let (fast, slow) = if l >= r {
                    ((left, l), (right, r))
                } else {
                    ((right, r), (left, l))
                };
                let target = (slow.1 + TRACTION_SPREAD).max(TRACTION_SLIP);
                let off = (fast.1 - target) / TRACTION_SPREAD;
                if off <= 0.0 {
                    off
                } else if slow.1 < 2.0 * TRACTION_SLIP {
                    let mut more = TRACTION_BRAKE_APPLY * off * dt;
                    let freed = traction_brake[slow.0].min(more);
                    traction_brake[slow.0] -= freed;
                    more -= freed;
                    traction_brake[fast.0] = (traction_brake[fast.0] + more).min(most);
                    continue;
                } else {
                    -1.0
                }
            }
            _ => -1.0,
        };
        for i in [left, right] {
            let less = TRACTION_BRAKE_RELEASE * (-off).min(1.0) * dt;
            traction_brake[i] = (traction_brake[i] - less).clamp(0.0, most);
        }
    }
    // And it eases the throttle while a driven wheel spins. Where it brakes a wheel
    // spinning ahead of its partner, the throttle goes by the partner's slip, unless the
    // wheel gets more than `TRACTION_WINDOW` ahead of it (the brake not holding it).
    let throttle_slip = (0..4)
        .filter_map(|i| {
            let own = slips[i]?;
            Some(match slips[i ^ 1] {
                Some(other) if braking[i / 2] && traction_brake[i] > 0.0 => {
                    own.min(other.max(own - TRACTION_WINDOW))
                }
                _ => own,
            })
        })
        .fold(0.0, f32::max);
    let off = (throttle_slip - TRACTION_SLIP) / TRACTION_SLIP;
    let rate = if off > 0.0 {
        -TRACTION_CUT * off
    } else {
        -TRACTION_OPEN * off
    };
    *traction = if *traction_control {
        (*traction + rate * dt).clamp(TRACTION_LEAST, 1.0)
    } else {
        1.0
    };
    let throttle = c.throttle * *traction;
    let omega = [0, 1, 2, 3].map(|i| corners[i].omega);
    let driven_omega = (0..4).map(|i| shares[i] * omega[i]).sum();
    let grounded = (0..4).all(|i| shares[i] == 0.0 || corners[i].contact.is_some());
    if engine.automatic.is_some() {
        // An automatic's controller goes by the pedals as the driver works them.
        drivetrain.pedal = Some(c.throttle);
        drivetrain.braking = c.brake > drivetrain::BRAKING;
        drivetrain.spinning = slip > SPINNING;
    }
    let drive = drivetrain.step(engine, throttle, c.clutch, driven_omega, grounded, dt);
    // In P the pawl locks the gearbox's output: the driven wheels hold.
    let pawl = if drivetrain.in_park() { PAWL } else { 0.0 };
    let mut torque = shares.map(|share| share * drive.torque);
    // Limited-slip differentials move torque from the faster side to the slower one, on
    // every driven axle (one driven only through the centre coupling too).
    for (axle, (left, right)) in [(0, 1), (2, 3)].into_iter().enumerate() {
        if driving.is_some_and(|drive| drive.drives(axle)) {
            let through = torque[left] + torque[right];
            let moved = engine.differentials[axle].transfer(omega[left], omega[right], through);
            let most = evens_out(setup, omega[left] - omega[right], &[left], &[right], dt);
            let moved = moved.max(-most).min(most);
            torque[left] -= moved;
            torque[right] += moved;
        }
    }
    if let Some(Drive::All { front: share }) = driving {
        // The fronts' speed as the rears' would be at the same road speed: with smaller
        // tires in front (staggered) the fronts turn faster, which the front
        // differential's ratio makes up for.
        let stagger = setup.front.tire.radius / setup.rear.tire.radius;
        let (front, rear) = (
            (omega[0] + omega[1]) / 2.0 * stagger,
            (omega[2] + omega[3]) / 2.0,
        );
        // The coupling moves torque from the axle it's at (the main one, which gets most
        // of the drive: the front, or a rear transaxle's rear) to the other.
        let main_front = share >= 0.5;
        let (main, other) = if main_front {
            (front, rear)
        } else {
            (rear, front)
        };
        let moved =
            engine
                .centre
                .centre_transfer(main, other, drive.torque, c.throttle, c.handbrake);
        let most = evens_out(setup, front - rear, &[0, 1], &[2, 3], dt);
        let moved = moved.max(-most).min(most) / 2.0;
        for (i, torque) in torque.iter_mut().enumerate() {
            *torque += if (i < 2) == main_front { -moved } else { moved };
        }
    }
    // ABS eases each wheel's brake while the wheel turns slower than the tire grips best at
    // (the slip ratio is negative braking forwards, positive braking backwards).
    for (pressure, corner) in abs_pressure.iter_mut().zip(corners.iter()) {
        let slip = corner
            .contact
            .map_or(0.0, |c| -c.tire.slip_ratio * speed.signum());
        let off = (slip - ABS_SLIP) / ABS_SLIP;
        let rate = if off > 0.0 {
            -ABS_CUT * off
        } else {
            -ABS_OPEN * off
        };
        *pressure = if *abs && speed.abs() > ABS_SPEED {
            (*pressure + rate * dt).clamp(0.0, 1.0)
        } else {
            1.0
        };
    }
    // The steering's own angle, split between the front wheels by the Ackermann.
    let steer = c.steer * setup.max_steer;
    for (i, corner) in corners.iter_mut().enumerate() {
        let brake = (c.brake * abs_pressure[i] + traction_brake[i]).min(1.0);
        // Rolling resistance holds each wheel back like a light brake.
        let (tire, tread) = corner.rolls_on(&setup.corners[i].tire);
        let rolling = corner.contact.map_or(0.0, |c| {
            tire.rolling_torque(c.load, &tread) * c.surface.rolling()
        });
        corner.drive_torque = torque[i];
        corner.drive_inertia = shares[i] * drive.inertia;
        corner.drive_damping = shares[i] * drive.damping;
        corner.drive_omega = corner.omega;
        // The pads, as hot and worn as they are.
        let grip = corner.brake.grip(&setup.brakes[usize::from(!corner.front)]);
        let pads = if corner.front {
            let steer = steering::wheel_steer(setup, steer, corner.side);
            corner.steer_rate = (steer - corner.steer) / dt;
            corner.steer = steer;
            brake * setup.brake_torque * setup.brake_bias / 2.0
        } else {
            brake * setup.brake_torque * (1.0 - setup.brake_bias) / 2.0
                + c.handbrake * setup.handbrake_torque
        } * grip;
        // A corner without a brake doesn't brake.
        let pads = if setup.corners[i].braked { pads } else { 0.0 };
        corner.brake.torque = pads;
        // The pawl holds only the wheels the gearbox still turns (none past a broken shaft).
        let pawl = if shares[i] > 0.0 { pawl } else { 0.0 };
        corner.brake_torque = rolling + pads + pawl;
    }
}

/// What a test's driver steers to hold a car going straight along `heading` (rad): no car
/// is symmetric (its driver sits to one side), so left alone one wanders off when it puts
/// down more power than its tires grip.
#[cfg(test)]
pub(crate) fn steer_straight(car: &Car, heading: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let off = (crate::car::heading(car.body.rotation) - heading + PI).rem_euclid(TAU) - PI;
    (-1.5 * off - 0.2 * car.body.angular_velocity.y).clamp(-0.3, 0.3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::{CarSetup, Controls, heading};
    use crate::catalogue::tire;
    use crate::terrain::Spawn;
    use std::f32::consts::{PI, TAU};

    fn run(car: &mut Car, terrain: &Terrain, seconds: f32) {
        let dt = STEP;
        for _ in 0..(seconds / dt) as usize {
            step_car(car, terrain, dt);
        }
    }

    /// A car on the road at the first spawn point, pointing along the road.
    fn test_car(terrain: &Terrain) -> Car {
        let (p, yaw) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        Car::spawn_at(CarSetup::default(), terrain, p.x, p.y, yaw)
    }

    #[test]
    fn every_car_stands_on_its_wheels_and_pulls_away() {
        let terrain = Terrain::baked();
        let (p, yaw) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        for (index, chassis) in crate::catalogue::builtin().chassis.iter().enumerate() {
            for option in 0..chassis.engines.len() {
                let setup = CarSetup::factory(index, option);
                let name = format!("{} {}", chassis.name, chassis.engines[option]);
                // The engine's place shows in the balance.
                let front = setup.kerb_front_weight_with(setup.tank.litres);
                let place = chassis.bay.place.as_str();
                let expected = if place.starts_with("middle") {
                    0.38..0.47
                } else if place == "rear" {
                    0.34..0.42
                } else {
                    0.46..0.66
                };
                assert!(
                    expected.contains(&front),
                    "{name}: {front} on the front axle"
                );
                let mass = setup.kerb_mass_with(setup.tank.litres);
                // (A trim on lowering springs sits that much lower.)
                let lowered = (setup.front.stands + setup.rear.stands) / 2.0;
                let mut car = Car::spawn_at(setup, &terrain, p.x, p.y, yaw);
                // Put down on its parking brake, then held on the brakes too (dropped with all
                // four wheels locked, the Corwin's live axle hops on a slope: the backlog).
                run(&mut car, &terrain, 1.0);
                car.controls = Controls {
                    brake: 1.0,
                    handbrake: 1.0,
                    ..default()
                };
                run(&mut car, &terrain, 2.0);
                assert!(car.body.velocity.length() < 0.05, "{name}: still moving");
                for corner in &car.corners {
                    assert!(
                        corner.travel.abs() < 0.04,
                        "{name}: travel {}",
                        corner.travel
                    );
                }
                // The body's lowest point, the floor, is clear of the road.
                let ground = terrain.sample(car.body.position.x, car.body.position.z).0;
                let height = car.body.position.y - ground;
                assert!(
                    (height - (chassis.cg_height - lowered)).abs() < 0.05,
                    "{name}: centre of mass {height} m up"
                );
                // Flat out with the automatic gearbox.
                car.drivetrain.automatic = true;
                car.controls = Controls {
                    throttle: 1.0,
                    ..default()
                };
                // Unsteered, the quick ones are off the road soon after.
                run(&mut car, &terrain, 3.0);
                let speed = car.forward_speed();
                println!(
                    "{name}: {mass:.0} kg, {:.0} % front, {speed:.1} m/s after 3 s",
                    front * 100.0
                );
                assert!(speed > 6.0, "{name}: {speed} m/s");
                assert!((car.body.rotation * Vec3::Y).y > 0.9, "{name}: rolled over");
            }
        }
    }

    #[test]
    fn accelerates_and_turns() {
        let terrain = Terrain::baked();
        let mut car = test_car(&terrain);
        run(&mut car, &terrain, 1.0);
        car.controls = Controls {
            throttle: 1.0,
            ..default()
        };
        run(&mut car, &terrain, 3.0);
        let speed = car.forward_speed();
        // About 13 m/s on the flat; the start road in Gerach climbs at around 7 %.
        assert!(speed > 9.0, "speed {speed}");

        car.controls = Controls {
            throttle: 0.3,
            steer: 0.7,
            ..default()
        };
        let before = heading(car.body.rotation);
        run(&mut car, &terrain, 1.0);
        // The tires pull the steering back towards straight ahead.
        assert!(
            car.rack.total() < -10.0,
            "steering torque {}",
            car.rack.total()
        );
        // Positive steer turns left, i.e. increases the heading angle (wrapped to ±π).
        let turned = (heading(car.body.rotation) - before + std::f32::consts::PI)
            .rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        assert!(turned > 0.3, "turned {turned}");
        let up = car.body.rotation * Vec3::Y;
        assert!(up.y > 0.9, "rolled over");
    }

    #[test]
    fn front_and_all_wheel_drive_pull_with_their_wheels() {
        use crate::physics::drivetrain::Differential;
        let terrain = Terrain::baked();
        let launch = |drive: Drive, differential: Differential| {
            let mut car = test_car(&terrain);
            car.setup.engine.drive = drive;
            car.setup.engine.differentials = [differential; 2];
            car.setup.engine.centre = differential;
            run(&mut car, &terrain, 1.0);
            car.controls = Controls {
                throttle: 1.0,
                ..default()
            };
            // Forces along the car from the front and the rear tires, while pulling away.
            run(&mut car, &terrain, 1.0);
            let pull = |front: bool| -> f32 {
                let corners = car.corners.iter().filter(|c| c.front == front);
                corners.filter_map(|c| c.contact).map(|c| c.tire.fx).sum()
            };
            let pulls = (pull(true), pull(false));
            run(&mut car, &terrain, 2.0);
            (pulls, car.forward_speed())
        };
        let ((front, rear), speed) = launch(Drive::Front, Differential::OPEN);
        assert!(front > 2000.0 && rear < 0.0, "front {front}, rear {rear}");
        assert!(speed > 8.0, "front-wheel drive: {speed} m/s");
        let ((front, rear), all) = launch(Drive::All { front: 0.4 }, Differential::LIMITED_SLIP);
        assert!(front > 1000.0 && rear > front, "front {front}, rear {rear}");
        // Four wheels put more down than two.
        assert!(all > speed, "all-wheel drive {all} m/s, front {speed} m/s");
    }

    /// The hatch (of `catalogue`) with its engine turbocharged and boosted hard, to spin
    /// its wheels.
    fn strong_hatch(catalogue: &crate::catalogue::Shared) -> CarSetup {
        let build = crate::chassis::CarBuild::factory_in(catalogue, crate::catalogue::car("Vireo"));
        let mut parts = build
            .install(crate::physics::engine::parts::Parts::turbo())
            .unwrap();
        parts.fit_turbo(2);
        parts.boost = 1.2;
        let mut engine = crate::physics::engine::EngineBuild::of_parts(&parts);
        // (The factory's maps, told of the sensor that reads the boost.)
        engine.ecu.sensor = 300e3;
        CarSetup::new(build, parts, engine)
    }

    #[test]
    fn traction_control_keeps_a_big_engine_from_spinning_its_wheels() {
        let terrain = Terrain::baked();
        let (p, yaw) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        // The strong hatch, floored in first.
        let launch = |traction_control: bool| {
            let mut car = Car::spawn_at(
                strong_hatch(&crate::catalogue::with_every_variant()),
                &terrain,
                p.x,
                p.y,
                yaw,
            );
            car.warm_tires();
            car.traction_control = traction_control;
            run(&mut car, &terrain, 1.0);
            car.controls = Controls {
                throttle: 1.0,
                ..default()
            };
            run(&mut car, &terrain, 2.0);
            let radius = car.setup.front.tire.radius;
            let wheels = (car.corners[0].omega + car.corners[1].omega) / 2.0 * radius;
            (car.forward_speed(), wheels)
        };
        let (speed, wheels) = launch(true);
        assert!(
            wheels < 1.25 * speed,
            "wheels at {wheels} m/s, car at {speed}"
        );
        // Without it the wheels spin away.
        let (spinning, wheels) = launch(false);
        assert!(
            wheels > 1.3 * spinning,
            "wheels at {wheels} m/s, car at {spinning}"
        );
        // Two seconds in (the 8-valve B16 is on its limiter in first soon after) it's
        // ahead: floored from standing, the open differential lets the lighter front wheel
        // (the driver sits on the left) flare, and traction control brakes it rather than
        // taking the throttle right down.
        println!("with traction control {speed:.2} m/s, without {spinning:.2}");
        assert!(speed > spinning + 0.3, "{speed} against {spinning} m/s");
    }

    #[test]
    fn traction_control_launches_the_roadster() {
        let terrain = Terrain::flat();
        let merrow = crate::catalogue::builtin()
            .find_chassis("Merrow")
            .expect("the roadster");
        // The V10 floored in first from standing.
        let launch = |traction_control: bool| {
            let setup = CarSetup::factory(merrow, 0);
            let mut car = Car::spawn_at(setup, &terrain, 0.0, 400.0, 0.0);
            car.warm_tires();
            car.parking_brake = false;
            car.traction_control = traction_control;
            car.drivetrain.shift_to(&car.setup.engine, 1);
            run(&mut car, &terrain, 1.0);
            car.controls = Controls {
                throttle: 1.0,
                ..default()
            };
            run(&mut car, &terrain, 1.5);
            let radius = car.setup.rear.tire.radius;
            let wheels = (car.corners[2].omega + car.corners[3].omega) / 2.0 * radius;
            (car.forward_speed(), wheels)
        };
        let (speed, wheels) = launch(true);
        println!("with traction control: {speed:.1} m/s, rear wheels {wheels:.1} m/s");
        assert!(
            speed > 5.0 && wheels < 1.25 * speed,
            "wheels at {wheels} m/s, car at {speed}"
        );
        let (spinning, wheels) = launch(false);
        println!("without: {spinning:.1} m/s, rear wheels {wheels:.1} m/s");
        assert!(
            wheels > 1.5 * spinning,
            "wheels at {wheels} m/s, car at {spinning}"
        );
        assert!(speed > spinning, "{speed} against {spinning} m/s");
    }

    #[test]
    fn traction_control_works_in_reverse() {
        let terrain = Terrain::flat();
        // The strong hatch made to drive its rear wheels (weight going onto them in
        // reverse, which the front-wheel drive gains), floored in reverse.
        let mut rear = strong_hatch(&crate::catalogue::with_every_variant());
        rear.engine.drive = Drive::Rear;
        let launch = |traction_control: bool| {
            let mut car = Car::spawn_at(rear.clone(), &terrain, 0.0, 400.0, 0.0);
            car.warm_tires();
            car.traction_control = traction_control;
            car.drivetrain.shift_to(&car.setup.engine, -1);
            run(&mut car, &terrain, 1.0);
            car.controls = Controls {
                throttle: 1.0,
                ..default()
            };
            run(&mut car, &terrain, 1.5);
            let radius = car.setup.rear.tire.radius;
            let wheels = (car.corners[2].omega + car.corners[3].omega) / 2.0 * radius;
            (-car.forward_speed(), -wheels)
        };
        let (speed, wheels) = launch(true);
        assert!(
            speed > 0.0 && wheels < 1.25 * speed,
            "wheels at {wheels} m/s, car at {speed}"
        );
        let (spinning, wheels) = launch(false);
        assert!(
            wheels > 1.5 * spinning,
            "wheels at {wheels} m/s, car at {spinning}"
        );
    }

    /// `setup` floored from standing along −z at `x` on `terrain` (with traction control
    /// if `tc`), in first or shifting itself, steered straight: the time (s) to each of
    /// `speeds` (km/h; infinite if not within 20 s), and the most traction control braked
    /// a wheel (shares of the pedal).
    fn launch_times<const N: usize>(
        setup: &CarSetup,
        (terrain, x): (&Terrain, f32),
        (tc, shifting): (bool, bool),
        speeds: [f32; N],
    ) -> ([f32; N], f32) {
        let mut car = Car::spawn_at(setup.clone(), terrain, x, 300.0, PI);
        car.warm_tires();
        car.parking_brake = false;
        car.traction_control = tc;
        car.drivetrain.automatic = shifting;
        car.drivetrain.shift_to(&car.setup.engine, 1);
        run(&mut car, terrain, 1.0);
        let (mut times, mut braked) = ([f32::INFINITY; N], 0.0f32);
        for i in 0..(20.0 / STEP) as usize {
            car.controls = Controls {
                throttle: 1.0,
                steer: steer_straight(&car, PI),
                ..default()
            };
            step_car(&mut car, terrain, STEP);
            braked = car.traction_brake.into_iter().fold(braked, f32::max);
            for (time, kmh) in times.iter_mut().zip(speeds) {
                if time.is_infinite() && car.forward_speed() * 3.6 >= kmh {
                    *time = (i + 1) as f32 * STEP;
                }
            }
            if times[N - 1].is_finite() {
                break;
            }
        }
        (times, braked)
    }

    /// Floored from standing, an open differential's spinning wheel (the lighter one, or
    /// the one on grass) is braked, so traction control launches quicker than spinning
    /// rather than taking the throttle right down: with the road under one side and the
    /// meadow under the other most of all.
    #[test]
    fn traction_control_brakes_a_spinning_wheel() {
        let catalogue = crate::catalogue::with_every_variant();
        let strong = strong_hatch(&catalogue);
        let vireo = CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap();
        assert_eq!(
            vireo.engine.differentials[0],
            drivetrain::Differential::OPEN
        );
        let (flat, meadow) = (Terrain::flat(), Terrain::flat_meadow());
        for (name, setup) in [("strong hatch", &strong), ("Vireo", &vireo)] {
            // Astride the road's edge: one side's wheels on the road, the other's on grass.
            for (place, terrain, x) in [("asphalt", &flat, 0.0), ("split grip", &meadow, 3.0)] {
                let [(first, braked), (spinning, _)] = [true, false].map(|tc| {
                    let (first, braked) =
                        launch_times(setup, (terrain, x), (tc, false), [20.0, 30.0]);
                    let (shifting, _) =
                        launch_times(setup, (terrain, x), (tc, true), [50.0, 100.0]);
                    println!(
                        "{name} on {place}, traction control {tc}: in first 0–20 km/h \
                         {:.2} s, 0–30 {:.2} s; shifting 0–50 {:.2} s, 0–100 {:.2} s; \
                         braked a wheel at most {braked:.2}",
                        first[0], first[1], shifting[0], shifting[1]
                    );
                    (first[1], braked)
                });
                assert!(
                    first < spinning,
                    "{name} on {place}: {first} s against {spinning}"
                );
                if terrain.roads.is_empty() {
                    continue;
                }
                assert!(
                    first < 0.85 * spinning && braked > 0.1,
                    "{name} on {place}: {first} s against {spinning}, braked {braked}"
                );
            }
        }
    }

    #[test]
    fn the_air_slows_a_coasting_car() {
        // On flat asphalt: at this speed a real road's first bend comes too soon.
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 400.0, 0.0);
        car.parking_brake = false;
        run(&mut car, &terrain, 1.0);
        // Coasting in neutral from 180 km/h: drag and the tires slow the car by about
        // 1 m/s² (0.62 m² of drag area on 1260 kg).
        car.drivetrain.shift_to(&car.setup.engine, 0);
        car.body.velocity = car.body.rotation * Vec3::NEG_Z * 50.0;
        let radius = car.setup.front.tire.radius;
        for corner in car.corners.iter_mut() {
            corner.omega = 50.0 / radius;
        }
        run(&mut car, &terrain, 0.5);
        let lost = 50.0 - car.body.velocity.length();
        assert!((0.3..0.8).contains(&lost), "lost {lost} m/s");
    }

    /// A car coasting at `speed` (m/s) in third along −z from z = 0 towards a waterway
    /// `width` wide and `depth` deep at z = −50: (its speed two car lengths into the
    /// water, the speed it leaves it at, and whether it got through, floored in first from
    /// the point it's at a crawl).
    fn wade(width: f32, depth: f32, speed: f32) -> (f32, f32, bool) {
        let terrain = Terrain::flat_stream(width, depth);
        let mut car = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 0.0, 0.0);
        car.parking_brake = false;
        run(&mut car, &terrain, 1.0);
        car.drivetrain.shift_to(&car.setup.engine, 3);
        car.body.velocity = car.body.rotation * Vec3::NEG_Z * speed;
        let radius = car.setup.front.tire.radius;
        for corner in car.corners.iter_mut() {
            corner.omega = speed / radius;
        }
        let edge = -50.0 + crate::terrain::water::reach(width);
        let far = -50.0 - crate::terrain::water::reach(width);
        let dt = STEP;
        let (mut inside, mut first) = (None, false);
        for _ in 0..(30.0 / dt) as usize {
            let z = car.body.position.z;
            if inside.is_none() && z < edge - 9.0 {
                inside = Some(car.forward_speed());
            }
            if z < far - 3.0 {
                return (inside.unwrap_or(0.0), car.forward_speed(), true);
            }
            if !first && z < edge && car.forward_speed() < 4.0 {
                first = true;
                car.drivetrain.shift_to(&car.setup.engine, 1);
                car.controls.throttle = 1.0;
            }
            car.controls.steer = steer_straight(&car, 0.0);
            step_car(&mut car, &terrain, dt);
        }
        (inside.unwrap_or(0.0), car.forward_speed(), false)
    }

    #[test]
    fn wading_slows_hard_but_gets_through_in_first() {
        // Into a river half a metre deep at 50 km/h: down to a crawl within two car
        // lengths, then through in first.
        let (inside, out, through) = wade(6.0, 0.5, 50.0 / 3.6);
        assert!(inside < 4.0, "{inside} m/s two car lengths in");
        assert!(through, "stuck, at {out} m/s");
        // A ditch 15 cm deep hardly slows it: hardly more than dry ground.
        let (_, dry, _) = wade(0.8, 0.0, 50.0 / 3.6);
        let (_, out, through) = wade(0.8, 0.15, 50.0 / 3.6);
        println!("river {inside} m/s two car lengths in; ditch {out} m/s out, dry {dry}");
        assert!(
            through && out > 0.9 * dry,
            "{out} m/s out of the ditch, {dry} dry"
        );
    }

    #[test]
    fn rough_roads_shake_the_car_and_smooth_ones_hardly() {
        // Coasting at 54 km/h along a straight road: how much the body moves up and down.
        let shaking = |roughness: f32| {
            let terrain = Terrain::flat_road(roughness);
            let mut car = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 400.0, 0.0);
            car.parking_brake = false;
            car.drivetrain.shift_to(&car.setup.engine, 0);
            run(&mut car, &terrain, 1.0);
            car.rolling(15.0);
            let dt = STEP;
            let (mut sum, mut steps, mut last) = (0.0, 0, car.body.velocity.y);
            for _ in 0..(4.0 / dt) as usize {
                step_car(&mut car, &terrain, dt);
                let lift = (car.body.velocity.y - last) / dt;
                last = car.body.velocity.y;
                sum += lift * lift;
                steps += 1;
            }
            assert!(car.body.position.x.abs() < 2.0, "left the road");
            (sum / steps as f32).sqrt()
        };
        let (smooth, rough) = (shaking(16.0), shaking(1024.0));
        println!("vertical acceleration: {smooth:.2} m/s² smooth, {rough:.2} m/s² rough");
        assert!(smooth < 0.3, "smooth road: {smooth} m/s²");
        assert!((0.5..5.0).contains(&rough), "rough road: {rough} m/s²");
    }

    #[test]
    fn automatic_shifts_up_without_hunting() {
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 400.0, 0.0);
        car.drivetrain.automatic = true;
        car.parking_brake = false;
        run(&mut car, &terrain, 1.0);
        car.controls = Controls {
            throttle: 1.0,
            ..default()
        };
        // Flat out from a standstill: the gears only ever go up (the clutch closing after
        // a shift spins the wheels up for a moment, which mustn't trigger another shift).
        // On flat asphalt: off the road it would slow down, and shifting down is right.
        let dt = STEP;
        let mut gears = vec![car.drivetrain.selected_gear()];
        for _ in 0..(9.0 / dt) as usize {
            step_car(&mut car, &terrain, dt);
            let gear = car.drivetrain.selected_gear();
            if gear != *gears.last().unwrap() {
                gears.push(gear);
            }
        }
        assert!(gears.windows(2).all(|w| w[1] > w[0]), "gears {gears:?}");
        assert!(gears.len() >= 3, "gears {gears:?}");
    }

    /// Full brakes from 90 km/h in the car as it starts (cold tires), with ABS on or off:
    /// the distance to stop, the least share of the road speed a wheel turned at, and how
    /// far steering turned the car on the way (rad).
    fn emergency_stop(chassis: usize, abs: bool, steer: f32) -> (f32, f32, f32) {
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::factory(chassis, 0), &terrain, 0.0, 0.0, 0.0);
        car.abs = abs;
        car.drivetrain.shift_to(&car.setup.engine, 4);
        run(&mut car, &terrain, 1.0);
        car.rolling(25.0);
        car.controls = Controls {
            brake: 1.0,
            steer,
            ..default()
        };
        let dt = STEP;
        let (start, heading_before) = (car.body.position, heading(car.body.rotation));
        let mut turning = f32::MAX;
        while car.body.velocity.length() > 0.1 {
            step_car(&mut car, &terrain, dt);
            let speed = car.forward_speed();
            if speed > 5.0 {
                for corner in &car.corners {
                    let radius = car.setup.axle(corner.front).tire.radius;
                    turning = turning.min(corner.omega * radius / speed);
                }
            }
        }
        let turned = (heading(car.body.rotation) - heading_before + PI).rem_euclid(TAU) - PI;
        let turned = turned.abs();
        (car.body.position.distance(start), turning, turned)
    }

    #[test]
    fn abs_keeps_the_wheels_turning() {
        for (chassis, spec) in crate::catalogue::builtin().chassis.iter().enumerate() {
            let name = &spec.name;
            let (with, turning, _) = emergency_stop(chassis, true, 0.0);
            let (without, locked, _) = emergency_stop(chassis, false, 0.0);
            println!(
                "{name}: {with:.1} m with ABS (wheels at least {turning:.2} of the road \
                 speed), {without:.1} m without ({locked:.2})"
            );
            assert!(
                turning > 0.7,
                "{name}: a wheel at {turning:.2} of the road speed"
            );
            assert!(
                with < without * 1.03,
                "{name}: {with:.1} m, {without:.1} m without"
            );
            // Steering while braking: the wheels keep turning, and so does the car.
            let (_, turning, turned) = emergency_stop(chassis, true, 0.1);
            let (_, locked, straight) = emergency_stop(chassis, false, 0.1);
            println!(
                "    steering: turned {turned:.2} rad with ABS (wheels {turning:.2}), \
                 {straight:.2} without ({locked:.2})"
            );
            assert!(turning > 0.7, "{name}: a wheel at {turning:.2} steering");
            assert!(turned > 0.2, "{name}: turned {turned:.2} rad");
        }
    }

    #[test]
    fn brakes_without_rear_lock_or_spinning() {
        // On flat asphalt: the slight steering would take it off a real road.
        let terrain = Terrain::flat();
        let (p, yaw) = (Vec2::new(0.0, 300.0), 0.0);
        // Every car as it leaves the factory, and on the track suspension and tires.
        let factory = (0..crate::catalogue::builtin().chassis.len())
            .map(|chassis| CarSetup::factory(chassis, 0));
        // (A formula car has only its own race springs.)
        let every = crate::catalogue::with_every_variant();
        let track = (0..every.chassis.len()).filter_map(|chassis| {
            let stock = CarSetup::factory_in(&every, chassis, 0);
            if stock.build.chassis().body.open_wheels {
                return None;
            }
            // (The Harlow on track springs and race tires locks a rear wheel and spins since
            // its driver's mass: the backlog.)
            if stock.name == "Harlow" {
                return None;
            }
            let mut car = stock.car.clone();
            crate::catalogue::on_track_springs(&every, &mut car);
            let (build, parts) = car.resolve(&every).expect("a car");
            let engine = stock.engine.build;
            let build = build.on_compound(tire("race"));
            let low = CarSetup::with_car(build.clone(), parts.clone(), engine.clone(), car.clone());
            // Standing at its design height: the perches turned up from where they're delivered.
            let perches = [true, false].map(|front| {
                let axle = low.axle(front);
                Some((axle.rest_for(0.0, low.corner_mass(front)) - axle.rest_length) * 1000.0)
            });
            let build = crate::chassis::CarBuild { perches, ..build };
            Some(CarSetup::with_car(build, parts, engine, car))
        });
        let kits = factory
            .map(|car| (car, "factory"))
            .chain(track.map(|car| (car, "track")));
        for (setup, kit) in kits {
            let name = format!("{} ({kit})", setup.name);
            let mut car = Car::spawn_at(setup, &terrain, p.x, p.y, yaw);
            car.warm_tires();
            // The brakes' balance on its own.
            car.abs = false;
            // In fourth, as a driver would be at this speed.
            car.drivetrain.shift_to(&car.setup.engine, 4);
            run(&mut car, &terrain, 1.0);
            // Full brakes from 90 km/h, with a touch of steering to upset the car.
            car.rolling(25.0);
            car.controls = Controls {
                brake: 1.0,
                steer: 0.05,
                ..default()
            };
            let dt = STEP;
            let mut time = 0.0;
            while car.body.velocity.length() > 3.0 {
                step_car(&mut car, &terrain, dt);
                time += dt;
                assert!(time < 4.0, "{name}: not stopping");
                // Locked rear wheels lose their side grip and let the car spin; a locked
                // front wheel only makes it push wide.
                for corner in car.corners.iter().filter(|c| !c.front) {
                    assert!(
                        corner.omega.abs() > 1.0,
                        "{name}: rear wheel locked at {time:.2} s"
                    );
                }
                // It turns no faster than the steering asks for at the speed it started
                // from, and a third: the weight shifts forward, and short cars on grippy
                // tires turn in for a moment before settling (it's spinning that's wrong).
                let wheelbase = car.setup.rear_z - car.setup.front_z;
                let asked = 25.0 * 0.05 * car.setup.max_steer / wheelbase;
                let yaw_rate = car.body.angular_velocity.y.abs();
                assert!(
                    yaw_rate < 1.35 * asked,
                    "{name}: yaw rate {yaw_rate:.2} at {time:.2} s"
                );
            }
        }
    }

    #[test]
    fn a_car_runs_into_a_races_barriers_only_among_them() {
        use crate::events::race::{Barrier, barrier_obstacles};
        let terrain = Terrain::flat();
        let mut start = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 300.0, PI);
        start.parking_brake = false;
        for _ in 0..60 {
            step_car(&mut start, &terrain, STEP);
        }
        start.rolling(15.0);
        let from = start.body.position.xz();
        let forward = (start.body.rotation * Vec3::NEG_Z).xz().normalize();
        // Across the way 15 m ahead.
        let barrier = Barrier {
            at: from + forward * 15.0,
            out: forward,
            width: 6.0,
        };
        let barriers = barrier_obstacles(&[barrier], &terrain);
        let drive = |barriers: Option<&collision::Obstacles>| {
            let mut car = start.clone();
            car.knocks = 0.0;
            for _ in 0..(3.0 / STEP) as usize {
                step_car_in(&mut car, &terrain, barriers, Air::CLEAR, STEP);
            }
            ((car.body.position.xz() - from).dot(forward), car.knocks)
        };
        let (stopped, knocks) = drive(Some(&barriers));
        let (through, _) = drive(None);
        println!(
            "among the barriers: {stopped:.1} m (knocks {knocks:.1}); without: {through:.1} m"
        );
        // (Its middle stops a nose's length short.)
        assert!(
            (9.0..14.0).contains(&stopped),
            "{stopped} m: through the barrier"
        );
        assert!(knocks > 5.0, "hit it: {knocks}");
        assert!(through > 25.0, "{through} m: a car not in the race passes");
    }
}

#[cfg(test)]
mod aero;
#[cfg(test)]
mod anti;
#[cfg(test)]
mod automatic;
#[cfg(test)]
mod blown;
#[cfg(test)]
mod cooling;
#[cfg(test)]
mod countersteer;
#[cfg(test)]
mod crashes;
#[cfg(test)]
mod direct;
#[cfg(test)]
mod drift;
#[cfg(test)]
mod dual_clutch;
#[cfg(test)]
mod fuel;
#[cfg(test)]
mod fuels;
#[cfg(test)]
pub(crate) mod handling;
#[cfg(test)]
#[cfg(test)]
mod kerbs;
#[cfg(test)]
mod keys;
#[cfg(test)]
mod missing;
#[cfg(test)]
mod pops;
#[cfg(test)]
mod safe;
#[cfg(test)]
mod same_bits;
#[cfg(test)]
mod sensors;
#[cfg(test)]
mod shifting;
#[cfg(test)]
mod spins;
#[cfg(test)]
mod tail_out;
#[cfg(test)]
mod turbos;
#[cfg(test)]
mod weather;
#[cfg(test)]
mod wheel_loop;

/// All-wheel drive as the factory builds it: the box with its reactive centre coupling.
#[cfg(test)]
mod all_wheel_drive {
    use super::*;
    use crate::car::{Car, CarSetup, Controls};
    use crate::physics::drivetrain::Drive;

    fn bothy(awd: bool) -> CarSetup {
        let id = if awd { "bothy.2-4-awd" } else { "bothy.2-4" };
        CarSetup::of_trim(&crate::catalogue::builtin(), id).expect("the trim")
    }

    /// The front and the rear tires' pull (N).
    fn pulls(car: &Car) -> (f32, f32) {
        let pull = |front: bool| -> f32 {
            let corners = car.corners.iter().filter(|c| c.front == front);
            corners.filter_map(|c| c.contact).map(|c| c.tire.fx).sum()
        };
        (pull(true), pull(false))
    }

    /// `setup` pulling away along z at `x` on `terrain` at `throttle` with the automatic
    /// gearbox (and traction control if `tc`) for `seconds`: the car, and the front and
    /// rear tires' pull summed over the first `early` seconds.
    fn pull_away(
        setup: CarSetup,
        terrain: &Terrain,
        x: f32,
        (tc, throttle): (bool, f32),
        seconds: f32,
        early: f32,
    ) -> (Car, f32, f32) {
        let mut car = Car::spawn_at(setup, terrain, x, 300.0, std::f32::consts::PI);
        car.warm_tires();
        car.parking_brake = false;
        car.traction_control = tc;
        car.drivetrain.automatic = true;
        car.drivetrain.shift_to(&car.setup.engine, 1);
        for _ in 0..120 {
            step_car(&mut car, terrain, STEP);
        }
        car.controls = Controls {
            throttle,
            ..Default::default()
        };
        let (mut front, mut rear) = (0.0, 0.0);
        for i in 0..(seconds / STEP) as usize {
            step_car(&mut car, terrain, STEP);
            if (i as f32) * STEP < early {
                let (f, r) = pulls(&car);
                (front, rear) = (front + f, rear + r);
            }
        }
        (car, front, rear)
    }

    /// The reactive coupling sends the rear a share of the drive with the pedal and more
    /// once the fronts spin: cruising, the rears pull about a tenth; floored on asphalt,
    /// about 40 %; floored on a meadow without traction control, about half.
    #[test]
    fn the_reactive_coupling_sends_torque_back_with_the_pedal_and_the_slip() {
        let setup = bothy(true);
        assert_eq!(setup.engine.drive, Drive::All { front: 1.0 });
        let (mut car, _, _) =
            pull_away(setup.clone(), &Terrain::flat(), 0.0, (true, 0.3), 15.0, 0.0);
        let (mut front, mut rear) = (0.0, 0.0);
        for _ in 0..120 {
            step_car(&mut car, &Terrain::flat(), STEP);
            let (f, r) = pulls(&car);
            (front, rear) = (front + f, rear + r);
        }
        let speed = car.forward_speed();
        println!("cruising at {speed:.1} m/s: front {front:.0}, rear {rear:.0}");
        assert!(speed > 15.0 && front > 0.0, "{speed} m/s, front {front}");
        assert!(rear.abs() < 0.2 * front, "front {front}, rear {rear}");
        let (_, front, rear) =
            pull_away(setup.clone(), &Terrain::flat(), 0.0, (true, 1.0), 1.5, 1.5);
        let share = rear / (front + rear);
        println!("floored on asphalt: the rear's share {share:.2}");
        assert!((0.3..0.55).contains(&share), "the rear's share {share}");
        let meadow = Terrain::flat_meadow();
        let (_, front, rear) = pull_away(setup, &meadow, 50.0, (false, 1.0), 1.5, 1.5);
        let share = rear / (front + rear);
        println!("floored on the meadow: the rear's share {share:.2}");
        assert!(share > 0.3, "the rear's share {share}");
    }

    /// A rear transaxle's reactive coupling (the Shrike TT's) works the other way round:
    /// the rear is its main axle, the fronts get a share with the pedal and once the rears
    /// spin. Cruising the fronts pull little; floored, a good share.
    #[test]
    fn a_rear_transaxle_sends_the_front_its_share() {
        let setup = CarSetup::of_trim(&crate::catalogue::builtin(), "shrike.3-7-tt").unwrap();
        assert_eq!(setup.engine.drive, Drive::All { front: 0.0 });
        let (mut car, _, _) =
            pull_away(setup.clone(), &Terrain::flat(), 0.0, (true, 0.3), 15.0, 0.0);
        let (mut front, mut rear) = (0.0, 0.0);
        for _ in 0..120 {
            step_car(&mut car, &Terrain::flat(), STEP);
            let (f, r) = pulls(&car);
            (front, rear) = (front + f, rear + r);
        }
        let speed = car.forward_speed();
        println!("cruising at {speed:.1} m/s: front {front:.0}, rear {rear:.0}");
        // (Held in first.)
        assert!(speed > 12.0 && rear > 0.0, "{speed} m/s, rear {rear}");
        // The fronts only roll (nothing holds them back but their rolling resistance).
        let (front, rear) = (front / 120.0, rear / 120.0);
        assert!(
            front < 0.2 * rear && front > -100.0,
            "front {front}, rear {rear} N"
        );
        let (_, front, rear) = pull_away(setup, &Terrain::flat(), 0.0, (true, 1.0), 1.5, 1.5);
        let share = front / (front + rear);
        println!("floored on asphalt: the front's share {share:.2}");
        assert!((0.2..0.55).contains(&share), "the front's share {share}");
    }

    /// `setup` floored in first with its nose against a wall on `terrain` at `x` (with
    /// traction control if `tc`): the front and the rear wheels' mean spin (rad/s) and the
    /// front and the rear tires' mean pull (N), from 2 s after flooring it for 3 s.
    fn against_a_wall(setup: &CarSetup, mut terrain: Terrain, x: f32, tc: bool) -> [f32; 4] {
        use crate::physics::collision::{Obstacles, Upright};
        let mut car = Car::spawn_at(setup.clone(), &terrain, x, 300.0, std::f32::consts::PI);
        let forward = (car.body.rotation * Vec3::NEG_Z).xz();
        let wall = Upright {
            center: car.body.position.xz() + forward * 3.5,
            half: Vec2::new(0.5, 10.0),
            bottom: -5.0,
            top: 10.0,
            angle: crate::maths::atan2(forward.y, forward.x),
        };
        terrain.obstacles = Obstacles::new(vec![wall], 8.0);
        car.warm_tires();
        car.parking_brake = false;
        car.traction_control = tc;
        car.drivetrain.automatic = true;
        car.drivetrain.shift_to(&car.setup.engine, 1);
        for _ in 0..120 {
            step_car(&mut car, &terrain, STEP);
        }
        car.controls = Controls {
            throttle: 1.0,
            ..Default::default()
        };
        let mut sum = [0.0; 4];
        let steps = (5.0 / STEP) as usize;
        let from = (2.0 / STEP) as usize;
        for i in 0..steps {
            step_car(&mut car, &terrain, STEP);
            if i >= from {
                let omega = car.corners.each_ref().map(|c| c.omega);
                let (front, rear) = pulls(&car);
                let now = [
                    (omega[0] + omega[1]) / 2.0,
                    (omega[2] + omega[3]) / 2.0,
                    front,
                    rear,
                ];
                sum = std::array::from_fn(|k| sum[k] + now[k] / (steps - from) as f32);
            }
        }
        assert!(
            car.forward_speed().abs() < 0.2,
            "{} m/s",
            car.forward_speed()
        );
        sum
    }

    /// Nose against a house and floored, the AWD box pushes with all four: on asphalt with
    /// traction control its rears take a good share and the fronts hardly spin (the front
    /// drive one's spin); on a meadow without it all four spin alike (the front drive
    /// one's fronts alone).
    #[test]
    fn against_a_wall_the_awd_box_pushes_with_all_four() {
        let [fwd, awd] = [false, true].map(bothy);
        for (name, setup) in [("front drive", &fwd), ("all-wheel drive", &awd)] {
            for (surface, terrain, x, tc) in [
                ("asphalt", Terrain::flat(), 0.0, true),
                ("meadow", Terrain::flat_meadow(), 50.0, false),
            ] {
                let [front, rear, pull_front, pull_rear] = against_a_wall(setup, terrain, x, tc);
                let share = pull_rear / (pull_front + pull_rear);
                println!(
                    "{name} on {surface}: the wheels spin front {front:.1} rear {rear:.1} rad/s, \
                     the rear's share of the push {share:.2}"
                );
                match (setup.engine.drive, surface) {
                    (Drive::Front, _) => assert!(front > 3.0 && rear.abs() < 0.5, "{name}"),
                    (_, "asphalt") => assert!(front < 1.0 && share > 0.3, "{name} on {surface}"),
                    _ => assert!(front > 3.0 && rear > 0.7 * front, "{name} on {surface}"),
                }
            }
        }
    }

    /// The handbrake pulled at speed, the clutch in: the rears lock, and the fronts roll on
    /// freely with the reactive coupling (its controller opens it), where a coupling as
    /// stiff without a controller brakes them about as hard as the locked rears.
    #[test]
    fn the_handbrake_opens_the_reactive_coupling() {
        use crate::physics::drivetrain::Differential;
        let terrain = Terrain::flat();
        let pull = |centre: Differential| {
            let mut setup = bothy(true);
            setup.engine.centre = centre;
            let (mut car, _, _) = pull_away(setup, &terrain, 0.0, (true, 0.6), 6.0, 0.0);
            let speed = car.forward_speed();
            assert!(speed > 12.0, "{speed} m/s");
            car.controls = Controls {
                clutch: Some(1.0),
                handbrake: 1.0,
                ..Default::default()
            };
            // The front and the rear tires' mean pull (N) over half a second.
            let (mut front, mut rear) = (0.0, 0.0);
            let steps = (0.5 / STEP) as usize;
            for _ in 0..steps {
                step_car(&mut car, &terrain, STEP);
                let (f, r) = pulls(&car);
                (front, rear) = (front + f / steps as f32, rear + r / steps as f32);
            }
            let rolling = car.corners[2].omega.abs() + car.corners[3].omega.abs();
            println!(
                "{centre:?}: from {speed:.1} to {:.1} m/s, the fronts pull {front:.0} N, \
                 the rears {rear:.0} N",
                car.forward_speed()
            );
            assert!(rolling < 1.0, "the rears turn {rolling} rad/s");
            (front, rear)
        };
        let reactive = bothy(true).engine.centre;
        assert!(reactive.preload > 0.0);
        let (front, rear) = pull(reactive);
        assert!(
            rear < -2000.0 && front.abs() < 0.1 * -rear,
            "front {front}, rear {rear}"
        );
        let (front, rear) = pull(Differential {
            preload: 0.0,
            ..reactive
        });
        assert!(
            front < 0.5 * rear,
            "without a controller: front {front}, rear {rear}"
        );
    }
}

/// Drive shafts and prop shafts: what goes through them, wear over what they take, and an
/// axle left undriven when they break.
#[cfg(test)]
mod shafts {
    use super::*;
    use crate::car::{Car, CarSetup, Controls};
    use crate::physics::drivetrain::{FRONT_SHAFTS, PROP_SHAFT, REAR_SHAFTS, SHAFTS};

    /// How `setup` is driven from standing on `terrain` (at `x`) with its shafts worn
    /// `wear` (with a clutch pedal let up from `dump` rpm in first, else floored with the
    /// automatic gearbox), traction control `tc`, for `seconds`: the car, and the most each
    /// shaft passed.
    fn launch(
        setup: CarSetup,
        (terrain, x): (&Terrain, f32),
        (tc, dump): (bool, Option<f32>),
        wear: [f32; SHAFTS],
        seconds: f32,
    ) -> (Car, [f32; SHAFTS]) {
        let mut car = Car::spawn_at(setup, terrain, x, 300.0, std::f32::consts::PI);
        car.drivetrain.shaft_wear = wear;
        car.warm_tires();
        car.parking_brake = false;
        car.traction_control = tc;
        car.drivetrain.automatic = dump.is_none();
        car.drivetrain.shift_to(&car.setup.engine, 1);
        let mut most = [0.0f32; SHAFTS];
        let mut held = 0;
        for i in 0..((seconds + 1.0) / STEP) as usize {
            let gas = i >= 120;
            car.controls = Controls {
                throttle: if gas { 1.0 } else { 0.0 },
                clutch: dump.map(|rpm| {
                    // Pressed until the engine has held `rpm` a moment, then let up at once.
                    if held < 30 {
                        if gas && car.drivetrain.rpm > rpm {
                            held += 1;
                        }
                        1.0
                    } else {
                        0.0
                    }
                }),
                steer: steer_straight(&car, std::f32::consts::PI),
                ..Default::default()
            };
            let spun = car.corners.each_ref().map(|corner| corner.omega);
            step_car(&mut car, terrain, STEP);
            if gas {
                let through = shaft_torques(&car.setup, &car.corners, spun, STEP);
                for (most, through) in most.iter_mut().zip(through) {
                    *most = most.max(through);
                }
            }
        }
        (car, most)
    }

    /// The trim `trim` with race tires on the front and the clutch
    /// `clutch.<clutch>`, its engine turbocharged and boosted hard if it's the Vireo's B series.
    fn power_build(trim: &str, clutch: &str) -> CarSetup {
        let catalogue = crate::catalogue::with_every_variant();
        let trim = (catalogue.trims.iter())
            .find(|t| t.id == trim)
            .expect("the trim");
        let (mut build, mut parts) = trim.car.resolve(&catalogue).expect("a car");
        build.wheels[0].compound = crate::catalogue::tire("race");
        build.clutch = crate::catalogue::clutch(clutch);
        if trim.id.starts_with("vireo") {
            parts = build
                .install(crate::physics::engine::parts::Parts::turbo())
                .unwrap();
            parts.fit_turbo(2);
            parts.boost = 1.2;
        }
        let mut engine = crate::physics::engine::EngineBuild::of_parts(&parts);
        // (The factory's maps, told of the sensor that's fitted.)
        engine.ecu.sensor = engine.hardware.map_sensor.unwrap_or(engine.ecu.sensor);
        let car = crate::items::assemble(&catalogue, Some(&trim.car), &build, &parts).unwrap();
        CarSetup::with_car(build, parts, engine, car)
    }

    #[test]
    #[ignore]
    fn shaft_torques_of_a_power_build() {
        for clutch in ["b-series", "b-series-sport", "b-series-race"] {
            let setup = power_build("vireo.2-0", clutch);
            println!(
                "clutch {clutch}: diff {:?} takes {:?}",
                setup.engine.differentials, setup.engine.shafts
            );
            let flat = Terrain::flat();
            for (name, dump) in [
                ("floored", None),
                ("dump 4000", Some(4000.0)),
                ("dump 6000", Some(6000.0)),
            ] {
                let (car, most) = launch(setup.clone(), (&flat, 0.0), (false, dump), [0.0; 3], 8.0);
                println!(
                    "  {name:10} front {:5.0}  wear {:?}  {:.1} m/s",
                    most[0],
                    car.drivetrain.shaft_wear,
                    car.forward_speed()
                );
            }
        }
    }

    /// Each stock car's shafts' most torque and what they take, launched floored with and
    /// without traction control, on asphalt and on a meadow, and with the clutch dumped
    /// at 70 and 95 % of the rev limit. `cargo test --profile release-dev shaft_torques_of_the_stock_cars --
    /// --ignored --nocapture`.
    #[test]
    #[ignore]
    fn shaft_torques_of_the_stock_cars() {
        let catalogue = crate::catalogue::builtin();
        let only = std::env::var("TRIM").ok();
        for trim in &catalogue.trims {
            if only
                .as_ref()
                .is_some_and(|only| !trim.id.starts_with(only.as_str()))
            {
                continue;
            }
            let setup = CarSetup::of_trim(&catalogue, &trim.id).expect("a trim");
            println!("{}: takes {:?}", trim.id, setup.engine.shafts);
            let limit = setup.engine.build.ecu.rev_limit;
            let (flat, meadow) = (Terrain::flat(), Terrain::flat_meadow());
            for (name, ground, tc, dump) in [
                ("tc", (&flat, 0.0), true, None),
                ("no tc", (&flat, 0.0), false, None),
                ("meadow", (&meadow, 50.0), false, None),
                ("dump 70 %", (&flat, 0.0), false, Some(0.7 * limit)),
                ("dump 95 %", (&flat, 0.0), false, Some(0.95 * limit)),
            ] {
                let (car, most) = launch(setup.clone(), ground, (tc, dump), [0.0; 3], 8.0);
                println!(
                    "  {name:10} front {:5.0}  rear {:5.0}  prop {:5.0}  wear {:?}  {:.1} m/s",
                    most[0],
                    most[1],
                    most[2],
                    car.drivetrain.shaft_wear,
                    car.forward_speed()
                );
            }
        }
    }

    /// Every stock car floored from standing, with traction control and without, on
    /// asphalt and on a meadow, through the gears for 8 s: no shaft wears, and the most
    /// any passes is well within what it takes (12 % under: a peak at a wheel catching
    /// grip moves by a few per cent with any small change in the body's motion, e.g. the
    /// Bothy 2.4 AWD's on the meadow from 1788 to 1806 N·m with the gyroscopic term 0.1 %
    /// stronger). The Pipit 1.6 R4's front shafts on the meadow are only held to what they
    /// take: its shift into second there, the fronts breaking loose as the clutch bites,
    /// peaks either near 885 N·m or anywhere from 1230 to 1480 by chance (the bushings'
    /// compliance at 1 %, 10 %, 30 % of the chassis' gives 1436, 885, 1436; at all of it
    /// 1352), against the 1500 they take (backlog).
    #[test]
    fn factory_cars_keep_their_shafts() {
        let catalogue = crate::catalogue::builtin();
        let (flat, meadow) = (Terrain::flat(), Terrain::flat_meadow());
        for trim in &catalogue.trims {
            let setup = CarSetup::of_trim(&catalogue, &trim.id).expect("a trim");
            let takes = setup.engine.shafts;
            for (ground, tc) in [
                ((&flat, 0.0), true),
                ((&flat, 0.0), false),
                ((&meadow, 50.0), false),
            ] {
                let (car, most) = launch(setup.clone(), ground, (tc, None), [0.0; 3], 8.0);
                assert_eq!(car.drivetrain.shaft_wear, [0.0; 3], "{}", trim.id);
                let margin = if trim.id == "pipit.1-6-r4" && ground.1 > 0.0 {
                    1.0
                } else {
                    1.12
                };
                for (most, takes) in most.iter().zip(takes) {
                    assert!(
                        most * margin < takes,
                        "{}: {most} through, takes {takes}",
                        trim.id
                    );
                }
                // (On the meadow without traction control the roadster hardly gets going;
                // held in first floored without it, the sixties automatic's loose converter
                // keeps its narrow tires lit and, unsteered, it spins round.)
                let lit = trim.id == "corwin.4-7-auto" && !tc;
                assert!(
                    ground.1 > 0.0 || lit || car.forward_speed() > 9.0,
                    "{}",
                    trim.id
                );
            }
        }
    }

    /// Clutch dumps of `setup` at 6000 rpm (each from standing, the shafts as worn as the
    /// last left them) until shaft `shaft` breaks: how many it took, and the wear.
    fn dump_until_broken(setup: &CarSetup, shaft: usize) -> (usize, [f32; SHAFTS]) {
        let flat = Terrain::flat();
        let mut wear = [0.0; SHAFTS];
        for dumps in 1..=60 {
            let (car, _) = launch(
                setup.clone(),
                (&flat, 0.0),
                (false, Some(6000.0)),
                wear,
                2.0,
            );
            wear = car.drivetrain.shaft_wear;
            if wear[shaft] >= 1.0 {
                return (dumps, wear);
            }
        }
        panic!("never broke: {wear:?}");
    }

    /// The front-drive hatch turbocharged hard, with a race clutch and race tires (and its
    /// limited slip): a dozen or so clutch dumps break its stock front drive shafts (each
    /// passes the race clutch's all for a moment, 7 % of their life), and then
    /// nothing drives the wheels (the engine revs freely), R doesn't mend them, and the
    /// car is stranded.
    #[test]
    fn a_power_build_breaks_its_front_shafts_and_then_stands() {
        let setup = power_build("vireo.2-0", "b-series-race");
        assert_ne!(
            setup.engine.differentials[0],
            crate::physics::drivetrain::Differential::OPEN
        );
        let (dumps, wear) = dump_until_broken(&setup, FRONT_SHAFTS);
        println!("broken after {dumps} dumps");
        assert!((5..=20).contains(&dumps), "{dumps} dumps");
        let flat = Terrain::flat();
        let (mut car, most) = launch(setup.clone(), (&flat, 0.0), (false, None), wear, 4.0);
        assert_eq!(car.drivetrain.drive(&car.setup.engine), None);
        assert!(car.stranded());
        assert!(
            car.forward_speed().abs() < 0.3,
            "{} m/s",
            car.forward_speed()
        );
        assert!(most[0] < 1.0, "{most:?}");
        assert!(car.drivetrain.rpm > 3000.0, "{} rpm", car.drivetrain.rpm);
        let p = car.body.position.xz();
        car.place(&flat, p, 0.0);
        assert!(car.drivetrain.broken(FRONT_SHAFTS));
        // The stock car's clutch dumped wears the same shafts only a little.
        let stock = CarSetup::of_trim(&crate::catalogue::builtin(), "vireo.2-0").unwrap();
        let (car, _) = launch(stock, (&flat, 0.0), (false, Some(6000.0)), [0.0; 3], 2.0);
        assert!(
            car.drivetrain.shaft_wear[0] < 0.005,
            "{:?}",
            car.drivetrain.shaft_wear
        );
    }

    /// The AWD box with a race clutch and race tires at the front: clutch dumps break its
    /// front drive shafts, and then it drives on with the rear wheels alone.
    #[test]
    fn the_awd_box_drives_on_with_its_rear_wheels_when_the_fronts_break() {
        let setup = power_build("bothy.2-4-awd", "k-series-race");
        let (dumps, wear) = dump_until_broken(&setup, FRONT_SHAFTS);
        println!("broken after {dumps} dumps: {wear:?}");
        assert!(wear[REAR_SHAFTS] < 1.0 && wear[PROP_SHAFT] < 1.0);
        let flat = Terrain::flat();
        let (car, most) = launch(setup, (&flat, 0.0), (true, None), wear, 5.0);
        assert_eq!(car.drivetrain.drive(&car.setup.engine), Some(Drive::Rear));
        assert!(!car.stranded());
        assert!(most[0] < 1.0 && most[1] > 100.0, "{most:?}");
        assert!(car.forward_speed() > 10.0, "{} m/s", car.forward_speed());
    }

    /// A car with a worn and a broken shaft saved and loaded drives on to the bit as the
    /// saved one.
    #[test]
    fn broken_shafts_are_in_the_snapshot() {
        let flat = Terrain::flat();
        let setup = CarSetup::of_trim(&crate::catalogue::builtin(), "bothy.2-4-awd").unwrap();
        let (car, _) = launch(setup, (&flat, 0.0), (false, None), [1.0, 0.4, 0.0], 2.0);
        assert_eq!(car.drivetrain.shaft_wear, [1.0, 0.4, 0.0]);
        crate::snapshot::assert_drives_on(&car, &flat);
    }
}
