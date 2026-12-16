//! Drafting: the air a car meets in other cars' wakes. A car moving leaves slower air
//! behind it; a car in that wake meets less drag, less downforce and less air through its
//! radiator and onto its brakes, and the car in front gains a little from one close
//! behind (its base pressure recovers). All of it from where the cars are and how fast
//! they go, as the step starts (no state): the server and the game work it out alike
//! (`air`), from the bodies and boxes every car is known by.
//!
//! The wake's size comes from the leader's box (its frontal area against the follower's),
//! not its drag: the game knows no remote car's Cd. Its axis runs back against the
//! leader's velocity (a sliding car's wake goes where it goes). The shares don't depend
//! on speed; the forces go with its square, so a tow matters at motorway speeds.
//! The numbers are from published road-car and platoon figures, to be tuned by driving.
//!
//! Side by side (`alongside`), overlapped along their length, the air between two cars
//! runs faster and its pressure drops: each is pulled sideways towards the other, where
//! they overlap (a car with its nose beside another's tail turns its nose towards it; the
//! one in front, pulled less, its tail). A few percent of the car's own drag at close
//! quarters, as wind-tunnel figures of cars side by side have it.

use crate::maths;
use bevy::prelude::*;

use crate::physics::collision::Obb;
use crate::physics::rigid_body::RigidBody;

/// A car leaves a wake from this speed (m/s), fully from `WAKE_FULL`, the share growing
/// in between.
const WAKE_FROM: f32 = 5.0;
const WAKE_FULL: f32 = 15.0;
/// The most drag a wake saves right behind a leader of the follower's frontal area, and
/// how its size scales with the leader's area against the follower's (the ratio held
/// within these).
const R_MOST: f32 = 0.40;
const SIZE: (f32, f32) = (0.6, 1.5);
/// The most drag all wakes together save.
const R_CAP: f32 = 0.6;
/// The wake fades along its length over twice the leader's length (e-folding), and ends
/// `REACH` times that behind it; and nothing counts past `RANGE` (m) between the boxes'
/// centres.
const REACH: f32 = 5.0;
pub const RANGE: f32 = 60.0;
/// The wake's half width: the leader's half width and this share of the gap.
const SPREAD: f32 = 0.1;
/// The follower's heading against the wake's: none at or below this cosine, all of it
/// going the same way.
const ALIGNED: f32 = 0.7;
/// The car in front: the most drag a car right behind it saves it, fading over half the
/// follower's length.
const R_LEAD: f32 = 0.10;
/// Downforce lost per share of drag saved, front and rear: a winged front loses most.
const DOWNFORCE_LOSS: [f32; 2] = [1.25, 0.6];
/// Cooling: the airflow lost per share of drag saved, and at most.
const COOLING_LOSS: f32 = 1.5;
const COOLING_MOST: f32 = 0.8;
/// The frontal area as a share of the box's width times height.
const FRONTAL: f32 = 0.85;
/// Side by side: the most sideways pull, as a share of the car's own drag, wholly
/// overlapped with no gap between the boxes; fading with the gap over `SIDE_FADE` (m,
/// e-folding), and the car further ahead feeling `SIDE_FRONT` of it, the one behind all
/// of it. Level they feel halfway between, the share blending smoothly (a smoothstep)
/// over `SIDE_LEVEL` of their mean length either side of level: a step there would swap
/// the pull as two cars side by side swap who is ahead by a millimetre (the server and the
/// game, a hair apart, then pull differently).
const SIDE_MOST: f32 = 0.05;
const SIDE_FADE: f32 = 0.8;
const SIDE_FRONT: f32 = 0.5;
const SIDE_LEVEL: f32 = 0.1;

/// The air a car meets in a step, as factors on what it would meet alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    /// On the drag.
    pub drag: f32,
    /// On the downforce over the front axle and the rear.
    pub downforce: [f32; 2],
    /// On the air through the radiator and onto the brakes.
    pub cooling: f32,
    /// The pull of cars alongside (world, flat): the force over the car's own drag at its
    /// speed (its dynamic pressure times its drag area), and its torque about the box's
    /// middle over the same (m).
    pub pull: Vec3,
    pub twist: Vec3,
}

impl Air {
    /// Nobody about: as alone (all 1, so the step is bit-identical to one without air).
    pub const CLEAR: Self = Self {
        drag: 1.0,
        downforce: [1.0, 1.0],
        cooling: 1.0,
        pull: Vec3::ZERO,
        twist: Vec3::ZERO,
    };
}

impl Default for Air {
    fn default() -> Self {
        Self::CLEAR
    }
}

/// The air `own` (its body and box, not placed) meets among `others` (the same, its own
/// not among them).
pub fn air<'a>(
    own: (&RigidBody, &Obb),
    others: impl IntoIterator<Item = (&'a RigidBody, &'a Obb)>,
) -> Air {
    let own = Mover::of(own);
    // What's left of the drag behind each car ahead, and in front of each behind.
    let (mut towed, mut pushed) = (1.0, 1.0);
    let (mut pull, mut twist) = (Vec3::ZERO, Vec3::ZERO);
    let mut any = false;
    for other in others {
        let other = Mover::of(other);
        if own.hull.center.distance(other.hull.center) > RANGE {
            continue;
        }
        if let Some(behind) = behind(&other, &own) {
            let size = (other.area() / own.area()).clamp(SIZE.0, SIZE.1);
            let length = 2.0 * other.hull.half.z;
            let share = R_MOST * size * maths::exp(-behind.gap / (2.0 * length));
            towed *= 1.0 - (share * behind.reach).min(1.0);
            any = true;
        }
        if let Some(behind) = behind(&own, &other) {
            let length = 2.0 * other.hull.half.z;
            let share = R_LEAD * maths::exp(-behind.gap / (0.5 * length));
            pushed *= 1.0 - share * behind.reach;
            any = true;
        }
        if let Some((force, torque)) = alongside(&own, &other) {
            pull += force;
            twist += torque;
            any = true;
        }
    }
    if !any {
        return Air::CLEAR;
    }
    let towed = (1.0 - towed).min(R_CAP);
    let pushed = (1.0 - pushed).min(R_CAP);
    Air {
        drag: (1.0 - towed) * (1.0 - pushed),
        downforce: DOWNFORCE_LOSS.map(|loss| (1.0 - loss * towed).max(0.0)),
        cooling: (1.0 - (COOLING_LOSS * towed).min(COOLING_MOST)).sqrt(),
        pull,
        twist,
    }
}

/// A car as the air sees it: its box placed, and its velocity.
struct Mover {
    hull: Obb,
    velocity: Vec3,
}

impl Mover {
    fn of((body, hull): (&RigidBody, &Obb)) -> Self {
        Self {
            hull: hull.placed(body.position, body.rotation),
            velocity: body.velocity,
        }
    }

    /// Its frontal area (m²).
    fn area(&self) -> f32 {
        FRONTAL * 4.0 * self.hull.half.x * self.hull.half.y
    }

    /// How far its box reaches from its centre along `along` (unit).
    fn reach(&self, along: Vec3) -> f32 {
        let hull = &self.hull;
        (0..3)
            .map(|i| hull.axes[i].dot(along).abs() * hull.half[i])
            .sum()
    }
}

/// Where `follower` is in `leader`'s wake.
struct Behind {
    /// From the leader's back to the follower's front, along the wake (m).
    gap: f32,
    /// How much of the wake at that gap reaches it: across, by its heading, and by the
    /// leader's speed (0 to 1).
    reach: f32,
}

/// Where `follower` is in `leader`'s wake, if it is.
fn behind(leader: &Mover, follower: &Mover) -> Option<Behind> {
    let speed = leader.velocity.length();
    let fade = ((speed - WAKE_FROM) / (WAKE_FULL - WAKE_FROM)).clamp(0.0, 1.0);
    if fade <= 0.0 {
        return None;
    }
    let ahead = leader.velocity / speed;
    let apart = leader.hull.center - follower.hull.center;
    let along = apart.dot(ahead);
    if along <= 0.0 {
        return None;
    }
    let gap = (along - leader.reach(ahead) - follower.reach(ahead)).max(0.0);
    let length = 2.0 * leader.hull.half.z;
    if gap > REACH * 2.0 * length {
        return None;
    }
    let facing = follower.velocity.normalize_or_zero().dot(ahead);
    let facing = ((facing - ALIGNED) / (1.0 - ALIGNED)).clamp(0.0, 1.0);
    if facing <= 0.0 {
        return None;
    }
    // Off the axis sideways, and up or down past what a taller leader covers anyway (a
    // car on a bridge above is in no wake).
    let off = apart - ahead * along;
    let up = off.y.abs();
    let side = off.with_y(0.0).length();
    let width = leader.hull.half.x + SPREAD * gap;
    let over = (up - (leader.hull.half.y - follower.hull.half.y).max(0.0)).max(0.0);
    let height = leader.hull.half.y + SPREAD * gap;
    let across = maths::exp(-maths::powi(side / width, 2) - maths::powi(over / height, 2));
    Some(Behind {
        gap,
        reach: across * facing * fade,
    })
}

/// The pull on `own` from `other` beside it, overlapped along their length (and its
/// torque about `own`'s middle), both over `own`'s drag; none apart, going different
/// ways, slowly or one above the other.
fn alongside(own: &Mover, other: &Mover) -> Option<(Vec3, Vec3)> {
    let moving = |mover: &Mover| {
        let speed = mover.velocity.length();
        ((speed - WAKE_FROM) / (WAKE_FULL - WAKE_FROM)).clamp(0.0, 1.0)
    };
    let fade = moving(own) * moving(other);
    if fade <= 0.0 {
        return None;
    }
    let ahead = own.velocity.with_y(0.0).normalize_or_zero();
    let facing = other.velocity.with_y(0.0).normalize_or_zero().dot(ahead);
    let facing = ((facing - ALIGNED) / (1.0 - ALIGNED)).clamp(0.0, 1.0);
    if facing <= 0.0 || ahead == Vec3::ZERO {
        return None;
    }
    let apart = other.hull.center - own.hull.center;
    if apart.y.abs() > own.hull.half.y + other.hull.half.y {
        return None;
    }
    let along = apart.dot(ahead);
    let across = apart.with_y(0.0) - ahead * along;
    let side = across.length();
    let towards = across.normalize_or_zero();
    if towards == Vec3::ZERO {
        return None;
    }
    let gap = (side - own.reach(towards) - other.reach(towards)).max(0.0);
    // Where they overlap along `own`'s way, from its middle.
    let (a, b) = (own.reach(ahead), other.reach(ahead));
    let (from, to) = ((along - b).max(-a), (along + b).min(a));
    if to <= from {
        return None;
    }
    let overlap = (to - from) / (2.0 * a.min(b));
    // `along` < 0: `own` is ahead. The blend's half width is SIDE_LEVEL of the mean
    // length (a + b is half of each length summed).
    let level = SIDE_LEVEL * (a + b);
    let behind = ((along + level) / (2.0 * level)).clamp(0.0, 1.0);
    let front = SIDE_FRONT + (1.0 - SIDE_FRONT) * behind * behind * (3.0 - 2.0 * behind);
    let share = SIDE_MOST * overlap * maths::exp(-gap / SIDE_FADE) * facing * fade * front;
    let force = towards * share;
    let torque = (ahead * (from + to) / 2.0).cross(force);
    Some((force, torque))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A road car's box: 4.5 m long, 1.8 m wide, 1.4 m high, on the ground.
    fn sedan() -> Obb {
        boxed(4.5, 1.8, 1.4)
    }

    fn boxed(length: f32, width: f32, height: f32) -> Obb {
        Obb {
            center: Vec3::new(0.0, height / 2.0, 0.0),
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            half: Vec3::new(width / 2.0, height / 2.0, length / 2.0),
        }
    }

    /// A car at `x`, `z` heading -z (yaw `yaw` off it) at `kmh`.
    fn going(x: f32, z: f32, yaw: f32, kmh: f32) -> RigidBody {
        let rotation = Quat::from_rotation_y(yaw);
        let mut body = RigidBody::new(Vec3::new(x, 0.0, z), rotation, 1300.0, Vec3::ONE);
        body.velocity = rotation * Vec3::new(0.0, 0.0, -kmh / 3.6);
        body
    }

    /// The air a sedan at 150 km/h meets with `leader` (of box `hull`) where it is.
    fn behind_of(leader: &RigidBody, hull: &Obb) -> Air {
        let own = going(0.0, 0.0, 0.0, 150.0);
        air((&own, &sedan()), [(leader, hull)])
    }

    /// The share of drag saved `gap` m behind a sedan's back, `off` m aside.
    fn saved(gap: f32, off: f32) -> f32 {
        let leader = going(off, -(4.5 + gap), 0.0, 150.0);
        1.0 - behind_of(&leader, &sedan()).drag
    }

    #[test]
    fn a_twin_tows_along_its_wake() {
        let close = saved(4.5, 0.0);
        let ten = saved(10.0, 0.0);
        let far = saved(30.0, 0.0);
        println!("drag saved: {close} one length, {ten} at 10 m, {far} at 30 m");
        assert!((0.20..0.30).contains(&close), "{close}");
        assert!((0.10..0.18).contains(&ten), "{ten}");
        assert!(far < 0.03, "{far}");
        assert_eq!(saved(60.0, 0.0), 0.0);
    }

    #[test]
    fn one_lane_over_hardly_counts() {
        let half = saved(10.0, 0.9);
        let lane = saved(10.0, 3.5);
        println!("drag saved at 10 m: {half} half overlapped, {lane} one lane over");
        assert!(half < saved(10.0, 0.0) && half > 0.0);
        assert!(lane < 0.03, "{lane}");
        // Alongside: none.
        assert_eq!(saved(-4.5, 3.5), 0.0);
    }

    #[test]
    fn a_slow_or_oncoming_car_leaves_no_wake() {
        let slow = going(0.0, -14.5, 0.0, 10.0);
        assert_eq!(behind_of(&slow, &sedan()), Air::CLEAR);
        let oncoming = going(0.0, -14.5, std::f32::consts::PI, 150.0);
        assert_eq!(behind_of(&oncoming, &sedan()), Air::CLEAR);
        let across = going(0.0, -14.5, std::f32::consts::FRAC_PI_2, 150.0);
        assert_eq!(behind_of(&across, &sedan()), Air::CLEAR);
    }

    #[test]
    fn the_car_in_front_gains_a_little() {
        let lead = |gap: f32| {
            let own = going(0.0, 0.0, 0.0, 150.0);
            let follower = going(0.0, 4.5 + gap, 0.0, 150.0);
            let air = air((&own, &sedan()), [(&follower, &sedan())]);
            assert_eq!(air.downforce, [1.0; 2]);
            assert_eq!(air.cooling, 1.0);
            1.0 - air.drag
        };
        let (close, ten) = (lead(1.0), lead(10.0));
        println!("the leader saves {close} with a car 1 m behind, {ten} at 10 m");
        assert!((0.05..0.10).contains(&close), "{close}");
        assert!(ten < 0.005, "{ten}");
    }

    #[test]
    fn a_lorry_tows_more_than_a_car() {
        let lorry = boxed(12.0, 2.5, 3.8);
        let leader = going(0.0, -(2.25 + 1.5 + 6.0), 0.0, 100.0);
        let car = 1.0 - behind_of(&going(0.0, -(4.5 + 1.5), 0.0, 100.0), &sedan()).drag;
        let lorry = 1.0 - behind_of(&leader, &lorry).drag;
        println!("drag saved 1.5 m behind: {car} a car, {lorry} a lorry");
        assert!(lorry > car && lorry <= R_CAP, "{lorry} against {car}");
        assert!(lorry > 0.4, "{lorry}");
    }

    #[test]
    fn a_train_tows_better() {
        let own = going(0.0, 0.0, 0.0, 150.0);
        let first = going(0.0, -14.5, 0.0, 150.0);
        let second = going(0.0, -29.0, 0.0, 150.0);
        let one = air((&own, &sedan()), [(&first, &sedan())]);
        let two = air((&own, &sedan()), [(&first, &sedan()), (&second, &sedan())]);
        assert!(two.drag < one.drag, "{two:?} against {one:?}");
    }

    /// The pull (over its drag, sideways towards +x) and the twist (about up) on a sedan
    /// at 150 km/h with another `x` m to its right (middles), `z` m along (-: ahead).
    fn pulled(x: f32, z: f32) -> (f32, f32) {
        let own = going(0.0, 0.0, 0.0, 150.0);
        let other = going(x, z, 0.0, 150.0);
        let air = air((&own, &sedan()), [(&other, &sedan())]);
        (air.pull.x, air.twist.y)
    }

    #[test]
    fn a_car_alongside_pulls_towards_it() {
        // Half a metre between the boxes, wholly beside it.
        let (close, twist) = pulled(2.3, 0.0);
        println!("alongside 0.5 m apart: {close} of the drag");
        assert!((0.01..0.05).contains(&close), "{close}");
        assert!(twist.abs() < 1e-4, "{twist}");
        // On the other side, the other way.
        assert_eq!(pulled(-2.3, 0.0).0, -close);
        // A lane over, hardly; far off, behind or above it, none.
        let lane = pulled(3.5, 0.0).0;
        assert!(lane > 0.0 && lane < 0.3 * close, "{lane}");
        assert!(pulled(8.0, 0.0).0 < 1e-4);
        assert_eq!(pulled(2.3, 6.0), (0.0, 0.0));
        let mut above = going(2.3, 0.0, 0.0, 150.0);
        above.position.y = 6.0;
        let own = going(0.0, 0.0, 0.0, 150.0);
        assert_eq!(air((&own, &sedan()), [(&above, &sedan())]), Air::CLEAR);
        // Slowly, or the other way, none.
        let slow = going(2.3, 0.0, 0.0, 10.0);
        let own_slow = going(0.0, 0.0, 0.0, 10.0);
        assert_eq!(air((&own_slow, &sedan()), [(&slow, &sedan())]), Air::CLEAR);
        let oncoming = going(2.3, 0.0, std::f32::consts::PI, 150.0);
        assert_eq!(air((&own, &sedan()), [(&oncoming, &sedan())]), Air::CLEAR);
    }

    #[test]
    fn half_overlapped_the_one_behind_turns_its_nose_in() {
        // The other half a length ahead, to the right: the pull on the front half, turning
        // the nose right (towards -y about up, heading -z).
        let (behind, twist) = pulled(2.3, -2.25);
        assert!(behind > 0.0 && twist < 0.0, "{behind}, {twist}");
        // The one in front, pulled less, at its back: its tail comes left, towards it.
        let (front, its_twist) = pulled(-2.3, 2.25);
        println!("half overlapped: {behind} behind, {front} in front, twist {twist}");
        assert!(front < 0.0 && -front < behind, "{front} against {behind}");
        assert!(its_twist < 0.0, "{its_twist}");
        // Less than wholly alongside.
        assert!(behind < pulled(2.3, 0.0).0);
    }

    #[test]
    fn a_tow_costs_the_front_more_downforce_and_some_cooling() {
        let leader = going(0.0, -9.0, 0.0, 150.0);
        let air = behind_of(&leader, &sedan());
        println!("one length behind: {air:?}");
        let [front, rear] = air.downforce;
        assert!(front < rear && rear < 1.0, "{air:?}");
        assert!((0.75..0.85).contains(&air.cooling), "{air:?}");
    }
}

/// Cars driving in a wake: the step applies the air (`sim::step_car_in`).
#[cfg(test)]
pub(super) mod driving {
    use super::*;
    use crate::car::{Car, CarSetup, heading};
    use crate::sim::{CHASSIS_HZ, STEP, steer_straight, step_car_among, step_car_in};
    use crate::terrain::Terrain;

    /// The air a car of box `hull` going at `speed` (m/s) meets `gap` m behind the back of
    /// its twin going as fast.
    pub(in crate::sim) fn behind_its_twin(hull: &Obb, gap: f32, speed: f32) -> Air {
        let mut own = RigidBody::new(Vec3::ZERO, Quat::IDENTITY, 1000.0, Vec3::ONE);
        own.velocity = Vec3::NEG_Z * speed;
        let mut leader = own.clone();
        leader.position.z = -(2.0 * hull.half.z + gap);
        air((&own, hull), [(&leader, hull)])
    }

    /// A car driving from `kmh` in `gear` with its twin's body `gap` m ahead of its front
    /// (none: alone), going as it goes, for `seconds` with the throttle at `throttle`; the
    /// car then.
    fn follow(gap: Option<f32>, kmh: f32, gear: i8, throttle: f32, seconds: f32) -> Car {
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 1500.0, 0.0);
        car.parking_brake = false;
        car.warm_tires();
        car.drivetrain.automatic = true;
        car.drivetrain.shift_to(&car.setup.engine, gear);
        let way = heading(car.body.rotation);
        let speed = kmh / 3.6;
        car.rolling(speed);
        let ahead = 2.0 * car.setup.hull.half.z + gap.unwrap_or(0.0);
        for _ in 0..(seconds * CHASSIS_HZ as f32) as usize {
            car.controls.throttle = throttle;
            car.controls.steer = steer_straight(&car, way);
            let mut leader = car.body.clone();
            leader.position += leader.rotation * Vec3::NEG_Z * ahead;
            let air = match gap {
                Some(_) => air((&car.body, &car.setup.hull), [(&leader, &car.setup.hull)]),
                None => Air::CLEAR,
            };
            step_car_in(&mut car, &terrain, None, air, STEP);
        }
        car
    }

    #[test]
    fn clear_air_steps_bit_identically() {
        let terrain = Terrain::flat();
        let mut a = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 400.0, 0.0);
        a.parking_brake = false;
        let mut b = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 400.0, 0.0);
        b.parking_brake = false;
        for step in 0..(3.0 * CHASSIS_HZ) as usize {
            let t = step as f32 * STEP;
            for car in [&mut a, &mut b] {
                car.controls.throttle = 0.6 + 0.4 * maths::sin(t * 1.3);
                car.controls.steer = 0.2 * maths::sin(t * 0.7);
            }
            step_car_among(&mut a, &terrain, None, STEP);
            step_car_in(&mut b, &terrain, None, Air::CLEAR, STEP);
        }
        assert!(a.fuel.distance > 10.0);
        assert_eq!(crate::snapshot::save(&a), crate::snapshot::save(&b));
    }

    #[test]
    fn coasting_behind_a_car_loses_less_speed() {
        let coast = |gap| {
            let car = follow(gap, 150.0, 0, 0.0, 3.0);
            150.0 / 3.6 - car.forward_speed()
        };
        let (alone, towed) = (coast(None), coast(Some(10.0)));
        println!("coasting 3 s from 150 km/h: lost {alone} m/s alone, {towed} 10 m behind");
        assert!(towed < 0.95 * alone, "{towed} against {alone}");
        assert!(towed > 0.6 * alone, "{towed} against {alone}");
    }

    /// Two cars side by side at 150 km/h, 0.5 m between them, held at the speed and their
    /// heading, for `seconds`, in each other's air (or each alone): how much nearer each
    /// other they came sideways (m), and how far the left one turned towards the right
    /// (rad).
    fn side_by_side(together: bool, seconds: f32) -> (f32, f32) {
        let terrain = Terrain::flat();
        let width = 2.0 * CarSetup::default().hull.half.x;
        let apart = width + 0.5;
        let mut cars = [0.0, apart].map(|x| {
            let mut car = Car::spawn_at(CarSetup::default(), &terrain, x, 1500.0, 0.0);
            car.parking_brake = false;
            car.warm_tires();
            car.drivetrain.automatic = true;
            car.drivetrain.shift_to(&car.setup.engine, 4);
            car.rolling(150.0 / 3.6);
            car
        });
        let start = cars[1].body.position.x - cars[0].body.position.x;
        let way = heading(cars[0].body.rotation);
        for _ in 0..(seconds * CHASSIS_HZ as f32) as usize {
            let bodies = cars
                .each_ref()
                .map(|car| (car.body.clone(), car.setup.hull));
            for (i, car) in cars.iter_mut().enumerate() {
                let other = &bodies[1 - i];
                car.controls.throttle =
                    (0.5 + 0.5 * (150.0 / 3.6 - car.forward_speed())).clamp(0.0, 1.0);
                car.controls.steer = steer_straight(car, way);
                let air = match together {
                    true => air((&car.body, &car.setup.hull), [(&other.0, &other.1)]),
                    false => Air::CLEAR,
                };
                step_car_in(car, &terrain, None, air, STEP);
            }
        }
        let end = cars[1].body.position.x - cars[0].body.position.x;
        (start - end, way - heading(cars[0].body.rotation))
    }

    #[test]
    fn side_by_side_they_drift_a_little_together() {
        let (alone, _) = side_by_side(false, 4.0);
        let (near, turned) = side_by_side(true, 4.0);
        println!(
            "4 s side by side at 150 km/h, 0.5 m apart, held straight: {near} m nearer \
             ({alone} alone), turned {turned} rad"
        );
        // (Alone, the hatch held straight wanders a centimetre or so, more since its
        // steering axes have their caster.)
        assert!(alone.abs() < 0.02, "{alone}");
        assert!(
            (0.01..0.3).contains(&(near - alone)),
            "{near} against {alone}"
        );
        assert!(turned.abs() < 0.01, "{turned}");
    }

    #[test]
    fn the_coolant_runs_hotter_behind_a_car() {
        let hot = |gap| {
            let car = follow(gap, 150.0, 4, 1.0, 60.0);
            let thermal = &car.drivetrain.engine.thermal;
            let (coolant, oil) = (thermal.coolant - 273.15, thermal.oil - 273.15);
            let kmh = car.forward_speed() * 3.6;
            println!(
                "a minute floored, {gap:?} m behind: {kmh} km/h, coolant {coolant} °C, oil {oil} °C"
            );
            thermal.coolant
        };
        let (alone, towed) = (hot(None), hot(Some(3.0)));
        assert!(towed > alone + 0.3, "{towed} against {alone}");
    }
}
