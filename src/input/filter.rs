//! The controls' filter: what the driver's inputs ask for (`Asked`) to the steering and
//! pedals the step's input carries (`filtered`). It runs on the game's side only, every
//! fixed step before the car is driven (`car::take_input`), from the predicted car as it
//! is then; the server, the prediction and replays only apply what it gave (user's
//! decision: no input filtering in the physics).
//!
//! Keys and buttons: gas and brake ramp in (`KEY_GAS_RISE`), steering turns gradually,
//! slower the faster the car goes, and the front wheels stay within the slip window
//! (`key_window`). A pad's stick steers by the profile's `StickMode`. A force feedback
//! wheel and analogue pedals go through as they are.

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::prelude::*;

use crate::car::{Car, CarSetup, DriverInput};
use crate::physics::rigid_body::RigidBody;

/// How fast the keys turn the front wheels towards full lock, in full locks per second,
/// standing; falling with the speed, to half at `KEY_STEER_HALF` (m/s): a tap at speed
/// only nudges the wheels.
pub const KEY_STEER_RATE: f32 = 1.0;
pub const KEY_STEER_HALF: f32 = 15.0;
/// How fast they come back towards the middle (released, or steering the other way),
/// falling less with the speed (half at `KEY_RETURN_HALF`), so letting go straightens the
/// car quickly.
pub const KEY_STEER_RETURN_RATE: f32 = 2.5;
pub const KEY_RETURN_HALF: f32 = 30.0;
/// Gas on a key or button comes in gradually, as key steering turns the wheels: rising at
/// this rate (pedal travel per second: full in 0.4 s; the gear's limit from the profile's
/// `throttle_by_gear` sooner, see `DriverInput::take`) and falling at `KEY_GAS_FALL` (off
/// in 0.12 s). An analogue pedal works directly.
pub const KEY_GAS_RISE: f32 = 2.5;
pub const KEY_GAS_FALL: f32 = 8.0;
/// The brake on a key or button: full in a quarter second, off in a tenth.
pub const KEY_BRAKE_RISE: f32 = 4.0;
pub const KEY_BRAKE_FALL: f32 = 10.0;

/// How far key-steered front wheels may point off the way the front axle goes, as a share
/// of the front tires' peak slip angle (`TireParams::peak_angle`: 10–11° on street
/// tires): a held key turns them to the most grip, not past it.
pub const KEY_SLIP: f32 = 1.0;
/// With no key held, the share of that they may: let go, the wheels point nearly where
/// the front axle goes, as a loose wheel's caster turns it, and so countersteer by
/// themselves (at the window's edge, `1.0`, they'd still pull into the slide at the most
/// grip: a rear-drive car spun).
pub const KEY_FREE_SLIP: f32 = 0.25;
/// Under this speed of the front axle (m/s) the slip window opens up (by a radian for
/// every m/s less): standing, the way it goes means nothing, and at walking pace it goes
/// where the wheels point anyway.
pub const KEY_WINDOW_SPEED: f32 = 3.0;

/// How a stick (any steering axis but the force feedback wheel's) turns the front wheels:
/// a profile's choice, to try them out (user's decision).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StickMode {
    /// As a wheel: the stick's push (after its curve) is the share of full lock.
    Direct,
    /// Less lock the faster the car goes (half at `STICK_SPEED_HALF`), rate-limited.
    SpeedScaled,
    /// As a wheel, but never past the slip window's edge (the most grip; the window
    /// moves with the way the front axle goes, so a slide pushes the wheels the other
    /// way), rate-limited.
    GripLimited,
    /// The stick moves the wheels across the slip window: full push at the most grip
    /// either side of where the front axle goes, the middle (by the profile's `centre`)
    /// where it goes, so let go they countersteer by themselves; rate-limited.
    #[default]
    SlipWindow,
}

impl StickMode {
    pub const ALL: [StickMode; 4] = [
        StickMode::Direct,
        StickMode::SpeedScaled,
        StickMode::GripLimited,
        StickMode::SlipWindow,
    ];

    /// Its name for people.
    pub fn name(self) -> &'static str {
        match self {
            StickMode::Direct => "Direct",
            StickMode::SpeedScaled => "Less with speed",
            StickMode::GripLimited => "Limited to grip",
            StickMode::SlipWindow => "Across the grip",
        }
    }

    /// Its word in `wheel.cfg`.
    pub fn key(self) -> &'static str {
        match self {
            StickMode::Direct => "direct",
            StickMode::SpeedScaled => "speed",
            StickMode::GripLimited => "grip",
            StickMode::SlipWindow => "window",
        }
    }
}

/// A profile's stick steering: the mode and its settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickSteering {
    pub mode: StickMode,
    /// How fast the front wheels may turn away from the middle, standing, in full locks
    /// per second (every mode but Direct); as with keys, slower the faster the car goes
    /// (half at `KEY_STEER_HALF`), and coming back quicker (`KEY_STEER_RETURN_RATE` to
    /// `KEY_STEER_RATE`, half at `KEY_RETURN_HALF`).
    pub rate: f32,
    /// Slip window: where the wheels point with the stick in the middle, as a share of
    /// the way from straight (0) to where the front axle goes (1, a loose wheel's
    /// caster: countersteering by itself in a slide).
    pub centre: f32,
    /// The stick's dead zones (shares of its travel, every mode): around the middle,
    /// radial (the whole stick's push, its other axis too, so pushing ahead doesn't
    /// steer), and at the rim, so full lock comes before the stick's end (`stick_push`).
    pub deadzone: f32,
    pub outer: f32,
}

/// The range of `StickSteering::rate` (locks per second).
pub const STICK_RATES: std::ops::RangeInclusive<f32> = 0.5..=10.0;
/// The most `StickSteering::deadzone` and `outer` may be.
pub const STICK_MOST_DEADZONE: f32 = 0.3;
pub const STICK_MOST_OUTER: f32 = 0.2;

/// A stick's steering push from its axes, `x` (steering, -1 right to 1 left) and `y`
/// (its other axis, 0 if it has none), past the dead zones: the whole push (radial) less
/// `deadzone`, stretched so `1 - outer` is full, shared out as `x` is of it.
pub fn stick_push(x: f32, y: f32, deadzone: f32, outer: f32) -> f32 {
    let push = x.hypot(y);
    let span = (1.0 - deadzone - outer).max(1e-3);
    if !push.is_finite() || push <= deadzone {
        return 0.0;
    }
    let past = ((push - deadzone) / span).min(1.0);
    (x / push * past).clamp(-1.0, 1.0)
}

impl Default for StickSteering {
    fn default() -> Self {
        Self {
            mode: StickMode::default(),
            rate: 1.0,
            centre: 0.75,
            deadzone: 0.08,
            outer: 0.05,
        }
    }
}

/// Less with speed: the speed (m/s) at which a full push gives half the lock (at
/// 100 km/h 0.3 of it, about where a held key settles).
pub const STICK_SPEED_HALF: f32 = 12.0;
/// Across the grip: under this speed (m/s) the stick's reach widens towards full lock
/// and its middle towards straight, as on a wheel (slow, the slip window means little).
pub const STICK_FADE_SPEED: f32 = 10.0;

/// Steering and pedals as the driver's controls ask for them, before the filter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Asked {
    /// Steering by an axis, -1 (right) to 1 (left) of full lock, after its curve.
    pub steer: Option<f32>,
    /// That axis is a stick (not the force feedback wheel's): how it steers.
    pub stick: Option<StickSteering>,
    /// Steering by keys or buttons: -1 (right), 0 or 1 (left), to turn towards.
    pub steer_keys: f32,
    /// The pedals (a throttle on keys already limited for the gear).
    pub throttle: f32,
    pub brake: f32,
    /// Gas and brake come from keys or buttons: they ramp.
    pub throttle_keys: bool,
    pub brake_keys: bool,
}

/// `input` with the steering and pedals `asked` for, filtered for a step of `dt` from
/// `car` as it is before the step (its controls the last step's). Without a car (the
/// server has ours), what's asked for goes through as it is, keys at full.
pub fn filtered(input: DriverInput, asked: &Asked, car: Option<&Car>, dt: f32) -> DriverInput {
    let Some(car) = car else {
        return DriverInput {
            steer: asked.steer.unwrap_or(asked.steer_keys),
            throttle: asked.throttle,
            brake: asked.brake,
            ..input
        };
    };
    let c = &car.controls;
    DriverInput {
        steer: match (asked.steer, asked.stick) {
            (Some(push), Some(stick)) => stick_steer(car, push, &stick, dt),
            // A steering wheel turns the front wheels directly, at a fixed ratio.
            (Some(steer), None) => steer,
            (None, _) => key_steer(car, asked.steer_keys, dt),
        },
        throttle: ramp(
            c.throttle,
            asked.throttle,
            asked.throttle_keys,
            KEY_GAS_RISE,
            KEY_GAS_FALL,
            dt,
        ),
        brake: ramp(
            c.brake,
            asked.brake,
            asked.brake_keys,
            KEY_BRAKE_RISE,
            KEY_BRAKE_FALL,
            dt,
        ),
        ..input
    }
}

/// A pedal's position `now` one step of `dt` on towards `to`: on keys, rising at `rise`
/// and falling at `fall` (per second); otherwise there at once.
fn ramp(now: f32, to: f32, keys: bool, rise: f32, fall: f32, dt: f32) -> f32 {
    if keys {
        now + (to - now).clamp(-fall * dt, rise * dt)
    } else {
        to
    }
}

/// Where the keys (`keys`: -1, 0 or 1) turn `car`'s front wheels in a step of `dt`.
/// Rate-limited like turning a real wheel, the slower the faster the car goes. Turning in
/// is slow so a tap only nudges the wheels; letting go (or steering the other way) brings
/// them back to the middle faster. The front wheels stay within the slip window around
/// where the front axle goes (`key_window`), with a key held or not: a held key doesn't
/// bury the fronts, and let go, the wheels follow where the axle goes, into a slide too.
/// Moving towards the window's middle (catching a slide) is as quick as coming back.
fn key_steer(car: &Car, keys: f32, dt: f32) -> f32 {
    let now = car.controls.steer;
    let (middle, half) = key_window(&car.setup, &car.body, keys != 0.0);
    let lock = car.setup.max_steer.max(1e-3);
    let (low, high) = ((middle - half) / lock, (middle + half) / lock);
    let target = keys.clamp(low, high).clamp(-1.0, 1.0);
    let towards_middle = (target - now) * now < 0.0 || (target - now) * (middle / lock - now) > 0.0;
    // (A car whose simulation blew up has no speed to go by.)
    let speed = car.forward_speed().abs().min(500.0);
    let rate = if towards_middle {
        KEY_STEER_RETURN_RATE / (1.0 + speed / KEY_RETURN_HALF)
    } else {
        KEY_STEER_RATE / (1.0 + speed / KEY_STEER_HALF)
    };
    let max_delta = rate * dt;
    now + (target - now).clamp(-max_delta, max_delta)
}

/// Where a stick pushed `push` (-1 right to 1 left, after its curve) turns `car`'s front
/// wheels in a step of `dt`, by `stick`'s mode.
fn stick_steer(car: &Car, push: f32, stick: &StickSteering, dt: f32) -> f32 {
    let now = car.controls.steer;
    let lock = car.setup.max_steer.max(1e-3);
    // (A car whose simulation blew up has no speed to go by.)
    let speed = car.forward_speed().abs().min(500.0);
    let target = match stick.mode {
        StickMode::Direct => return push,
        StickMode::SpeedScaled => push / (1.0 + speed / STICK_SPEED_HALF),
        StickMode::GripLimited => {
            let (middle, half) = key_window(&car.setup, &car.body, true);
            push.clamp((middle - half) / lock, (middle + half) / lock)
        }
        StickMode::SlipWindow => {
            let (middle, _) = key_window(&car.setup, &car.body, true);
            let grip = KEY_SLIP * car.setup.front.tire.peak_angle();
            // Slow, the reach widens to full lock and the middle comes to straight.
            let slow = (1.0 - speed / STICK_FADE_SPEED).clamp(0.0, 1.0);
            let reach = grip + (lock - grip).max(0.0) * slow;
            let centre = stick.centre.clamp(0.0, 1.0) * (1.0 - slow) * middle;
            (centre + push * reach) / lock
        }
    };
    let target = if target.is_finite() { target } else { 0.0 }.clamp(-1.0, 1.0);
    // As keys: turning in slower the faster the car goes, back towards the middle (or
    // the window's) quicker.
    let (middle, _) = key_window(&car.setup, &car.body, true);
    let towards_middle = (target - now) * now < 0.0 || (target - now) * (middle / lock - now) > 0.0;
    let rate = stick.rate.max(0.0)
        * if towards_middle {
            KEY_STEER_RETURN_RATE / KEY_STEER_RATE / (1.0 + speed / KEY_RETURN_HALF)
        } else {
            1.0 / (1.0 + speed / KEY_STEER_HALF)
        };
    let max_delta = rate * dt;
    (now + (target - now).clamp(-max_delta, max_delta)).clamp(-1.0, 1.0)
}

/// The slip window key steering keeps the front wheels in: its middle, the way the front
/// axle goes relative to where the car points (rad, positive left, its yaw included;
/// reversing too, the line it moves along), and how far either side of it the wheels may
/// point (rad), with a key `held` or not.
pub fn key_window(setup: &CarSetup, body: &RigidBody, held: bool) -> (f32, f32) {
    let rotation = body.rotation;
    let forward = body.velocity.dot(rotation * Vec3::NEG_Z);
    let yaw = body.angular_velocity.dot(rotation * Vec3::Y);
    // The front axle is ahead (-z): turning left moves it left.
    let left = body.velocity.dot(rotation * Vec3::NEG_X) - setup.front_z * yaw;
    let line = left.atan2(forward);
    // Folded onto the half facing forward: reversing, the wheels line up the same way.
    let middle = if line > FRAC_PI_2 {
        line - PI
    } else if line < -FRAC_PI_2 {
        line + PI
    } else {
        line
    };
    let speed = forward.hypot(left);
    let share = if held { KEY_SLIP } else { KEY_FREE_SLIP };
    let half = share * setup.front.tire.peak_angle() + (KEY_WINDOW_SPEED - speed).max(0.0);
    if middle.is_finite() && half.is_finite() {
        (middle, half)
    } else {
        (0.0, PI)
    }
}
