//! The rescue helicopter, the server's alone. Where the rules put a player's car on the
//! nearest road (R), a helicopter is called instead of the car jumping there: it flies in
//! from ahead of the car, holds over it and lets its cable down, lifts the car (turning
//! it upright), carries it to the road (not fast with a car on the cable: `CARRY_SPEED`),
//! sets it down in the lane, unhooks and flies off. Near a road it all takes about ten
//! seconds, longer the farther the road is.
//!
//! The server runs it on its copy of the car (`net::shadow`): R is a press in the step's
//! input, the flight runs in each step after the simulation and the collisions (`fly`),
//! which keep simulating the car (its wheels hang and its engine runs) while the rescue
//! puts its body where it hangs. From the call until it's set down the server has the car:
//! the player's game only shows it where the server says (`car::Spectating`), and draws
//! the helicopter from its pose (`Rescue::pose`) like everyone else's game does.

use crate::maths;
use std::f32::consts::FRAC_PI_4;

use bevy::prelude::*;

use super::{HOOK, HeliPose, attitude, push, turn, yaw_of};
use crate::car::{Car, ResetRule, heading};
use crate::physics::collision::Obb;
use crate::terrain::Terrain;

/// The phases' lengths (s): flying in, letting the cable down, lifting the car off (before
/// it moves away) and setting it down, each with this long more per metre it's lifted,
/// unhooking, flying off.
const APPROACH: f32 = 3.0;
const LOWER: f32 = 1.0;
const LIFT: f32 = 1.0;
const SET_DOWN: f32 = 1.1;
const PER_METRE: f32 = 0.12;
const UNHOOK: f32 = 0.8;
const DEPART: f32 = 8.0;
/// It turns towards where it's flying in to only from farther away than this (m): not
/// once it's right above the car.
const TURN_TOWARDS: f32 = 5.0;
/// How far ahead of the car it comes from and how high above (m), and how fast it flies at
/// the start (m/s).
const COMES_FROM: f32 = 140.0;
const COMES_HIGH: f32 = 40.0;
const COMES_AT: f32 = 50.0;
/// How far it holds above the car's roof, the length of the cable it carries on (m), at
/// least; more where trees or houses stand around the car (it holds this far over them,
/// what's within `HOLD_REACH`, m), letting the cable down at `LOWER_RATE` (m/s).
const CABLE: f32 = 12.0;
const HOLD_CLEARANCE: f32 = 4.0;
const HOLD_REACH: f32 = 8.0;
const LOWER_RATE: f32 = 12.0;
/// How fast it carries a car on average over a long way (m/s), with this long more for
/// speeding up and slowing down (s); faster over a very long way (the special rescue's, to
/// a shop), which takes at most `LONGEST_CARRY` (s).
const CARRY_SPEED: f32 = 10.0;
const CARRY_EXTRA: f32 = 1.0;
const LONGEST_CARRY: f32 = 30.0;
/// How high it lifts the car over the straight line to the road: a share of the way,
/// within these (m), and at least this far over the land, trees and houses in between,
/// what's within `LIFT_REACH` of the way (m).
const LIFT_SHARE: f32 = 0.4;
const LIFT_HEIGHT: (f32, f32) = (8.0, 25.0);
const LIFT_CLEARANCE: f32 = 4.0;
const LIFT_REACH: f32 = 4.0;
/// Flying off: how hard it speeds up (m/s²), how fast it climbs (m/s), how fast the cable
/// comes in (m/s).
const DEPART_ACCELERATION: f32 = 7.0;
const DEPART_CLIMB: f32 = 4.0;
const REEL: f32 = 8.0;
/// How fast it turns (rad/s).
const TURN: f32 = 1.2;
/// A car moved this far from where the rescue left it (by anything else: a round
/// starting, a lent car) is let go of (m).
const LET_GO: f32 = 2.0;

/// Quick travel (`Rescue::travel`): the car is lifted straight up to `CRUISE_HEIGHT` over
/// the higher of where it's hooked on and where it goes (and `CRUISE_CLEARANCE` over the
/// land, trees and houses in between, what's within `LIFT_REACH` of the way), at
/// `CRUISE_CLIMB` (m/s, on average), flown there in a straight line speeding up and slowing
/// down at `CRUISE_ACCELERATION` (m/s²) to and from `CRUISE_SPEED` (m/s), and let down
/// straight, as fast as it went up.
pub const CRUISE_SPEED: f32 = 70.0;
pub const CRUISE_ACCELERATION: f32 = 5.0;
const CRUISE_HEIGHT: f32 = 80.0;
const CRUISE_CLEARANCE: f32 = 40.0;
const CRUISE_CLIMB: f32 = 8.0;

/// How far along the road from its nearest point a rescued car is set down (m, either
/// way, at random).
const ALONG_ROAD: (f32, f32) = (8.0, 25.0);

/// The (signed) way along the road a car at `p` is set down, by `seed`: random-looking,
/// but the same for the same step and place.
fn set_down_shift(seed: u64, p: Vec2) -> f32 {
    let mut x = seed ^ ((p.x.to_bits() as u64) << 32 | p.y.to_bits() as u64);
    // splitmix64
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    let share = (x >> 40) as f32 / (1u64 << 24) as f32;
    let sign = if x & 1 == 0 { 1.0 } else { -1.0 };
    sign * (ALONG_ROAD.0 + share * (ALONG_ROAD.1 - ALONG_ROAD.0))
}

/// A car's rescue under way, if any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rescue {
    flight: Option<Flight>,
}

impl Rescue {
    /// R pressed: calls the helicopter as `rule` says, to the nearest road or a spot.
    /// Nothing if one is already under way. To the road it's a random way along it from
    /// the nearest point (`ALONG_ROAD`, either way; by `seed` and where the car is), so a car
    /// stuck on the road isn't put back into the same trap.
    pub fn press(&mut self, rule: ResetRule, car: &Car, terrain: &Terrain, seed: u64) {
        match rule {
            ResetRule::Road => {
                let p = car.body.position.xz();
                let yaw = heading(car.body.rotation);
                let facing = Vec2::new(-maths::sin(yaw), -maths::cos(yaw));
                let shift = set_down_shift(seed, p);
                let (p, yaw) = terrain
                    .drive_spot_along(p, facing, shift)
                    .unwrap_or((p, yaw));
                self.call(car, terrain, p, yaw);
            }
            ResetRule::Spot(p, yaw) => self.call(car, terrain, p, yaw),
            ResetRule::Never => {}
        }
    }

    /// Calls the helicopter to carry `car` to the road at `to` (xz), facing along `yaw`.
    /// Nothing if one is already under way.
    pub fn call(&mut self, car: &Car, terrain: &Terrain, to: Vec2, yaw: f32) {
        if self.flight.is_none() {
            self.flight = Some(Self::flight_for(car, terrain, to, yaw));
        }
    }

    /// Quick travel: calls the helicopter to fly `car` high and fast (`CRUISE_SPEED`) to
    /// `to` (xz), facing along `yaw`. Unlike a rescue it holds on to the car while the
    /// driver's away (`travelling`). Nothing if one is already under way.
    pub fn travel(&mut self, car: &Car, terrain: &Terrain, to: Vec2, yaw: f32) {
        if self.flight.is_none() {
            let mut flight = Self::flight_for(car, terrain, to, yaw);
            flight.cruise = true;
            // (As if it were hooked on as the car is now.)
            let lower = LOWER.max(flight.cable / LOWER_RATE);
            flight.expected = APPROACH + lower + Carry::new(car, &flight, terrain).duration;
            self.flight = Some(flight);
        }
    }

    /// Whether it's on a quick travel's way or carrying the car there.
    pub fn travelling(&self) -> bool {
        (self.flight.as_ref()).is_some_and(|flight| flight.cruise && flight.leaving.is_none())
    }

    /// How long until a quick travel's car is set down (s), while it's on its way or
    /// carrying it: once it's hooked on, exactly; before, as expected when it was called.
    pub fn time_left(&self) -> Option<f32> {
        let flight = self
            .flight
            .as_ref()
            .filter(|f| f.cruise && f.leaving.is_none())?;
        Some(match &flight.carry {
            Some(carry) => carry.hooked + carry.duration - flight.t,
            None => flight.expected - flight.t,
        })
    }

    /// The flight that carries `car` to `to` (xz), facing along `yaw`.
    fn flight_for(car: &Car, terrain: &Terrain, to: Vec2, yaw: f32) -> Flight {
        let height = car.setup.build.chassis().cg_height + 0.15;
        let end = Vec3::new(
            to.x,
            terrain.ground(to.x, to.y, f32::INFINITY).height + height,
            to.y,
        );
        // From ahead of the car (where the chase camera looks), a little to the side.
        let forward = (car.body.rotation * Vec3::NEG_Z)
            .xz()
            .normalize_or(Vec2::NEG_Y);
        let from = Vec2::from_angle(FRAC_PI_4 * 0.7).rotate(forward) * COMES_FROM;
        let load = load_point(&car.setup.hull, car.body.position, car.body.rotation);
        // Clear of the trees and houses around the car (its skids are 1.3 m under its hook
        // and more), on a longer cable.
        let tops = terrain.obstacles.near(load.xz(), HOLD_REACH).map(|o| o.top);
        let cable = CABLE.max(tops.fold(f32::NEG_INFINITY, f32::max) + HOLD_CLEARANCE - load.y);
        let start = load + Vec3::new(from.x, COMES_HIGH + cable, from.y);
        let heli = Pose {
            position: start,
            velocity: Vec3::ZERO,
            yaw: yaw_of(-from),
            push: Vec3::ZERO,
            cable: 0.0,
        };
        Flight {
            t: 0.0,
            to,
            yaw,
            end,
            start,
            cable,
            carry: None,
            heli,
            load: None,
            left_at: None,
            leaving: None,
            cruise: false,
            expected: 0.0,
        }
    }

    /// Whether the helicopter is on its way, carrying the car or flying off.
    pub fn busy(&self) -> bool {
        self.flight.is_some()
    }

    /// Where it sets the car down, while under way.
    #[cfg(test)]
    pub fn set_down_at(&self) -> Option<Vec2> {
        self.flight.as_ref().map(|flight| flight.to)
    }

    /// Whether it's on its way or carrying the car (the driver's input does nothing).
    pub fn has_car(&self) -> bool {
        (self.flight.as_ref()).is_some_and(|flight| flight.leaving.is_none())
    }

    /// Lets go of the car: the helicopter flies off.
    pub fn let_go(&mut self) {
        if let Some(flight) = &mut self.flight
            && flight.leaving.is_none()
        {
            flight.leaving = Some(flight.t);
            flight.load = None;
        }
    }

    /// The helicopter's pose for the other players, while there is one, as of the latest
    /// simulation step's end, `time` (on the clock our car's states go on).
    pub fn pose(&self, time: f64) -> Option<HeliPose> {
        let flight = self.flight.as_ref()?;
        let heli = &flight.heli;
        Some(HeliPose {
            time,
            position: heli.position,
            velocity: heli.velocity,
            rotation: heli.rotation(),
            cable: heli.cable,
            hooked: flight.load.is_some(),
        })
    }
}

/// A rescue's flight.
#[derive(Clone, Debug, Default, PartialEq)]
struct Flight {
    /// Since it was called (s).
    t: f32,
    /// Where the car goes (xz) and faces, and where its centre of mass is then.
    to: Vec2,
    yaw: f32,
    end: Vec3,
    /// Where the helicopter came from.
    start: Vec3,
    /// How far over the car's roof it holds, the cable's length (m).
    cable: f32,
    /// The way the car goes, worked out once it's hooked on.
    carry: Option<Carry>,
    heli: Pose,
    /// Where the cable is hooked onto the car, while it is.
    load: Option<Vec3>,
    /// Where the rescue put the car's centre of mass last step.
    left_at: Option<Vec3>,
    /// When it flies off (s since the call): set down and unhooked, or let go of.
    leaving: Option<f32>,
    /// A quick travel's flight: high and fast (`Carry::cruise`), and how long it was
    /// expected to take when called (s).
    cruise: bool,
    expected: f32,
}

/// The helicopter as it flies.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pose {
    position: Vec3,
    velocity: Vec3,
    yaw: f32,
    /// What it pushes with (smoothed, for its tilt).
    push: Vec3,
    cable: f32,
}

impl Pose {
    fn rotation(&self) -> Quat {
        attitude(self.yaw, self.push)
    }

    /// Moves to `position` over `dt`, turning towards `wanted` yaw if given.
    fn fly_to(&mut self, position: Vec3, wanted: Option<f32>, dt: f32) {
        let velocity = (position - self.position) / dt;
        let acceleration = (velocity - self.velocity) / dt;
        self.position = position;
        self.velocity = velocity;
        self.push = (self.push).lerp(push(velocity, acceleration), 1.0 - maths::exp(-dt / 0.3));
        if let Some(wanted) = wanted {
            self.yaw = turn(self.yaw, wanted, TURN * dt);
        }
    }
}

/// The car's way from where it was hooked on to the road.
#[derive(Clone, Debug, Default, PartialEq)]
struct Carry {
    /// Its centre of mass and orientation when hooked on, and the yaw upright then.
    from: Vec3,
    rotation: Quat,
    yaw: f32,
    /// How high it's lifted over the straight line at most (m).
    lift: f32,
    /// How long from lifting it to setting it down (s), of which lifting it off and
    /// setting it down.
    duration: f32,
    lifting: f32,
    setting_down: f32,
    /// When it was hooked on (s since the call).
    hooked: f32,
    /// The hook's offset from above the load (m), smoothed, from the swing.
    swing: Vec3,
    /// A quick travel's way: up, across and down (in place of `lift`, `lifting` and
    /// `setting_down`).
    cruise: Option<Cruise>,
}

/// A quick travel's way: straight up to `height` (the car's centre of mass, m) for
/// `climb` (s), straight across for `across` (s) at `CRUISE_SPEED` (speeding up and
/// slowing down at `CRUISE_ACCELERATION`), straight down for `climb`.
#[derive(Clone, Debug, Default, PartialEq)]
struct Cruise {
    height: f32,
    climb: f32,
    across: f32,
}

impl Cruise {
    /// How long it takes to fly `distance` (m) across, from a hover to a hover (s).
    fn across(distance: f32) -> f32 {
        let (v, a) = (CRUISE_SPEED, CRUISE_ACCELERATION);
        if distance >= v * v / a {
            distance / v + v / a
        } else {
            2.0 * (distance / a).sqrt()
        }
    }

    /// How far across it has flown `t` seconds into crossing `distance` (m).
    fn flown(distance: f32, t: f32) -> f32 {
        let (a, total) = (CRUISE_ACCELERATION, Self::across(distance));
        let t = t.clamp(0.0, total);
        // (The top speed: `CRUISE_SPEED`, or less over a short way.)
        let v = CRUISE_SPEED.min((distance * a).sqrt());
        let speeding = v / a;
        if t < speeding {
            0.5 * a * t * t
        } else if t > total - speeding {
            let left = total - t;
            distance - 0.5 * a * left * left
        } else {
            0.5 * a * speeding * speeding + v * (t - speeding)
        }
    }
}

impl Carry {
    fn new(car: &Car, flight: &Flight, terrain: &Terrain) -> Self {
        let from = car.body.position;
        let distance = from.xz().distance(flight.end.xz());
        let lift = (LIFT_SHARE * distance).clamp(LIFT_HEIGHT.0, LIFT_HEIGHT.1);
        // Clear of the land, trees and houses in between: the highest along the way, under
        // the bottom of the car hanging (about its centre of mass: the car's height).
        let steps = (distance / 2.0).ceil().max(1.0) as usize;
        let highest = (0..=steps)
            .map(|k| {
                let p = from.xz().lerp(flight.end.xz(), k as f32 / steps as f32);
                let tops = terrain.obstacles.near(p, LIFT_REACH).map(|o| o.top);
                tops.fold(terrain.sample(p.x, p.y).0, f32::max)
            })
            .fold(f32::NEG_INFINITY, f32::max);
        let line = from.y.max(flight.end.y);
        if flight.cruise {
            let height = (line + CRUISE_HEIGHT).max(highest + CRUISE_CLEARANCE + 1.0);
            let climb = (height - from.y.min(flight.end.y)) / CRUISE_CLIMB;
            let across = Cruise::across(distance);
            return Self {
                from,
                rotation: car.body.rotation,
                yaw: heading(car.body.rotation),
                duration: 2.0 * climb + across,
                hooked: flight.t,
                cruise: Some(Cruise {
                    height,
                    climb,
                    across,
                }),
                ..default()
            };
        }
        let lift = lift.max(highest + LIFT_CLEARANCE + 1.0 - line);
        let (lifting, setting_down) = (LIFT + PER_METRE * lift, SET_DOWN + PER_METRE * lift);
        Self {
            from,
            rotation: car.body.rotation,
            yaw: heading(car.body.rotation),
            lift,
            duration: lifting
                + CARRY_EXTRA
                + distance / CARRY_SPEED.max(distance / LONGEST_CARRY)
                + setting_down,
            lifting,
            setting_down,
            hooked: flight.t,
            swing: Vec3::ZERO,
            cruise: None,
        }
    }

    /// Where the car is and how it's turned `s` seconds after it was hooked on.
    fn at(&self, s: f32, end: Vec3, yaw: f32) -> (Vec3, Quat) {
        let upright = Quat::from_rotation_y(self.yaw);
        if let Some(cruise) = &self.cruise {
            let s = s.clamp(0.0, self.duration);
            let distance = self.from.xz().distance(end.xz());
            let (up, across) = (cruise.climb, cruise.across);
            let (position, rotation) = if s < up {
                let rise = smootherstep(s / up);
                let position = self
                    .from
                    .with_y(self.from.y + (cruise.height - self.from.y) * rise);
                (position, self.rotation.slerp(upright, rise))
            } else if s < up + across {
                let along = match distance > 0.0 {
                    true => Cruise::flown(distance, s - up) / distance,
                    false => 1.0,
                };
                let xz = self.from.xz().lerp(end.xz(), along);
                let turned = upright.slerp(Quat::from_rotation_y(yaw), along);
                (Vec3::new(xz.x, cruise.height, xz.y), turned)
            } else {
                let fall = smootherstep((s - up - across) / up);
                let y = cruise.height + (end.y - cruise.height) * fall;
                (end.with_y(y), Quat::from_rotation_y(yaw))
            };
            return (position, rotation.normalize());
        }
        let u = (s / self.duration).clamp(0.0, 1.0);
        let (a, b) = (
            self.lifting / self.duration,
            self.setting_down / self.duration,
        );
        // Along the way between lifting and setting down; up mostly before, down after.
        let along = smootherstep((u - a) / (1.0 - a - b));
        let middle = 1.0 - a - b;
        let up =
            smootherstep(u / (a + 0.15 * middle)) * smootherstep((1.0 - u) / (b + 0.15 * middle));
        let position = self.from.lerp(end, along) + Vec3::Y * self.lift * up;
        // Upright while it's lifted, then turned to face along the road.
        let rotation = if u < a {
            self.rotation.slerp(upright, smootherstep(u / a))
        } else {
            upright.slerp(Quat::from_rotation_y(yaw), along)
        };
        (position, rotation.normalize())
    }
}

fn smootherstep(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * x * (x * (6.0 * x - 15.0) + 10.0)
}

/// Where the cable hooks onto a car (its box `hull` placed at `position` turned by
/// `rotation`): above its centre, at the top of the box however it lies.
fn load_point(hull: &Obb, position: Vec3, rotation: Quat) -> Vec3 {
    let center = position + rotation * hull.center;
    let top: f32 = (0..3)
        .map(|i| (rotation * hull.axes[i]).y.abs() * hull.half[i])
        .sum();
    Vec3::new(position.x, center.y + top, position.z)
}

/// Flies `car`'s rescue on by a step of `dt`, carrying the car while it's hooked on: after
/// the simulation, wherever the car is simulated.
pub fn fly(rescue: &mut Rescue, car: &mut Car, terrain: &Terrain, dt: f32) {
    let Some(mut flight) = rescue.flight.take() else {
        return;
    };
    flight.t += dt;
    // Something else moved the car: the helicopter lets go and flies off. (Beyond the
    // step the simulation took it on at its speed: carried fast over a long way, that's
    // more than `LET_GO` a step.)
    let reach = LET_GO + car.body.velocity.length() * dt;
    let moved = (flight.left_at).is_some_and(|at| car.body.position.distance(at) > reach);
    if moved && flight.leaving.is_none() {
        flight.leaving = Some(flight.t);
        flight.load = None;
    }
    let gone = match flight.leaving {
        None => {
            carry(&mut flight, car, terrain, dt);
            false
        }
        Some(_) => fly_off(&mut flight, dt),
    };
    if !gone {
        rescue.flight = Some(flight);
    }
}

/// Unhooked: the cable comes in, and it climbs away. Whether it's gone.
fn fly_off(flight: &mut Flight, dt: f32) -> bool {
    let leaving = flight.t - flight.leaving.unwrap_or(flight.t);
    let heli = &mut flight.heli;
    heli.cable = (heli.cable - REEL * dt).max(0.0);
    if leaving > DEPART {
        return true;
    }
    let forward = Quat::from_rotation_y(heli.yaw) * Vec3::NEG_Z;
    let speed =
        heli.velocity.dot(forward).max(0.0) + DEPART_ACCELERATION * dt * smootherstep(leaving);
    let climb = DEPART_CLIMB * smootherstep(leaving / 1.5);
    let position = heli.position + (forward * speed + Vec3::Y * climb) * dt;
    heli.fly_to(position, None, dt);
    false
}

/// Flies in and lets the cable down, then carries the car, then sets it down and lets go.
fn carry(flight: &mut Flight, car: &mut Car, terrain: &Terrain, dt: f32) {
    let t = flight.t;
    // From the call on: out of gear (an H-shifter's lever counts again once set down) and
    // the parking brake on.
    car.drivetrain.neutral();
    car.parking_brake = true;
    let load = load_point(&car.setup.hull, car.body.position, car.body.rotation);
    let lower = LOWER.max(flight.cable / LOWER_RATE);
    if t < APPROACH + lower {
        // Flying in to hold over the car (it may still be settling), then letting the
        // cable down to it.
        let hover = load + Vec3::Y * flight.cable - HOOK;
        let u = (t / APPROACH).min(1.0);
        // A cubic from where it came from, coming in fast, to a standstill over the car.
        let tangent = (hover - flight.start).normalize_or_zero() * COMES_AT * APPROACH;
        let h1 = 1.0 - 3.0 * u * u + 2.0 * u * u * u;
        let h2 = u * u * u - 2.0 * u * u + u;
        let position = flight.start * h1 + hover * (1.0 - h1) + tangent * h2;
        let towards = (hover - flight.heli.position).xz();
        let wanted = (u < 0.8 && towards.length() > TURN_TOWARDS).then(|| yaw_of(towards));
        flight.heli.fly_to(position, wanted, dt);
        let lowered = ((t - APPROACH) / lower).clamp(0.0, 1.0);
        flight.heli.cable = (hover + HOOK).distance(load) * smootherstep(lowered);
        return;
    }
    // Hooked on: the rescue carries the car.
    if flight.carry.is_none() {
        flight.carry = Some(Carry::new(car, flight, terrain));
    }
    let carry = flight.carry.as_mut().unwrap();
    let s = t - carry.hooked;
    if s >= carry.duration {
        // Down: in the lane, let go of; the helicopter unhooks and flies off.
        car.place(terrain, flight.to, flight.yaw);
        flight.load = None;
        flight.leaving = Some(t + UNHOOK);
        return;
    }
    let (position, rotation) = carry.at(s, flight.end, flight.yaw);
    // The velocities along the path: from the body as the simulation left it, they fed
    // back on themselves (each step's velocity moved the body before it was set again) and
    // swung to over 100 m/s, which cooked the tires the moment they touched down.
    let (before, was) = carry.at(s - dt, flight.end, flight.yaw);
    let body = &mut car.body;
    body.position = position;
    body.rotation = rotation;
    body.velocity = (position - before) / dt;
    body.angular_velocity = (rotation * was.inverse()).to_scaled_axis() / dt;
    flight.left_at = Some(position);
    let load = load_point(&car.setup.hull, position, rotation);
    flight.load = Some(load);
    // The helicopter over the load, ahead of it by how hard it pulls it along (as a load
    // swinging on a cable lags), on a cable as long as it was let down.
    let (ahead, _) = carry.at(s + 0.1, flight.end, flight.yaw);
    let (behind, _) = carry.at((s - 0.1).max(0.0), flight.end, flight.yaw);
    let acceleration = (ahead - 2.0 * position + behind) / 0.01;
    let lean = Vec3::new(acceleration.x, 0.0, acceleration.z) * (flight.cable / 9.81);
    let smoothing = 1.0 - maths::exp(-dt / 0.4);
    carry.swing = (carry.swing).lerp(lean.clamp_length_max(0.4 * flight.cable), smoothing);
    let cable = flight.heli.cable;
    let hanging = (cable * cable - carry.swing.length_squared())
        .max(1.0)
        .sqrt();
    let hook = load + carry.swing + Vec3::Y * hanging;
    let moving = (ahead - behind).xz() / 0.2;
    let wanted = (moving.length() > 2.0).then(|| yaw_of(moving));
    flight.heli.fly_to(hook - HOOK, wanted, dt);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::lanes::Kind;
    use crate::terrain::Spawn;

    /// Runs a rescue of a car `off` metres to the side of the road at the spawn, lying on
    /// its roof, back to the road there: how long until it's let go of, the car then, and
    /// where it was to go.
    fn rescue(off: f32) -> (f32, Car, Vec2, f32) {
        // (Without the houses and trees round it: the cable as short as it gets.)
        let mut terrain = Terrain::baked();
        terrain.obstacles = Default::default();
        let (spawn, yaw) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        let side = Vec2::new(maths::cos(yaw), -maths::sin(yaw));
        let p = spawn + off * side;
        let mut car = Car::spawn_at(CarSetup::default(), &terrain, p.x, p.y, yaw);
        car.body.rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_z(3.0);
        let (to, facing) = terrain
            .drive_spot(spawn, Vec2::new(-maths::sin(yaw), -maths::cos(yaw)))
            .unwrap();
        let mut rescue = Rescue::default();
        rescue.call(&car, &terrain, to, facing);
        let dt = 1.0 / 120.0;
        let mut t = 0.0;
        let mut highest = f32::NEG_INFINITY;
        let mut fastest = 0.0f32;
        while rescue.has_car() {
            car.drive(&crate::car::DriverInput::default(), dt);
            crate::sim::step_car(&mut car, &terrain, dt);
            fly(&mut rescue, &mut car, &terrain, dt);
            t += dt;
            let carried = &car;
            highest = highest.max(carried.body.position.y);
            fastest = fastest.max(carried.body.velocity.length());
            assert!(t < 120.0, "never let go");
        }
        assert!(
            highest > car.body.position.y + LIFT_HEIGHT.0 - 1.0,
            "not lifted"
        );
        // Carried at its pace (a velocity off the path slid the tires when set down).
        assert!(fastest < 20.0, "carried at {fastest} m/s");
        let hottest = (car.corners.iter())
            .flat_map(|corner| corner.tread.surface)
            .fold(0.0f32, f32::max);
        assert!(hottest < 30.0, "tires at {hottest} °C");
        (t, car, to, facing)
    }

    #[test]
    fn a_rescued_car_is_set_down_a_way_along_the_road() {
        let terrain = Terrain::baked();
        let (spawn, yaw) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        let car = Car::spawn_at(CarSetup::default(), &terrain, spawn.x, spawn.y, yaw);
        let facing = Vec2::new(-maths::sin(yaw), -maths::cos(yaw));
        let nearest = terrain.drive_spot(spawn, facing).unwrap().0;
        let mut spots = Vec::new();
        for seed in 0..6 {
            let mut rescue = Rescue::default();
            rescue.press(ResetRule::Road, &car, &terrain, seed);
            let to = rescue.flight.as_ref().unwrap().end.xz();
            let apart = to.distance(nearest);
            assert!(
                (0.5 * ALONG_ROAD.0..ALONG_ROAD.1 + 0.5).contains(&apart),
                "set down {apart} m from the nearest spot"
            );
            spots.push(to);
        }
        assert!(
            spots.iter().any(|s| s.distance(spots[0]) > 1.0),
            "always the same spot"
        );
    }

    /// On a one-way road (motorway carriageways, slip roads) R sets the car down facing
    /// the legal way, whichever way it faced: on a carriageway on the hard shoulder (or the
    /// merge or exit lane in its place), on a slip road (one lane) in the middle.
    #[test]
    fn a_rescue_on_a_one_way_road_faces_the_legal_way() {
        use crate::terrain::RoadClass;
        use crate::traffic::network::lane_offset;
        let terrain = Terrain::baked();
        let length = |road: &crate::terrain::Road| road.along[road.along.len() - 1];
        let layouts = crate::lanes::Layouts::new(&terrain);
        let (mut carriageways, mut slips, mut swapped) = (0, 0, 0);
        for (r, road) in
            (terrain.roads.iter().enumerate()).filter(|(_, r)| r.for_cars() && r.oneway != 0)
        {
            let wide = lane_offset(road.width).is_some();
            let carriageway = road.class == RoadClass::Motorway && wide;
            if !(carriageway || !wide) || length(road) < 80.0 {
                continue;
            }
            // In the middle of the road, if that's the road nearest there (no other road
            // crossing it there).
            let i = (road.points.len() - 1) / 2;
            let p = road.points[i].lerp(road.points[i + 1], 0.5);
            let nearest = terrain.closest_on_road(p, crate::terrain::Road::for_cars);
            if !nearest.is_some_and(|(r, _, _)| std::ptr::eq(r, road))
                || !terrain.set_down_inside(p)
            {
                continue;
            }
            *if carriageway {
                &mut carriageways
            } else {
                &mut slips
            } += 1;
            let legal = (road.points[i + 1] - road.points[i]).normalize() * f32::from(road.oneway);
            for seed in 0..16 {
                // Facing the legal way and against it.
                let against = if seed % 2 == 0 { 1.0 } else { -1.0 };
                let yaw = maths::atan2(-legal.x * against, -legal.y * against);
                let car = Car::spawn_at(CarSetup::default(), &terrain, p.x, p.y, yaw);
                let mut rescue = Rescue::default();
                rescue.press(ResetRule::Road, &car, &terrain, seed);
                let flight = rescue.flight.as_ref().unwrap();
                let facing = Vec2::new(-maths::sin(flight.yaw), -maths::cos(flight.yaw));
                // The road's way and where it is across it at the spot.
                let (j, on) = (road.points.windows(2).enumerate())
                    .map(|(j, pair)| {
                        let (a, b) = (pair[0], pair[1]);
                        let t =
                            ((flight.to - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                        (j, a.lerp(b, t))
                    })
                    .min_by(|a, b| a.1.distance(flight.to).total_cmp(&b.1.distance(flight.to)))
                    .unwrap();
                let way =
                    (road.points[j + 1] - road.points[j]).normalize() * f32::from(road.oneway);
                assert!(
                    facing.dot(way) > 0.99,
                    "facing {facing} on a one-way road going {way} at {}",
                    flight.to
                );
                let right = (flight.to - on).dot(Vec2::new(-way.y, way.x));
                if carriageway {
                    // The shoulder's place as every road's layout has it: the middle of
                    // the shoulder, or of the merge or exit lane in its place.
                    let layout = layouts.get(r);
                    let along = road.along[j] + on.distance(road.points[j]);
                    let sign = f32::from(road.oneway);
                    let place = sign * layout.shoulder_place(road, along).unwrap();
                    let half = road.width_at(along) / 2.0;
                    assert!(
                        (right - place).abs() < 0.1 && right > half - 2.0,
                        "{right} m right of a {} m carriageway's middle at {}, the shoulder's \
                         place {place} m",
                        2.0 * half,
                        flight.to
                    );
                    let section = layout.section(road, along);
                    for (spec, lane) in layout.lanes.iter().zip(&section.lanes) {
                        let place = spec.shoulder() || spec.kind == Kind::Swap;
                        if place && lane.open > 0.999 {
                            assert!((right - sign * lane.middle).abs() < 0.1);
                            swapped += usize::from(!spec.shoulder());
                        }
                    }
                } else {
                    assert!(right.abs() < 0.1, "{right} m off a slip road's middle");
                }
            }
        }
        println!(
            "{carriageways} carriageways ({swapped} spots in a merge or exit lane), {slips} \
             one-lane one-way roads"
        );
        assert!(carriageways >= 2 && slips >= 4);
    }

    /// Called to carry a car 5 km away (the special rescue's, to a shop), it does so in
    /// `LONGEST_CARRY` (fast) and sets it down upright where it was to go.
    #[test]
    fn a_rescue_carries_the_car_a_long_way() {
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 0.0, 0.0);
        let to = Vec2::new(4000.0, -3000.0);
        let mut rescue = Rescue::default();
        rescue.call(&car, &terrain, to, 1.0);
        let dt = 1.0 / 120.0;
        let mut t = 0.0;
        while rescue.has_car() {
            car.drive(&crate::car::DriverInput::default(), dt);
            crate::sim::step_car(&mut car, &terrain, dt);
            fly(&mut rescue, &mut car, &terrain, dt);
            t += dt;
            assert!(t < 60.0, "never let go");
        }
        assert!(
            car.body.position.xz().distance(to) < 0.1,
            "let go at {}",
            car.body.position
        );
        assert!((car.body.rotation * Vec3::Y).y > 0.99, "not upright");
        // (Coming in, letting the cable down, lifting it and setting it down too.)
        assert!(t < LONGEST_CARRY + 20.0, "{t} s");
    }

    /// Quick travel 3 km away: up to its cruise height, across at `CRUISE_SPEED` (no
    /// faster, and in the time that takes from a hover to a hover), straight down, set
    /// down where it was to go facing its way, in neutral with the parking brake on; the
    /// time left it says at the call is how long it takes.
    #[test]
    fn quick_travel_flies_high_and_fast() {
        let terrain = Terrain::flat();
        let mut car = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 0.0, 0.0);
        let to = Vec2::new(2400.0, -1800.0);
        let distance = to.length();
        let mut rescue = Rescue::default();
        rescue.travel(&car, &terrain, to, 1.0);
        assert!(rescue.travelling());
        let expected = rescue.time_left().unwrap();
        let dt = 1.0 / 120.0;
        let (mut t, mut highest, mut fastest) = (0.0, f32::NEG_INFINITY, 0.0f32);
        // When it left its place across and when it got there.
        let (mut left, mut came) = (None, None);
        while rescue.has_car() {
            let away = crate::car::DriverInput {
                away: true,
                ..default()
            };
            car.drive(&away, dt);
            crate::sim::step_car(&mut car, &terrain, dt);
            fly(&mut rescue, &mut car, &terrain, dt);
            t += dt;
            let p = car.body.position;
            highest = highest.max(p.y);
            fastest = fastest.max(car.body.velocity.xz().length());
            if left.is_none() && p.xz().length() > 0.01 {
                left = Some(t);
            }
            if came.is_none() && p.xz().distance(to) < 0.01 {
                came = Some(t);
            }
            assert!(t < 200.0, "never let go");
        }
        let across = came.unwrap() - left.unwrap();
        let wanted = distance / CRUISE_SPEED + CRUISE_SPEED / CRUISE_ACCELERATION;
        // (Within the first and last centimetre speeding up and slowing down: 0.06 s each.)
        assert!(
            (across - wanted).abs() < 0.2,
            "{across} s across, {wanted} s wanted"
        );
        assert!(
            fastest < CRUISE_SPEED + 0.5 && fastest > CRUISE_SPEED - 0.5,
            "{fastest} m/s"
        );
        assert!(highest > CRUISE_HEIGHT, "{highest} m high at most");
        assert!((t - expected).abs() < 0.5, "{t} s, {expected} s expected");
        assert!(car.body.position.xz().distance(to) < 0.1);
        assert!((heading(car.body.rotation) - 1.0).abs() < 0.01);
        assert!(car.parking_brake && car.drivetrain.gear == 0);
    }

    /// The rescue changes nothing about the engine: running, it's set down running;
    /// stalled or switched off, it's set down so; blown, it stays blown.
    #[test]
    fn a_rescue_leaves_the_engine_as_it_was() {
        let terrain = Terrain::flat();
        let carried = |change: fn(&mut Car)| {
            let mut car = Car::spawn_at(CarSetup::default(), &terrain, 0.0, 0.0, 0.0);
            change(&mut car);
            let mut rescue = Rescue::default();
            rescue.call(&car, &terrain, Vec2::new(30.0, 0.0), 0.0);
            let dt = 1.0 / 120.0;
            let mut t = 0.0;
            while rescue.has_car() {
                let away = crate::car::DriverInput {
                    away: true,
                    ..default()
                };
                car.drive(&away, dt);
                crate::sim::step_car(&mut car, &terrain, dt);
                fly(&mut rescue, &mut car, &terrain, dt);
                t += dt;
                assert!(t < 60.0, "never let go");
            }
            car.drivetrain
        };
        let running = carried(|_| {});
        assert!(
            running.running && running.rpm > 500.0,
            "{} rpm",
            running.rpm
        );
        let stalled = carried(|car| car.drivetrain.running = false);
        assert!(!stalled.running && !stalled.switched_off() && stalled.rpm == 0.0);
        let off = carried(|car| car.drivetrain.switch_off());
        assert!(!off.running && off.switched_off());
        let blown = carried(|car| car.drivetrain.engine.damage.bearings = 1.0);
        let hardware = &CarSetup::default().engine.build.hardware;
        assert!(!blown.running && blown.engine.blown(hardware));
    }

    #[test]
    fn the_helicopter_takes_the_car_to_the_road() {
        let (near, car, to, facing) = rescue(15.0);
        assert!(car.body.position.xz().distance(to) < 0.1);
        assert!((car.body.rotation * Vec3::Y).y > 0.99, "not upright");
        assert!((heading(car.body.rotation) - facing).abs() < 0.01);
        assert!((8.0..12.0).contains(&near), "{near} s 15 m from the road");
        let (far, car, to, _) = rescue(100.0);
        assert!(car.body.position.xz().distance(to) < 0.1);
        assert!((20.0..25.0).contains(&far), "{far} s 100 m from the road");
    }
}
