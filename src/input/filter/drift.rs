//! The driving mode Drift (`DrivingMode::Drift`), for keys and a pad: the player says where to go
//! and how deep, the game works the front wheels and the gas so that the tail stays out there.
//! All of it by inputs, from the car as the last step left it; no grip is made up.
//!
//! - What's wanted (`Drifting`, the game's side only, never sent): a drift starts with the
//!   steering well over on the gas, up to `STARTS_BELOW`; faster only a tail that's already out
//!   is taken up. How deep is the trigger's, or grows and shrinks with a gas key. It ends with
//!   the steering let go, turned across or the brake; without gas it shrinks away.
//! - The front wheels (`steer`): the angle still missing says how fast the tail is to move, that
//!   how hard the car is to be turned, and the fronts give what the rears don't.
//! - The gas (`gas`): the rears spin so that their force points ahead by the share that keeps the
//!   speed on the arc the steering asks for, more while the tail isn't out yet. Where that alone
//!   doesn't bring it out, the handbrake flicks once.
//! - With no drift wanted, or a car that can't hold one, it's Safe underneath (`safe`), and a
//!   slide that's left is steered straight. Front-wheel drive never starts one.

use super::safe::{self, driven_turn, pedal_giving, slip_for};
use super::*;
use crate::maths;
use crate::physics::drivetrain::Drive;
use crate::physics::suspension::Corner;

/// The rear axle's slip angle (rad) held with the lightest gas and with all of it; the speed
/// (m/s) from which the deep one shrinks as one over it, so that it stays to be caught, and how
/// much of it the lightest is at most.
const ANGLES: (f32, f32) = (0.2, 0.52);
const ANGLE_SPEED: f32 = 15.0;
const LIGHTEST: f32 = 0.75;

/// The gas from which a drift is wanted.
const GAS_FROM: f32 = 0.1;
/// How far the stick is over for a drift to start, and to go on.
const OVER: (f32, f32) = (0.75, 0.15);
/// How long (s) a stick and a key are held over with the gas on before one starts.
const HELD: (f32, f32) = (0.2, 0.3);
/// The speed (m/s: 110 km/h) up to which the mode starts a drift by itself: that it
/// starts none from somewhere between 100 and 130 km/h on is agreed with the user, 110 is Claude's
/// choice. Faster it drives as in Safe, a key held or the stick fully over too, and only takes up a
/// slide that's there: the player's handbrake's, or one the road gave.
const STARTS_BELOW: f32 = 110.0 / 3.6;
/// How far out (rad) the tail is at most on the other side.
const STRAIGHT: f32 = 0.02;
/// The least it rolls ahead for one (m/s).
const ROLLS: f32 = 2.0;

/// How fast the depth follows an analogue trigger (its travel per second), and grows and
/// shrinks with a gas key held and let go; where a key starts it.
const FOLLOWS: f32 = 3.0;
const GROWS: f32 = 0.8;
const SHRINKS: f32 = 0.8;
const KEY_STARTS: f32 = 0.3;

/// The flick of the handbrake that starts a drift: how long (s) the gas is given to do it alone,
/// the most it's pulled (s), and the speed it's pulled from (m/s).
const FLICK_AFTER: f32 = 0.4;
const FLICK_MOST: f32 = 0.4;
const FLICK_FROM: f32 = 6.0;
/// How far ahead (s) the tail is looked at for that, by how fast it's moving.
const SOON: f32 = 0.12;
/// How long (s) a drift has to come out, and how much deeper a trigger tries again.
const GIVES_UP: f32 = 1.2;
const DEEPER: f32 = 0.25;

/// Where no drift is wanted: how far the tail is out (shares of the rear tires' peak slip angle),
/// steered into it and not, and how much faster than its path the car turns (rad/s), from which it's
/// brought in and by which wholly; less is Safe's.
const SLIDES: (f32, f32) = (0.6, 1.1);
const LET_GO: (f32, f32) = (0.1, 0.3);
const SWINGS: (f32, f32) = (0.3, 0.6);
/// How much of the gas goes meanwhile.
const EASES: f32 = 0.4;

/// How fast the angle closes in on the one wanted (1/s), and the most it moves (rad/s).
const CLOSES: f32 = 3.0;
const MOVES: f32 = 1.1;
/// How far ahead (s) the tail is looked at while it's brought in, by how fast it's moving.
const SETTLES: f32 = 0.15;
/// How fast the car's turning closes in on what that takes (1/s).
const TURNS: f32 = 7.0;
/// The most of their grip the fronts steer with.
const FRONTS: f32 = 0.97;
/// How fast the front wheels turn at most (full locks per second), and the lag (s) they follow
/// with, so the tires' force jumping about doesn't shake them.
const HANDS: f32 = 3.0;
const HANDS_LAG: f32 = 0.05;

/// How hard the rears push ahead against sideways, as a share of what keeps the speed in the
/// slide: with the stick fully over and hardly.
const PUSHES: (f32, f32) = (0.85, 2.0);
/// How much harder while the tail isn't out yet, at none of the angle.
const BREAKS: f32 = 2.5;
/// How far ahead (s) the tail is looked at for that, by how fast it's moving: the engine and
/// the wheels take their time.
const AHEAD: f32 = 0.2;
/// The share of the fronts' grip they push with at most, where the engine turns them too: they
/// steer with the rest.
const FRONTS_PUSH: f32 = 0.6;
/// How fast the wheels' spin closes in on the one wanted (1/s).
const SPINS: f32 = 6.0;
/// How fast the gas pedal moves at most (its travel per second).
const PEDAL: f32 = 6.0;

/// How far a drift has come.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drifting {
    /// The way steered (1 left, -1 right), and how long it has been with the gas on (s).
    side: f32,
    held: f32,
    /// One is wanted that way, how deep (0 to 1).
    on: bool,
    depth: f32,
    /// Its handbrake is pulled, and has been for so long (s).
    pulling: bool,
    pulled: f32,
    /// The car couldn't hold one so deep: none is started till the gas is let go or deeper.
    failed: Option<f32>,
}

impl Drifting {
    /// Whether one is wanted.
    pub fn on(&self) -> bool {
        self.on
    }

    /// The rear axle's slip angle wanted (rad, positive the tail out in a left turn).
    fn angle(&self, speed: f32) -> f32 {
        if !self.on {
            return 0.0;
        }
        let deep = ANGLES.1 * (ANGLE_SPEED / speed.max(ANGLE_SPEED));
        let light = ANGLES.0.min(LIGHTEST * deep);
        self.side * (light + self.depth * (deep - light))
    }

    /// It a step of `dt` on, with what's `asked` for in `car`.
    pub fn next(mut self, asked: &Asked, car: &Car, dt: f32) -> Self {
        let keys = asked.steer.is_none();
        let push = asked.steer.unwrap_or(asked.steer_keys);
        let side = if push.abs() > OVER.1 {
            push.signum()
        } else {
            0.0
        };
        if side != self.side || asked.brake > 0.0 {
            self = Self {
                side,
                depth: self.depth,
                ..default()
            };
        }
        let gas = asked.throttle > GAS_FROM;
        let motion = Motion::of(car);
        let peak = car.setup.rear.tire.peak_angle();
        let out = side * (tail(&motion) + SOON * motion.excess(car));
        // Fast, and with front-wheel drive, it only holds a tail that's out.
        let may_start = car.setup.engine.drive != Drive::Front && motion.speed < STARTS_BELOW;
        if !gas || self.failed.is_some_and(|depth| self.depth > depth + DEEPER) {
            self.failed = None;
        }
        if self.on {
            self.held += dt;
            self.on = gas || (asked.throttle_keys && self.depth > 0.0);
            // The car can't hold one (all-wheel drive on a dry road, or fast): it drives on in
            // Safe till the driver asks anew.
            if self.held > GIVES_UP && !self.pulling && out < 0.5 * peak {
                self.on = false;
                self.failed = Some(self.depth);
            }
        } else if side != 0.0 && gas && push.abs() >= OVER.0 && asked.brake == 0.0 {
            self.held += dt;
            let starts = may_start
                && self.failed.is_none()
                // (Changing sides, once it's straight: a countersteer until then ends it.)
                && side * tail(&motion) > -STRAIGHT;
            let least = if keys { HELD.1 } else { HELD.0 };
            let held = self.held >= least;
            let slides = side * tail(&motion) > peak || car.controls.handbrake > 0.0;
            self.on = starts && held || slides;
            if self.on {
                self.held = self.held.min(least);
                self.pulled = 0.0;
            }
            if self.on && asked.throttle_keys {
                self.depth = self.depth.max(KEY_STARTS);
            }
        } else {
            self.held = 0.0;
        }
        if asked.throttle_keys {
            self.depth += dt * if self.on && gas { GROWS } else { -SHRINKS };
        } else {
            let to = ramp(asked.throttle, (GAS_FROM, 1.0));
            self.depth += (to - self.depth).clamp(-FOLLOWS * dt, FOLLOWS * dt);
        }
        self.depth = self.depth.clamp(0.0, 1.0);
        self.on &= motion.forward > ROLLS;
        // The handbrake, once, where the gas alone doesn't bring the tail out.
        let wanted = self.side * self.angle(motion.speed);
        if self.pulling {
            self.pulled += dt;
            // (Further where the fronts pull the car straight again.)
            let enough = match car.setup.engine.drive {
                Drive::All { front } if front >= 0.5 => wanted,
                _ => wanted.min(1.3 * peak),
            };
            self.pulling = self.on && self.pulled < FLICK_MOST && out < enough;
        } else if self.on && self.pulled == 0.0 && self.held > FLICK_AFTER {
            self.pulling = may_start && out < 0.8 * wanted.min(peak) && motion.forward > FLICK_FROM;
            if !self.pulling {
                self.pulled = FLICK_MOST;
            }
        }
        self
    }
}

/// How far out the tail is (rad, the rear axle's slip angle; positive in a left turn).
fn tail(motion: &Motion) -> f32 {
    maths::atan2(-motion.rear, motion.forward.max(1.0))
}

/// `filtered` in Drift.
pub(super) fn driven(
    input: DriverInput,
    asked: &Asked,
    drifting: &Drifting,
    car: &Car,
    dt: f32,
) -> DriverInput {
    let safe = safe::driven(input, asked, car, dt);
    let motion = Motion::of(car);
    let (tail, excess) = (tail(&motion), motion.excess(car));
    let peak = car.setup.rear.tire.peak_angle();
    // How much of it is the drift's: all where one is wanted, else as far as the car slides.
    // (Let go or countersteered it's to come quite straight.)
    let from = if drifting.side * tail <= 0.0 {
        LET_GO
    } else {
        SLIDES
    };
    let slides = ramp(tail.abs() / peak, from).max(ramp(excess.abs(), SWINGS));
    let share = if drifting.on { 1.0 } else { slides } * ramp(motion.forward, (3.0, 6.0));
    if share == 0.0 {
        return safe;
    }
    let wanted = drifting.angle(motion.speed);
    let steer = steer(car, wanted, tail, excess, dt);
    let pulled = drifting.pulling || input.handbrake_held || input.handbrake.unwrap_or(0.0) > 0.0;
    let fronts_only = car.setup.engine.drive == Drive::Front;
    let mut throttle = safe.throttle;
    if !fronts_only {
        // (No traction control: the tail brought in, the gas gives way.)
        throttle *= 1.0 - EASES * share;
    }
    if drifting.on && !fronts_only {
        let push = asked.steer.unwrap_or(asked.steer_keys).abs().min(1.0);
        let gas = if pulled {
            revs(car, &motion)
        } else {
            gas(car, &motion, push, wanted, (tail, excess))
        };
        let now = car.controls.throttle;
        throttle = now + (gas - now).clamp(-PEDAL * dt, PEDAL * dt);
    }
    DriverInput {
        steer: safe.steer + share * (steer - safe.steer),
        throttle,
        // (The rears locked would stall the engine.)
        clutch: if drifting.on && pulled {
            Some(1.0)
        } else {
            input.clutch
        },
        handbrake: if drifting.pulling {
            Some(1.0)
        } else {
            input.handbrake
        },
        ..safe
    }
}

/// The gas pedal that keeps the engine turning a little faster than the wheels will, its clutch
/// open.
fn revs(car: &Car, motion: &Motion) -> f32 {
    let wheels = motion.forward / car.setup.rear.tire.radius;
    let turns = car.setup.engine.rpm_in(car.drivetrain.gear, wheels);
    if car.drivetrain.rpm < 1.1 * turns {
        0.4
    } else {
        0.0
    }
}

/// Where the front wheels bring the tail from `tail` to `wanted` (rad), the car turning
/// `excess` faster than its path: with the sideways force that turns the car so, beside what
/// the rears turn it with now.
fn steer(car: &Car, wanted: f32, tail: f32, excess: f32, dt: f32) -> f32 {
    let setup = &car.setup;
    // (Brought in, it's looked at ahead, so it doesn't swing over.)
    let soon = if wanted == 0.0 { SETTLES * excess } else { 0.0 };
    let moves = (CLOSES * (wanted - tail - soon)).clamp(-MOVES, MOVES);
    let turns = TURNS * (moves - excess) * setup.inertia.y;
    let up = car.body.rotation * Vec3::Y;
    let mut rears = 0.0;
    let mut fronts = 0.0;
    for corner in &car.corners {
        let Some(contact) = &corner.contact else {
            continue;
        };
        if corner.front {
            fronts += contact.patch.total_grip();
        } else {
            rears += (contact.point - car.body.position)
                .cross(contact.force)
                .dot(up);
        }
    }
    let force = (turns - rears) / -setup.front_z;
    let share = (force / fronts.max(1.0)).clamp(-FRONTS, FRONTS);
    let tire = &setup.front.tire;
    let slip = share.signum() * slip_for(share.abs(), tire.compound.c_lat) * tire.peak_angle();
    let (middle, _) = slip_window(setup, &car.body, 0.0);
    let target = ((middle + slip) / setup.max_steer.max(1e-3)).clamp(-1.0, 1.0);
    let now = car.controls.steer;
    if !target.is_finite() {
        return now;
    }
    now + ((target - now) * (dt / HANDS_LAG).min(1.0)).clamp(-HANDS * dt, HANDS * dt)
}

/// The gas pedal that has the rears push the car on along the arc `push` asks for, its tail
/// `tail` out of the `wanted` (rad).
fn gas(car: &Car, motion: &Motion, push: f32, wanted: f32, (tail, excess): (f32, f32)) -> f32 {
    let setup = &car.setup;
    let engine = &setup.engine;
    let tire = &setup.rear.tire;
    let out = wanted.signum() * tail;
    let soon = out + AHEAD * wanted.signum() * excess;
    let short = ((wanted.abs() - soon) / wanted.abs().max(0.05)).clamp(-1.0, 1.0);
    // Ahead against sideways: what keeps the speed in the slide (the rears' drag and about the
    // fronts'), by the stick; more to bring the tail out, less to bring it back.
    let keeps = maths::tan(out.clamp(0.0, 1.0)) + 0.15;
    let arc = keeps * (PUSHES.1 + push * (PUSHES.0 - PUSHES.1));
    let ahead = if short > 0.0 {
        arc + BREAKS * short
    } else {
        arc * (1.0 + short)
    };
    // The wheels' slip that points the tires' force so.
    let across = maths::tan(out.clamp(0.07, 1.0)) / tire.peak_angle();
    let slip = ahead * across * tire.compound.peak_ratio;
    let ratio = engine.ratio(car.drivetrain.gear).abs();
    if ratio == 0.0 || !car.drivetrain.running {
        return 0.0;
    }
    let most = 0.96 * engine.redline_rpm() / engine.rpm_in(car.drivetrain.gear, 1.0).max(1e-3);
    let spin = (motion.forward * (1.0 + slip) / tire.radius).min(most);
    let grip = |corners: &[Corner]| -> f32 {
        (corners.iter().filter_map(|corner| corner.contact.as_ref()))
            .map(|contact| contact.patch.total_grip())
            .sum()
    };
    let rears = 0.95 * grip(&car.corners[2..]) * ahead / maths::hypot(ahead, 1.0) * tire.radius;
    let takes = match engine.drive {
        Drive::All { front } => {
            // (What the centre coupling moves with the pedal down comes on top.)
            let moved = engine.centre.preload;
            let front = front + if front >= 0.5 { -moved } else { moved };
            let fronts = FRONTS_PUSH * grip(&car.corners[..2]) * setup.front.tire.radius;
            let rears = rears / (1.0 - front).max(0.1);
            if front >= 0.5 {
                rears.min(fronts / front)
            } else {
                rears
            }
        }
        _ => rears,
    };
    // (The fronts are to grip, where they're the ones turned directly.)
    let faster = match engine.drive {
        Drive::All { front } if front >= 0.5 => 0.0,
        _ => SPINS * (spin - driven_turn(car)),
    };
    pedal_giving(car, takes, |ratio| {
        (engine.build.hardware.inertia + engine.wheel_inertia / (ratio * ratio)) * ratio * faster
    })
}
