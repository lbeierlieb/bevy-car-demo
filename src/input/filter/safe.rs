//! The driving mode Safe (`DrivingMode::Safe`), for keys and a pad: steering, gas and brake
//! share the grip the tires have right now, so holding everything down takes what grips and no
//! more (user's decision). It works the inputs alone and never brakes by itself nor lifts to
//! make a bend: too fast, the car runs wide.
//!
//! All it goes by is the car as the last step left it, no table a car and no state but the
//! controls themselves (`Controls::throttle`, `brake` and `steer`, which it moves from):
//!
//! - **Steering**: full push asks for the front tires' slip angle that gives `ON_THE_GAS` of
//!   their grip on the gas, `BRAKING` with the brake full on, all of it off both
//!   (`front_slip`); less as the rear nears its own grip (`REAR_NEAR`). Under it the
//!   countersteer help (`CountersteerHelp::Stable`), for what gets past that.
//! - **Gas**: no more than the driven tires have left beside what they hold sideways
//!   (`most_gas`), as the engine makes it at these revs in this gear (`Engine::opening_for`).
//! - **Lifting** in a bend the gas eases off (`LIFT_FALL`), and a touch stays on against the
//!   engine's braking while the rear is near its grip.
//! - **Brake**: no more than the axles have left (`most_brake`).

use super::*;
use crate::maths;
use crate::physics::drivetrain::{Differential, Drive, pedal_for};
use crate::physics::suspension::Corner;

/// The share of the front tires' grip a full push steers with, on the gas and with the brake
/// full on.
const ON_THE_GAS: f32 = 0.93;
const BRAKING: f32 = 0.7;
/// The share of their grip the driven tires are worked to, sideways and along together, in a
/// bend and straight on, and the braked ones.
const DRIVING_GRIP: f32 = 0.94;
const STRAIGHT_GRIP: f32 = 0.98;
const BRAKING_GRIP: f32 = 0.94;
/// The rear tires' slip angle, as a share of their peak, looked `REAR_AHEAD` (s) ahead by how
/// much faster the car turns than its path, from which the steering opens and where it has
/// opened by `REAR_OPENS` of its slip angle.
const REAR_NEAR: (f32, f32) = (0.6, 1.0);
const REAR_AHEAD: f32 = 0.12;
const REAR_OPENS: f32 = 0.5;
/// How much quicker the wheels turn while the countersteer help steadies a slide: as slowly as
/// at speed otherwise, they'd come back too late and swing the car the other way.
const STEADY_QUICKER: f32 = 3.0;
/// See `grips`: the least of the way, and the share of their grip the rears hold sideways from
/// which it's more and at which it's all.
const REAR_SWINGS: f32 = 0.3;
const REAR_FULL: (f32, f32) = (0.7, 0.95);
/// How much of the rear's grip is used sideways, from where the gas eases off slowly and a
/// touch of it stays, to where both are there in full.
const REAR_BUSY: (f32, f32) = (0.45, 0.75);
/// How fast the gas goes there when let go (shares of the pedal per second).
const LIFT_FALL: f32 = 1.5;
/// How fast the gas follows the grip: it closes in on it with these lags up and down (s), so it
/// neither jerks nor pulses with every bump and tap of the steering.
const GRIP_LAG: (f32, f32) = (0.4, 0.08);
/// Straight on it comes up with this lag; by how much of their grip the tires hold sideways, up
/// to which it's straight on and from which it's a bend.
const STRAIGHT_LAG: f32 = 0.1;
const BEND: (f32, f32) = (0.1, 0.35);
/// How fast an analogue pedal comes on at most (pedal travel per second).
const TRIGGER_RISE: f32 = 4.0;
/// Under this speed (m/s) the brake is the driver's alone: stopping, a wheel's slip and what
/// holds it mean little.
const BRAKE_FROM: f32 = 3.0;

/// The share of its peak slip angle (or ratio) at which a tire whose curve has the shape `c`
/// gives `force` of its grip.
pub(super) fn slip_for(force: f32, c: f32) -> f32 {
    let at = |force: f32| maths::tan(maths::asin(force) / c);
    at(force.clamp(0.0, 1.0)) / at(1.0)
}

/// What a wheel's tire has to give (N) and what it gives sideways and along.
#[derive(Clone, Copy, Default)]
struct Grip {
    most: f32,
    across: f32,
    along: f32,
}

impl Grip {
    fn of(corner: &Corner, peak: f32) -> Self {
        let Some(contact) = &corner.contact else {
            return Self::default();
        };
        let most = contact.patch.total_grip();
        // Past its peak a tire holds less sideways, but has nothing left for that.
        let slid = ramp(contact.tire.slip_angle.abs() / peak, (0.9, 1.2));
        let across = contact.tire.fy.abs();
        Self {
            most,
            across: across + slid * (most - across).max(0.0),
            along: contact.tire.fx,
        }
    }

    /// What it has left along (N), worked to `share` of its grip.
    fn left(&self, share: f32) -> f32 {
        let most = share * self.most;
        (most * most - self.across * self.across).max(0.0).sqrt()
    }
}

/// The wheels' tires. What the rears hold sideways swings to and fro with the car's yaw, and
/// the gas following it would keep that going: they're taken mostly at what they need in the
/// steady turn the fronts ask for (the two axles' moments even), `REAR_SWINGS` of the way to
/// what they hold now, and all of it as they come near their grip.
fn grips(car: &Car) -> [Grip; 4] {
    let mut grips = std::array::from_fn(|i| {
        let tire = &car.setup.axle(i < 2).tire;
        Grip::of(&car.corners[i], tire.peak_angle())
    });
    let [a, b, c, d]: &mut [Grip; 4] = &mut grips;
    let lever = -car.setup.front_z / car.setup.rear_z.max(0.1);
    let (needs, holds) = ((a.across + b.across) * lever, c.across + d.across);
    let slid = Motion::of(car);
    let slid = maths::atan2(slid.rear.abs(), slid.forward.abs().max(1.0));
    let slid = ramp(slid / car.setup.rear.tire.peak_angle(), REAR_NEAR);
    let most = (c.most + d.most).max(1.0);
    let swings = slid.max(ramp(holds / most, REAR_FULL)).max(REAR_SWINGS);
    let takes = needs + swings * (holds - needs);
    for rear in [c, d] {
        // (Shared by their loads.)
        rear.across = (takes * rear.most / most).min(rear.most);
    }
    grips
}

/// `filtered` in Safe.
pub(super) fn driven(input: DriverInput, asked: &Asked, car: &Car, dt: f32) -> DriverInput {
    let c = &car.controls;
    let grips = grips(car);
    let axle = |i: usize| {
        let [a, b] = [grips[i], grips[i + 1]];
        Grip {
            most: a.most + b.most,
            across: a.across + b.across,
            along: a.along + b.along,
        }
    };
    let [front, rear] = [axle(0), axle(2)];
    let share = |force: f32, grip: &Grip| (force.abs() / grip.most.max(1.0)).min(1.0);
    let rear_busy = ramp(share(rear.across, &rear), REAR_BUSY);

    // The brake: what's asked for, short of locking.
    let rolling = car.forward_speed().abs() > BRAKE_FROM;
    let most_brake = if rolling {
        most_brake(car, &grips)
    } else {
        1.0
    };
    let brake = pedal(
        c.brake,
        asked.brake.min(most_brake),
        true,
        KEY_BRAKE_RISE.max(if asked.brake_keys { 0.0 } else { TRIGGER_RISE }),
        KEY_BRAKE_FALL,
        dt,
    );

    // The gas: up to what the driven tires have left.
    let bend = ramp(
        share(front.across, &front).max(share(rear.across, &rear)),
        BEND,
    );
    let grip = STRAIGHT_GRIP + bend * (DRIVING_GRIP - STRAIGHT_GRIP);
    let most_gas = most_gas(car, &grips, grip);
    let gas = asked.throttle.min(most_gas);
    let braking = asked.brake > 0.0;
    let throttle = if gas >= c.throttle {
        let rise = if asked.throttle_keys {
            KEY_GAS_RISE
        } else {
            TRIGGER_RISE
        };
        // Coming back as the grip does, it's slower than the driver's own.
        let rise = if asked.throttle > most_gas {
            let lag = STRAIGHT_LAG + bend * (GRIP_LAG.0 - STRAIGHT_LAG);
            rise.min((gas - c.throttle) / lag)
        } else {
            rise
        };
        (c.throttle + rise * dt).min(gas)
    } else if braking {
        (c.throttle - KEY_GAS_FALL * dt).max(gas)
    } else if asked.throttle > most_gas {
        c.throttle - KEY_GAS_FALL.min((c.throttle - gas) / GRIP_LAG.1) * dt
    } else {
        // Let go: what holds the engine's braking off the rear stays while it's busy.
        let touch = rear_busy * self::most_gas(car, &grips, 0.0).min(most_gas);
        let fall = KEY_GAS_FALL + rear_busy * (LIFT_FALL - KEY_GAS_FALL);
        (c.throttle - fall * dt).max(gas.max(touch))
    };

    // The steering.
    let gas_on = asked.throttle;
    let braked = (asked.brake / most_brake.max(1e-3)).min(1.0);
    let steers = if braking {
        (1.0 - braked * braked).max(0.0).sqrt().max(BRAKING)
    } else {
        1.0 + (ON_THE_GAS - 1.0) * gas_on
    };
    // (What the fronts pull or brake with, as much as they're to: they swing past it.)
    let whole = if braking { BRAKING_GRIP } else { DRIVING_GRIP };
    let along = share(front.along, &front).min((whole * whole - steers * steers).max(0.0).sqrt());
    let slip = front_slip(car, steers, along);
    DriverInput {
        steer: steer(car, asked, slip, dt),
        throttle,
        brake,
        ..input
    }
}

/// The slip angle, as a share of their peak, at which the front tires give `share` of their
/// grip sideways while they give `along` of it driving or braking.
fn front_slip(car: &Car, share: f32, along: f32) -> f32 {
    let c = car.setup.front.tire.compound.c_lat;
    let both = maths::hypot(share, along).max(1e-3);
    slip_for(both.min(1.0), c) * share / both
}

/// Where a full push steers at `slip` of the front tires' peak slip angle: the keys and the
/// stick as ever otherwise, with the countersteer help under it.
fn steer(car: &Car, asked: &Asked, slip: f32, dt: f32) -> f32 {
    let setup = &car.setup;
    let push = asked.steer.unwrap_or(asked.steer_keys).clamp(-1.0, 1.0);
    let reach = asked.stick.map_or(KEY_SLIP, |stick| stick.reach.max(0.0));
    let lock = setup.max_steer.max(1e-3);
    let motion = Motion::of(car);
    // How near its grip the rear is, in a moment.
    let fast = motion.forward > 2.0 * KEY_WINDOW_SPEED;
    let sticks = asked.stick.is_some();
    let near = if fast && push != 0.0 {
        let towards = push.signum();
        let angle = maths::atan2(-towards * motion.rear, motion.forward);
        let ahead = angle + REAR_AHEAD * towards * motion.excess(car);
        ramp(ahead / setup.rear.tire.peak_angle(), REAR_NEAR)
    } else {
        0.0
    };
    let slip = slip * (1.0 - REAR_OPENS * near);
    let (middle, half) = slip_window(setup, &car.body, reach * slip);
    let (_, free) = key_window(setup, &car.body, false);
    // Let go, the wheels follow where the front axle goes, into a slide too; a stick's as well,
    // the more the less it's pushed.
    let within = free + push.abs() * (half - free);
    let (low, high) = ((middle - within) / lock, (middle + within) / lock);
    let mut target = if sticks {
        (push.abs() * (middle + push.signum() * half) / lock).clamp(low, high)
    } else {
        push.clamp(low, high)
    };
    if !target.is_finite() {
        target = 0.0;
    }
    let mut quicker = 1.0;
    if let Some((share, steady)) = steadying(car, push, CountersteerHelp::Stable, true) {
        quicker += share * (STEADY_QUICKER - 1.0);
        let (middle, half) = slip_window(setup, &car.body, reach);
        let steady = steady.clamp(middle - half, middle + half) / lock;
        target += share * (steady.clamp(-1.0, 1.0) - target);
    }
    match &asked.stick {
        Some(stick) => turned_by_stick(car, target.clamp(-1.0, 1.0), stick, quicker * dt),
        None => turned_by_keys(car, target, middle, quicker * dt),
    }
}

/// The most torque (N·m) an axle's two wheels take, `left` (N) each at the tires of `radius`,
/// through `differential`: both take what the weaker one does, and the stronger one what's
/// moved across besides.
fn through(differential: &Differential, left: [f32; 2], radius: f32) -> f32 {
    // (How far apart the wheels turn as it takes hold, rad/s.)
    const APART: f32 = 5.0;
    let [weak, strong] = [left[0].min(left[1]), left[0].max(left[1])].map(|f| f * radius);
    let moved = differential.transfer(APART, 0.0, 2.0 * weak);
    (2.0 * weak + 2.0 * moved).min(weak + strong)
}

/// How fast the driven wheels would speed up (rad/s²) with `torque` (N·m) on them: by that and
/// by what the other tires do to the car now.
fn gains(car: &Car, torque: f32) -> f32 {
    let setup = &car.setup;
    let ahead = car.body.rotation * Vec3::NEG_Z;
    let shares = setup.engine.drive.shares();
    let others: f32 = (car.corners.iter().zip(shares))
        .filter_map(|(corner, driven)| Some((corner.contact.as_ref()?, driven > 0.0)))
        .map(|(c, driven)| c.force.dot(ahead) - if driven { c.tire.fx } else { 0.0 })
        .sum();
    let radius = setup.rear.tire.radius;
    let unsprung: f32 = setup.corners.iter().map(|c| c.unsprung_mass).sum();
    ((torque / radius + others) / (car.body.mass + unsprung) / radius).max(0.0)
}

/// The gas pedal at which the driven tires work at `share` of their grip, with what they hold
/// sideways (none: at which the engine neither drives nor brakes the car). 1 where nothing
/// limits it: out of gear, or slow and slipping its clutch.
fn most_gas(car: &Car, grips: &[Grip; 4], share: f32) -> f32 {
    let (setup, drivetrain) = (&car.setup, &car.drivetrain);
    let engine = &setup.engine;
    let ratio = engine.ratio(drivetrain.gear).abs();
    let Some(drive) = drivetrain.drive(engine).filter(|_| ratio > 0.0) else {
        return if share > 0.0 { 1.0 } else { 0.0 };
    };
    if !drivetrain.running {
        return if share > 0.0 { 1.0 } else { 0.0 };
    }
    let takes = [0, 1].map(|axle| {
        let left = [0, 1].map(|side| grips[2 * axle + side].left(share));
        let radius = setup.axle(axle == 0).tire.radius;
        through(&engine.differentials[axle], left, radius)
    });
    let takes = match drive {
        Drive::Front => takes[0],
        Drive::Rear => takes[1],
        Drive::All { front } => {
            // What the centre coupling can move from the axle that runs out first.
            let limit = |axle: usize, share: f32| {
                let other = takes[1 - axle];
                if share <= 0.0 {
                    f32::INFINITY
                } else {
                    let own = takes[axle] / share;
                    let spare = (other - own * (1.0 - share)).max(0.0);
                    own + spare.min(engine.centre.limit)
                }
            };
            limit(0, front).min(limit(1, 1.0 - front))
        }
    };
    let gains = if share > 0.0 { gains(car, takes) } else { 0.0 };
    // (Speeding up, the engine's own inertia takes some of what it makes.)
    pedal_giving(car, takes, |ratio| {
        engine.build.hardware.inertia * ratio * gains
    })
}

/// The gas pedal at which the engine, in its gear and with its clutch closed, turns the driven
/// wheels with `takes` (N·m, all together) and has `own` left over for itself (N·m at the
/// crank, by the ratio it turns them through).
pub(super) fn pedal_giving(car: &Car, takes: f32, own: impl Fn(f32) -> f32) -> f32 {
    let (engine, drivetrain) = (&car.setup.engine, &car.drivetrain);
    let turns = driven_turn(car);
    let ratio = engine.ratio(drivetrain.gear).abs();
    // (The converter's multiplication, by how far its turbine is behind.)
    let mut multiplied = 1.0;
    if let Some(converter) = engine.automatic
        && !converter.dual_clutch
    {
        let behind = engine.rpm_in(drivetrain.gear, turns) / drivetrain.rpm.max(1.0);
        let caught = (behind / converter.coupling).clamp(0.0, 1.0);
        multiplied = converter.stall_ratio + (1.0 - converter.stall_ratio) * caught;
    }
    let pedal = |ratio: f32, rpm: f32| {
        let torque = takes / (ratio * multiplied) + own(ratio);
        pedal_for((drivetrain.engine).opening_for(&engine.build, rpm, torque))
    };
    let gas = pedal(ratio, drivetrain.rpm);
    // An automatic kicks down past some gas: short of that where the gear below would have to
    // give it back, or it would hunt between the two.
    match drivetrain.kickdown(engine, turns) {
        Some((gear, short)) if gas > short => {
            pedal(engine.ratio(gear).abs(), engine.rpm_in(gear, turns)).max(short)
        }
        _ => gas,
    }
}

/// How fast the driven wheels turn (rad/s), as the engine's side sees them.
pub(super) fn driven_turn(car: &Car) -> f32 {
    let shares = car.setup.engine.drive.shares();
    (0..4).map(|i| shares[i] * car.corners[i].omega).sum()
}

/// The brake pedal at which neither axle brakes harder than its tires have grip for, with
/// what they hold sideways.
fn most_brake(car: &Car, grips: &[Grip; 4]) -> f32 {
    let setup = &car.setup;
    let bias = [setup.brake_bias, 1.0 - setup.brake_bias];
    let most = [0, 1].map(|axle| {
        let wheels = [2 * axle, 2 * axle + 1];
        let left: f32 = wheels.iter().map(|&i| grips[i].left(BRAKING_GRIP)).sum();
        let holds: f32 = (wheels.iter())
            .filter(|&&i| setup.corners[i].braked)
            .map(|&i| car.corners[i].brake.grip(&setup.brakes[axle]) / 2.0)
            .sum();
        let full = setup.brake_torque * bias[axle] * holds / setup.axle(axle == 0).tire.radius;
        left / full.max(1.0)
    });
    most[0].min(most[1]).clamp(0.0, 1.0)
}
