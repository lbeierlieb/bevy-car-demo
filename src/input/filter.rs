//! The controls' filter: what the driver's inputs ask for (`Asked`) to the steering and
//! pedals the step's input carries (`filtered`). It runs on the game's side only, every
//! fixed step before the car is driven (`car::take_input`), from the predicted car as it
//! is then; the server, the prediction and replays only apply what it gave (user's
//! decision: no input filtering in the physics).
//!
//! Keys and buttons: gas and brake ramp in (`KEY_GAS_RISE`), steering turns gradually,
//! slower the faster the car goes, and the front wheels stay within the slip window
//! (`key_window`). A pad's stick steers by the profile's `StickSteering`, within the
//! grip. Both, in the profile's driving mode (`DrivingMode`), share the tires' grip between
//! steering, gas and brake (`safe`) or hold a drift with them (`drift`). A wheel goes through as
//! it is, as do analogue pedals in Manual.

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::prelude::*;

use crate::car::{Car, CarSetup, DriverInput};
use crate::physics::rigid_body::RigidBody;

mod drift;
mod safe;

pub use drift::Drifting;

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

/// Countersteer help (`Asked::countersteer_help`, a profile's driving mode's): with keys or a stick held while the rear slides past its grip, the front
/// wheels go not to the slip window's edge but to where they steady the car
/// (`steadying`): where the front axle goes, less `HELP_YAW` times the yaw rate beyond the
/// path's own turning. At the edge a countersteer asks the front tires' peak force out of
/// the slide, which stops the yaw hard and throws the car the other way. The rear slides
/// past its grip from `HELP_SLIP`'s first share of the rear tires' peak slip angle, the
/// help in full from its second, so normal cornering, under the rear's peak, is as without
/// it; held on once the slide is over, the key turns the car as usual.
pub const HELP_SLIP: (f32, f32) = (0.7, 1.2);
/// The front tires' slip angle asked for, per rad/s of yaw rate beyond the path's (s).
pub const HELP_YAW: f32 = 0.15;
/// The help also comes in as the car turns the way steered faster than its path does
/// (rad/s of yaw beyond the path's, from none to all of it): a key held on after a catch,
/// the car swinging back is steadied, not thrown.
pub const HELP_SWING: (f32, f32) = (0.25, 0.5);

/// How the game helps a driver on keys or a stick, never on a wheel
/// (`Profile::driving_mode`, a player's choice; user's decision). By the inputs alone: the
/// same car and the same grip in each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrivingMode {
    /// Steering, gas and brake share the tires' grip (`safe`), a slide is steadied
    /// (`CountersteerHelp::Stable`), traction control and ABS are on. Every new profile's.
    Safe,
    /// Steering, gas and brake start, hold and end drifts (`drift`), and drive as Safe
    /// otherwise; traction control is off, ABS on.
    Drift,
    /// No help: the driver's own traction control and ABS.
    #[default]
    Manual,
}

impl DrivingMode {
    pub const ALL: [Self; 3] = [Self::Safe, Self::Drift, Self::Manual];

    pub fn name(self) -> &'static str {
        match self {
            Self::Safe => "Safe",
            Self::Drift => "Drift",
            Self::Manual => "Manual",
        }
    }

    /// What it does, for the menu.
    pub fn about(self) -> &'static str {
        match self {
            Self::Safe => {
                "Steering, gas and brake share the tires' grip: hold everything down and the \
                 car takes what grips. It never brakes by itself: too fast for a bend, it \
                 runs wide. Traction control and ABS are on."
            }
            Self::Drift => {
                "Steer hard over on the gas, up to 110 km/h, and the car drifts: the gas sets how \
                 deep, the stick how tight; on keys the angle grows while the gas is held. Let \
                 go of the steering and it straightens, steer the other way and it changes \
                 sides. Else it drives as Safe. Traction control is off, ABS on. Wants a \
                 rear-drive car."
            }
            Self::Manual => {
                "No help: slides are yours to catch, with traction control and ABS as you \
                 set them."
            }
        }
    }

    /// Its word in `wheel.cfg`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Drift => "drift",
            Self::Manual => "manual",
        }
    }

    /// The one `word` names in `wheel.cfg`, or the countersteer help an older file had in its
    /// place (a switch before that).
    pub fn from_key(word: &str) -> Option<Self> {
        match word {
            "true" | "stable" | "lively" => Some(Self::Safe),
            "false" | "off" => Some(Self::Manual),
            _ => Self::ALL.into_iter().find(|mode| mode.key() == word),
        }
    }

    /// What it does in a slide.
    pub fn countersteer_help(self) -> CountersteerHelp {
        match self {
            Self::Safe => CountersteerHelp::Stable,
            // (Drift works the wheels itself, and stands aside for the handbrake.)
            Self::Drift | Self::Manual => CountersteerHelp::Off,
        }
    }
}

/// What the keys or a stick do in a slide (the driving mode's,
/// `DrivingMode::countersteer_help`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CountersteerHelp {
    /// Nothing: they steer to the slip window's edge.
    #[default]
    Off,
    /// They steady the car whichever way they steer.
    Stable,
}

/// A profile's stick steering (any steering axis but a wheel's): a push turns the front
/// wheels from straight ahead (no push) to where the front tires sit at their peak slip
/// angle right now (full push, times `reach`), in a line between, never past full lock,
/// rate-limited (user's decision).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickSteering {
    /// How fast the front wheels may turn away from the middle, standing, in full locks
    /// per second; as with keys, slower the faster the car goes (half at
    /// `KEY_STEER_HALF`), and coming back quicker (`KEY_STEER_RETURN_RATE` to
    /// `KEY_STEER_RATE`, half at `KEY_RETURN_HALF`).
    pub rate: f32,
    /// What a full push asks for: the front tires' slip angle as a share of their peak
    /// (`STICK_REACHES`).
    pub reach: f32,
    /// The stick's dead zones (shares of its travel): around the middle, radial (the
    /// whole stick's push, its other axis too, so pushing ahead doesn't steer), and at the
    /// rim, so full lock comes before the stick's end (`stick_push`).
    pub deadzone: f32,
    pub outer: f32,
}

/// The range of `StickSteering::rate` (locks per second).
pub const STICK_RATES: std::ops::RangeInclusive<f32> = 0.5..=10.0;
/// The range of `StickSteering::reach`.
pub const STICK_REACHES: std::ops::RangeInclusive<f32> = 0.8..=1.2;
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
            rate: 1.0,
            reach: 1.0,
            deadzone: 0.08,
            outer: 0.05,
        }
    }
}

/// Steering and pedals as the driver's controls ask for them, before the filter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Asked {
    /// Steering by an axis, -1 (right) to 1 (left) of full lock, after its curve.
    pub steer: Option<f32>,
    /// That axis is a stick (not a wheel's): how it steers.
    pub stick: Option<StickSteering>,
    /// Steering by keys or buttons: -1 (right), 0 or 1 (left), to turn towards.
    pub steer_keys: f32,
    /// The pedals (a throttle on keys already limited for the gear).
    pub throttle: f32,
    pub brake: f32,
    /// Gas and brake come from keys or buttons: they ramp.
    pub throttle_keys: bool,
    pub brake_keys: bool,
    /// Keys or a stick steer a sliding car where it steadies (`HELP_SLIP`), not to the slip
    /// window's edge, unless the handbrake is on. Never for a wheel.
    pub countersteer_help: CountersteerHelp,
    /// Steering, gas and brake share the tires' grip (`DrivingMode::Safe`, see `safe`),
    /// likewise unless the handbrake is on, and never for a wheel.
    pub safe: bool,
    /// Steering, gas and brake hold a drift (`DrivingMode::Drift`, see `drift`), as far as it's
    /// come. Never for a wheel.
    pub drift: Option<Drifting>,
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
    // The handbrake on, a slide is asked for: the help stands aside until it's off.
    let help = if c.handbrake == 0.0 {
        asked.countersteer_help
    } else {
        CountersteerHelp::Off
    };
    let wheel = asked.steer.is_some() && asked.stick.is_none();
    if let Some(drifting) = asked.drift.filter(|_| !wheel)
        && (drifting.on()
            || !input.handbrake_held && input.handbrake.unwrap_or(0.0) == 0.0 && c.handbrake == 0.0)
    {
        return drift::driven(input, asked, &drifting, car, dt);
    }
    if asked.safe && !wheel && c.handbrake == 0.0 {
        return safe::driven(input, asked, car, dt);
    }
    DriverInput {
        steer: match (asked.steer, asked.stick) {
            (Some(push), Some(stick)) => stick_steer(car, push, &stick, help, dt),
            // A steering wheel (with force feedback or without) turns the front wheels
            // directly, at a fixed ratio.
            (Some(steer), None) => steer,
            (None, _) => key_steer(car, asked.steer_keys, help, dt),
        },
        throttle: pedal(
            c.throttle,
            asked.throttle,
            asked.throttle_keys,
            KEY_GAS_RISE,
            KEY_GAS_FALL,
            dt,
        ),
        brake: pedal(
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
fn pedal(now: f32, to: f32, keys: bool, rise: f32, fall: f32, dt: f32) -> f32 {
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
///
/// With `help`, in a slide a key turns them where they steady the car (`steadying`), blended in
/// as the slide deepens, never outside the window.
fn key_steer(car: &Car, keys: f32, help: CountersteerHelp, dt: f32) -> f32 {
    let (middle, half) = key_window(&car.setup, &car.body, keys != 0.0);
    let lock = car.setup.max_steer.max(1e-3);
    let (low, high) = ((middle - half) / lock, (middle + half) / lock);
    let mut target = keys.clamp(low, high);
    if let Some((share, steady)) = steadying(car, keys, help, false) {
        let (middle, half) = key_window(&car.setup, &car.body, true);
        target += share * (steady.clamp(middle - half, middle + half) / lock - target);
    }
    turned_by_keys(car, target, middle, dt)
}

/// Where the keys have the front wheels after a step of `dt` towards `target` (a share of full
/// lock), at the rates `key_steer` says, the front axle going `middle` (rad).
fn turned_by_keys(car: &Car, target: f32, middle: f32, dt: f32) -> f32 {
    let now = car.controls.steer;
    let lock = car.setup.max_steer.max(1e-3);
    let target = target.clamp(-1.0, 1.0);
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
/// wheels in a step of `dt`: towards `stick_target`, rate-limited as keys are.
/// With `help`, in a slide a push turns them that share of the way to where they steady
/// the car (`steadying`), blended in as the slide deepens.
fn stick_steer(
    car: &Car,
    push: f32,
    stick: &StickSteering,
    help: CountersteerHelp,
    dt: f32,
) -> f32 {
    let lock = car.setup.max_steer.max(1e-3);
    let mut target = stick_target(&car.setup, &car.body, push, stick.reach);
    if let Some((share, steady)) = steadying(car, push, help, false) {
        let (middle, half) = slip_window(&car.setup, &car.body, stick.reach.max(0.0));
        let steady = push.abs() * steady.clamp(middle - half, middle + half) / lock;
        target += share * (steady.clamp(-1.0, 1.0) - target);
    }
    turned_by_stick(car, target, stick, dt)
}

/// Where `stick` has the front wheels after a step of `dt` towards `target` (a share of full
/// lock).
fn turned_by_stick(car: &Car, target: f32, stick: &StickSteering, dt: f32) -> f32 {
    let now = car.controls.steer;
    let lock = car.setup.max_steer.max(1e-3);
    // (A car whose simulation blew up has no speed to go by.)
    let speed = car.forward_speed().abs().min(500.0);
    // As keys: turning in slower the faster the car goes, back towards the middle (or
    // where the front axle goes) quicker.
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

/// Where a stick pushed `push` (-1 right to 1 left) asks the front wheels to point, as a
/// share of full lock: straight with no push, wherever the front axle goes; full push
/// where the front tires sit at `reach` times their peak slip angle (the slip window's
/// edge that way, `key_window`, which opens up when slow); linear between; never past
/// full lock.
pub fn stick_target(setup: &CarSetup, body: &RigidBody, push: f32, reach: f32) -> f32 {
    let lock = setup.max_steer.max(1e-3);
    let (middle, half) = slip_window(setup, body, reach.max(0.0));
    let push = push.clamp(-1.0, 1.0);
    let edge = middle + push.signum() * half;
    let target = (push.abs() * edge / lock).clamp(-1.0, 1.0);
    if target.is_finite() { target } else { 0.0 }
}

/// How much of the countersteer help steering `towards` (-1 right to 1 left, its sign)
/// gets in `car` (0 to 1: by how far the rear axle slides past its grip, `HELP_SLIP`, or
/// the car turns the way steered faster than its path, `HELP_SWING`; let go, either way),
/// and the front wheels' angle (rad, positive left) that steadies it: the way the front
/// axle goes, less `HELP_YAW` times the yaw rate beyond the path's (the velocity's turning,
/// from the tires' forces of the last step and gravity). `None` when no help is due (let go
/// neither, unless `let_go`), or too slow to tell.
fn steadying(car: &Car, towards: f32, help: CountersteerHelp, let_go: bool) -> Option<(f32, f32)> {
    let motion = Motion::of(car);
    let Motion { forward, rear, .. } = motion;
    let idle = towards == 0.0 && !let_go;
    if help == CountersteerHelp::Off || idle || forward < 2.0 * KEY_WINDOW_SPEED {
        return None;
    }
    let excess = motion.excess(car);
    let rear_angle = rear.abs().atan2(forward);
    let rear_slip = rear_angle / car.setup.rear.tire.peak_angle();
    let swing = if towards == 0.0 {
        excess.abs()
    } else {
        towards.signum() * excess
    };
    let share = ramp(rear_slip, HELP_SLIP).max(ramp(swing, HELP_SWING));
    let (middle, _) = slip_window(&car.setup, &car.body, 0.0);
    let steady = middle - HELP_YAW * excess;
    (share > 0.0 && steady.is_finite()).then_some((share, steady))
}

/// How far `x` is from `from` (0) to `full` (1).
fn ramp(x: f32, (from, full): (f32, f32)) -> f32 {
    ((x - from) / (full - from)).clamp(0.0, 1.0)
}

/// How a car moves over the ground (m/s): ahead, to its left and in all, and how its rear axle
/// moves to the left.
struct Motion {
    forward: f32,
    speed: f32,
    rear: f32,
}

impl Motion {
    fn of(car: &Car) -> Self {
        let body = &car.body;
        let rotation = body.rotation;
        let forward = body.velocity.dot(rotation * Vec3::NEG_Z);
        let left = body.velocity.dot(rotation * Vec3::NEG_X);
        let yaw = body.angular_velocity.dot(rotation * Vec3::Y);
        Self {
            forward,
            speed: forward.hypot(left),
            // The rear axle (behind, +z) moves right as the car turns left.
            rear: left - car.setup.rear_z * yaw,
        }
    }

    /// How much faster `car`, moving like this, turns to the left than its path does (rad/s):
    /// the path's turning is the velocity's, from the tires' forces of the last step and
    /// gravity.
    fn excess(&self, car: &Car) -> f32 {
        let body = &car.body;
        let up = body.rotation * Vec3::Y;
        let corners = car.setup.corners.iter();
        let mass = body.mass + corners.map(|c| c.unsprung_mass).sum::<f32>();
        let force: Vec3 = (car.corners.iter())
            .filter_map(|corner| corner.contact.as_ref().map(|contact| contact.force))
            .sum();
        let acceleration = force / mass.max(1.0) + Vec3::NEG_Y * 9.81;
        let path = body.velocity.cross(acceleration).dot(up) / (self.speed * self.speed);
        body.angular_velocity.dot(up) - path
    }
}

/// The slip window key steering keeps the front wheels in: its middle, the way the front
/// axle goes relative to where the car points (rad, positive left, its yaw included;
/// reversing too, the line it moves along), and how far either side of it the wheels may
/// point (rad), with a key `held` or not.
pub fn key_window(setup: &CarSetup, body: &RigidBody, held: bool) -> (f32, f32) {
    slip_window(setup, body, if held { KEY_SLIP } else { KEY_FREE_SLIP })
}

/// The slip window with its half-width `share` of the front tires' peak slip angle (plus
/// its opening when slow): its middle and half-width (rad), as `key_window`'s.
fn slip_window(setup: &CarSetup, body: &RigidBody, share: f32) -> (f32, f32) {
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
    let half = share * setup.front.tire.peak_angle() + (KEY_WINDOW_SPEED - speed).max(0.0);
    if middle.is_finite() && half.is_finite() {
        (middle, half)
    } else {
        (0.0, PI)
    }
}
