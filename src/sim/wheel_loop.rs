//! A virtual direct-drive wheel base in the loop with the car: the force feedback turns the
//! rim, the rim steers the car, the car's tires make the force. Same chain as the game
//! (`wheel_base::Feel`), with the base modelled as a rim on a motor:
//!
//! - rim and motor inertia `INERTIA`, the motor's peak torque `PEAK` (a CSL DD with the
//!   8 N·m kit) times the level sent, the base's damper (viscous, `Damper`);
//! - the game's 540° range covering the car's full lock either way, 1:1;
//! - the rim integrated `RIM_STEPS` times per chassis step, holding the last force sent (the
//!   base plays a constant force until it gets the next); the wheel's angle is read before
//!   each chassis step and the force sent after it, as in the game (`read_wheel` in
//!   `Update`, `force_feedback` after the simulation).
//!
//! The driver's hand is a spring towards the angle the driver wants, with a slow integral
//! (a driver leans into a steady pull without thinking) and some damping: a compliant
//! grip, so the wheel's own motion still plays into the loop.

use crate::maths;
use bevy::prelude::*;

use super::handling::{front_axle_direction, slip_and_yaw, with_knuckles};
use super::{CHASSIS_HZ, step_car};
use crate::car::{Car, CarSetup};
use crate::input::WheelConfig;
use crate::terrain::Terrain;
use crate::wheel_base::{Feel, soft_lock};

/// Rim and motor rotor (kg·m²): a 30 cm rim of about 1.2 kg with its quick release, and the
/// direct-drive motor's rotor.
const INERTIA: f32 = 0.05;
/// The base's torque at full force (N·m): a CSL DD with the 8 N·m kit.
const PEAK: f32 = 8.0;
/// Rim steps per chassis step.
const RIM_STEPS: usize = 10;
/// The hand: stiffness towards the wanted angle (N·m/rad), the time its slow integral takes
/// to match a steady pull (s), and its damping (N·m·s/rad); the most a hand pushes (N·m).
const HAND_STIFFNESS: f32 = 10.0;
const HAND_INTEGRAL: f32 = 0.5;
const HAND_DAMPING: f32 = 0.3;
const HAND_MAX: f32 = 15.0;

/// The base's own damper (its tuning menu's, NDP on a Fanatec), as viscous damping
/// (N·m·s/rad): off, the middle and the most, a guess at what the settings give (at the
/// most, the wheel turned at 5 rad/s, a quick countersteer, is held back with 0.75 N·m).
#[derive(Clone, Copy, Debug)]
enum Damper {
    Off,
    Middle,
    Max,
}

impl Damper {
    const ALL: [Self; 3] = [Self::Off, Self::Middle, Self::Max];

    fn rate(self) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::Middle => 0.07,
            Self::Max => 0.15,
        }
    }
}

/// The rim (radians, rad/s; positive turned left).
#[derive(Clone, Copy, Default)]
struct Rim {
    angle: f32,
    speed: f32,
}

/// One chassis step of a run.
#[derive(Clone, Copy, Debug)]
struct Sample {
    t: f32,
    /// The rim's angle (degrees).
    angle: f32,
    /// The force sent (-1 to 1 of the base's peak) and the tires' torque (shares of full
    /// scale).
    level: f32,
    share: f32,
}

/// The base: its damper, and how many chassis steps the game runs a frame (the wheel is read
/// once a frame and the steps run back to back, so the base gets the last step's force; 1
/// at 120 frames a second or more, 2 at 60).
#[derive(Clone, Copy, Debug)]
struct Base {
    damper: Damper,
    steps_per_frame: usize,
}

impl Base {
    /// At 120 frames a second or more.
    fn new(damper: Damper) -> Self {
        Self {
            damper,
            steps_per_frame: 1,
        }
    }
}

/// The car driven by `driver` (setting the pedals; giving the rim angle it wants, in
/// radians, or none with its hands off) with the wheel in the loop for `seconds`.
fn run(
    mut car: Car,
    terrain: &Terrain,
    config: &WheelConfig,
    base: Base,
    seconds: f32,
    mut driver: impl FnMut(&mut Car, f32) -> Option<f32>,
) -> Vec<Sample> {
    let dt = 1.0 / CHASSIS_HZ as f32;
    let h = dt / RIM_STEPS as f32;
    // The car's rotation range, as the game sets it.
    let range = car.setup.build.chassis().wheel_range;
    let lock = (range / 2.0).to_radians();
    let (mut rim, mut feel, mut integral) = (Rim::default(), Feel::default(), 0.0);
    let (mut samples, mut sent) = (Vec::new(), 0.0);
    let mut step = 0;
    while (step as f32) * dt < seconds {
        let t = step as f32 * dt;
        let frame = step % base.steps_per_frame;
        if frame == 0 {
            car.controls.steer = (rim.angle / lock).clamp(-1.0, 1.0);
        }
        let hand = driver(&mut car, t);
        step_car(&mut car, terrain, dt);
        let share = Feel::share(&car);
        let target = feel.target(config, share, 1.0, dt);
        let level = feel.follow(target, dt);
        if frame == base.steps_per_frame - 1 {
            sent = level;
        }
        let force = (sent + soft_lock(rim.angle.to_degrees(), range)).clamp(-1.0, 1.0) * PEAK;
        if hand.is_none() {
            integral = 0.0;
        }
        for _ in 0..RIM_STEPS {
            let push = hand.map_or(0.0, |wanted| {
                let off = wanted - rim.angle;
                integral += off * h / HAND_INTEGRAL;
                (HAND_STIFFNESS * (off + integral) - HAND_DAMPING * rim.speed)
                    .clamp(-HAND_MAX, HAND_MAX)
            });
            let torque = force + push - base.damper.rate() * rim.speed;
            rim.speed += torque / INERTIA * h;
            rim.angle += rim.speed * h;
        }
        step += 1;
        samples.push(Sample {
            t: step as f32 * dt,
            angle: rim.angle.to_degrees(),
            level: sent,
            share,
        });
    }
    samples
}

/// How the force behaved over `samples`: the strongest knock (fastest change of the force
/// sent, full scale per second) and the step-to-step changes' rms (full scale), and the same
/// for the tires' own torque, as it was made.
#[derive(Debug, Default)]
struct Knocks {
    knock: f32,
    jumps: f32,
    tires_knock: f32,
}

fn knocks(samples: &[Sample]) -> Knocks {
    let dt = 1.0 / CHASSIS_HZ as f32;
    let (mut knock, mut squares, mut tires) = (0.0f32, 0.0, 0.0f32);
    for pair in samples.windows(2) {
        let jump = pair[1].level - pair[0].level;
        knock = knock.max(jump.abs() / dt);
        squares += jump * jump;
        tires = tires.max((pair[1].share - pair[0].share).abs() / dt);
    }
    Knocks {
        knock,
        jumps: (squares / (samples.len() - 1).max(1) as f32).sqrt(),
        tires_knock: tires,
    }
}

/// How the wheel swung after it was let go: the swing's frequency (Hz), the share of its
/// size left after each cycle, the time until it stayed within 1° (s, the whole run if it
/// never did), and the largest swing over the last 2 s (degrees).
#[derive(Debug)]
struct Swing {
    frequency: f32,
    decay: f32,
    settle: f32,
    end: f32,
    knocks: Knocks,
}

fn swing(samples: &[Sample]) -> Swing {
    let start = samples[0].t;
    let end_time = samples[samples.len() - 1].t;
    // Turning points of the rim, ignoring the last fraction of a degree.
    let mut peaks: Vec<(f32, f32)> = Vec::new();
    for w in samples.windows(3) {
        let (a, b, c) = (w[0].angle, w[1].angle, w[2].angle);
        if (b - a) * (c - b) <= 0.0 && b.abs() > 0.1 {
            if let Some(last) = peaks.last()
                && last.1.signum() == b.signum()
            {
                // The same swing: keep the bigger.
                if b.abs() > last.1.abs() {
                    *peaks.last_mut().unwrap() = (w[1].t, b);
                }
                continue;
            }
            peaks.push((w[1].t, b));
        }
    }
    let first = &peaks[..peaks.len().min(8)];
    let frequency = if first.len() >= 3 {
        (first.len() - 1) as f32 / (2.0 * (first[first.len() - 1].0 - first[0].0))
    } else {
        0.0
    };
    let decay = if first.len() >= 3 {
        let cycles = (first.len() - 1) as f32 / 2.0;
        maths::powf(
            first[first.len() - 1].1.abs() / first[0].1.abs(),
            1.0 / cycles,
        )
    } else {
        0.0
    };
    let settle = (samples.iter().rev())
        .find(|s| s.angle.abs() > 1.0)
        .map_or(0.0, |s| s.t - start);
    let end = (samples.iter())
        .filter(|s| s.t > end_time - 2.0)
        .map(|s| s.angle.abs())
        .fold(0.0, f32::max);
    Swing {
        frequency,
        decay,
        settle,
        end,
        knocks: knocks(samples),
    }
}

/// Hands off at `kmh` on a flat, smooth plain: the car brought up to speed with the wheel
/// held straight, nudged 5° left for 0.2 s and let go; how the wheel swings over the
/// following 8 s.
fn hands_off(setup: CarSetup, kmh: f32, config: &WheelConfig, base: Base) -> Swing {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 400.0, 0.0);
    car.warm_tires();
    car.parking_brake = false;
    car.drivetrain.automatic = true;
    let speed = kmh / 3.6;
    let mut release = None;
    let samples = run(car, &terrain, config, base, 40.0, |car, t| {
        let forward = car.forward_speed();
        car.controls.throttle = (0.3 + 0.5 * (speed - forward)).clamp(0.0, 1.0);
        if release.is_none() && forward > speed - 0.5 && t > 4.0 {
            release = Some(t + 2.0);
        }
        match release {
            Some(at) if t >= at => None,
            Some(at) if t >= at - 0.2 => Some(5f32.to_radians()),
            _ => Some(0.0),
        }
    });
    let at = release.expect("up to speed");
    let after: Vec<Sample> = (samples.into_iter())
        .filter(|s| s.t > at && s.t <= at + 8.0)
        .collect();
    swing(&after)
}

/// What a drift with the wheel in the loop did: the body slip angle's mean and spread over
/// the last 4 s (degrees), whether it spun, and the force's knocks while drifting.
#[derive(Debug)]
struct WheelDrift {
    slip: f32,
    spread: f32,
    spun: bool,
    knocks: Knocks,
}

/// `handling::drift`'s driver on the left-hand 15 m circle at 30° of body slip, steering the
/// rim by hand: the angle wanted as that driver wants it (rate-limited at 3 locks a second),
/// and on top, correcting back and forth, 8 % of the lock (22° of the rim) either way once
/// a second.
fn wheel_drift(setup: CarSetup, config: &WheelConfig, base: Base) -> WheelDrift {
    const STEER_RATE: f32 = 3.0;
    const TURNING: f32 = 0.5;
    const RADIUS: f32 = 15.0;
    const CORRECTION: f32 = 0.08;
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    car.traction_control = true;
    car.drivetrain.gear = 2;
    let lock = (car.setup.build.chassis().wheel_range / 2.0).to_radians();
    let target = 30f32.to_radians();
    let max_steer = car.setup.max_steer;
    let (mut kicked, mut integral, mut wanted) = (None::<f32>, 0.3, 0.0);
    let (mut sum, mut squares, mut n, mut spun) = (0.0f32, 0.0f32, 0.0f32, false);
    let dt = 1.0 / CHASSIS_HZ as f32;
    let samples = run(car, &terrain, config, base, 20.0, |car, t| {
        let (slip, yaw) = slip_and_yaw(car);
        let forward = car.forward_speed();
        let turn = car.body.velocity.length() / RADIUS;
        let direction = front_axle_direction(car);
        if t >= 6.0 {
            car.traction_control = false;
        }
        let c = &mut car.controls;
        if t < 6.0 {
            wanted = 0.078 / max_steer;
            c.throttle = (0.3 + 0.5 * (13.0 - forward)).clamp(0.0, 1.0);
        } else if let Some(at) = kicked {
            let aim = (direction + TURNING * (turn - yaw)) / max_steer;
            let step = STEER_RATE * dt;
            wanted += (aim.clamp(-1.0, 1.0) - wanted).clamp(-step, step);
            let aim = target.min(0.1 + 15f32.to_radians() * (t - at));
            let short = aim + slip;
            integral = (integral + 0.5 * short * dt).clamp(0.0, 1.0);
            c.throttle = (integral + 1.5 * short).clamp(0.0, 1.0);
            spun |= -slip > 75f32.to_radians();
            if t > 16.0 {
                sum += -slip;
                squares += slip * slip;
                n += 1.0;
            }
        } else {
            c.throttle = 1.0;
            kicked = (-slip > 0.1).then_some(t);
        }
        let correction = if kicked.is_some_and(|at| t > at + 3.0) {
            CORRECTION * maths::sin(std::f32::consts::TAU * t)
        } else {
            0.0
        };
        Some((wanted + correction).clamp(-1.0, 1.0) * lock)
    });
    let mean = sum / n.max(1.0);
    let drifting: Vec<Sample> = samples.into_iter().filter(|s| s.t > 12.0).collect();
    WheelDrift {
        slip: mean.to_degrees(),
        spread: (squares / n.max(1.0) - mean * mean)
            .max(0.0)
            .sqrt()
            .to_degrees(),
        spun,
        knocks: knocks(&drifting),
    }
}

/// The bumps a hand on the wheel feels: the standard deviation of the force (full scale) and
/// of the tires' torque (shares of full scale) driving straight at 20 m/s on a rough road
/// (as `steering::tests::shake`), the hand keeping the car on the road.
fn bumps(setup: CarSetup, config: &WheelConfig, base: Base) -> (f32, f32) {
    let terrain = Terrain::flat_road(256.0);
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 400.0, 0.0);
    car.warm_tires();
    car.parking_brake = false;
    car.drivetrain.automatic = true;
    let lock = (car.setup.build.chassis().wheel_range / 2.0).to_radians();
    let samples = run(car, &terrain, config, base, 10.0, |car, _| {
        let forward = car.forward_speed();
        car.controls.throttle = (0.3 + 0.5 * (20.0 - forward)).clamp(0.0, 1.0);
        let heading = (car.body.rotation * Vec3::NEG_Z).x;
        Some((0.5 * car.body.position.x + 2.0 * heading).clamp(-0.3, 0.3) * lock)
    });
    let late: Vec<&Sample> = samples.iter().filter(|s| s.t > 6.0).collect();
    let deviation = |value: &dyn Fn(&Sample) -> f32| {
        let n = late.len() as f32;
        let mean = late.iter().map(|s| value(s)).sum::<f32>() / n;
        (late
            .iter()
            .map(|s| maths::powi(value(s) - mean, 2))
            .sum::<f32>()
            / n)
            .sqrt()
    };
    (deviation(&|s| s.level), deviation(&|s| s.share))
}

fn config(gain: f32, road: f32) -> WheelConfig {
    WheelConfig {
        ffb_gain: gain,
        ffb_road: road,
        ..default()
    }
}

/// Prints the wheel in the loop hands off (the Vireo 1.6 and the Harlow 5.0 at 50 and
/// 100 km/h), drifting (the Harlow 5.0, standard and modified knuckles) and over bumps (the
/// Vireo), with the base's damper off, in the middle and at the most, at the default
/// strength and at full:
/// `cargo test --profile release-dev wheel_in_the_loop -- --ignored --nocapture`
/// (`ROAD=…` sets the road feel, default the game's; `FRAMES=60` has the game run at 60
/// frames a second, two chassis steps a frame).
#[test]
#[ignore]
fn wheel_in_the_loop() {
    let road = std::env::var("ROAD")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(WheelConfig::default().ffb_road);
    let fps: f32 = std::env::var("FRAMES")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(CHASSIS_HZ as f32);
    let steps_per_frame = (CHASSIS_HZ as f32 / fps).round().max(1.0) as usize;
    let base = |damper| Base {
        damper,
        steps_per_frame,
    };
    for gain in [0.5, 1.0] {
        let config = config(gain, road);
        let head = format!("gain {gain} road {road}");
        for trim in ["vireo.1-6", "harlow.5-0"] {
            for kmh in [50.0, 100.0] {
                for damper in Damper::ALL {
                    let setup = with_knuckles(trim, "knuckle.standard");
                    let s = hands_off(setup, kmh, &config, base(damper));
                    println!(
                        "hands off {head} {trim:10} {kmh:3.0} km/h damper {:6}: {:.1} Hz, \
                         decay {:.2}/cycle, settles {:.1} s, end {:.1}°, knock {:.1}/s, \
                         jumps {:.4}",
                        format!("{damper:?}"),
                        s.frequency,
                        s.decay,
                        s.settle,
                        s.end,
                        s.knocks.knock,
                        s.knocks.jumps,
                    );
                }
            }
        }
        for knuckle in ["knuckle.standard", "knuckle.modified"] {
            for damper in Damper::ALL {
                let setup = with_knuckles("harlow.5-0", knuckle);
                let d = wheel_drift(setup, &config, base(damper));
                println!(
                    "drift     {head} {knuckle:16} damper {:6}: slip {:.1}° ±{:.1}{}, \
                     knock {:.1}/s (tires {:.1}/s), jumps {:.4}",
                    format!("{damper:?}"),
                    d.slip,
                    d.spread,
                    if d.spun { " spun" } else { "" },
                    d.knocks.knock,
                    d.knocks.tires_knock,
                    d.knocks.jumps,
                );
            }
        }
        for damper in Damper::ALL {
            let setup = with_knuckles("vireo.1-6", "knuckle.standard");
            let (force, tires) = bumps(setup, &config, base(damper));
            println!(
                "bumps     {head} damper {:6}: force ±{force:.3} (tires ±{tires:.3})",
                format!("{damper:?}"),
            );
        }
    }
}

/// Let go at 100 km/h at the default strength and road feel, the wheel settles with the base's
/// damper set to the most (the Vireo's swing dies away only slowly on the middle setting
/// and grows without the damper), and the Harlow's settles even without.
#[test]
fn the_wheel_settles_hands_off_with_the_bases_damper() {
    let config = WheelConfig::default();
    let vireo = with_knuckles("vireo.1-6", "knuckle.standard");
    let harlow = with_knuckles("harlow.5-0", "knuckle.standard");
    let max = hands_off(vireo, 100.0, &config, Base::new(Damper::Max));
    assert!(max.decay < 0.9 && max.settle < 8.5, "{max:?}");
    let off = hands_off(harlow, 100.0, &config, Base::new(Damper::Off));
    assert!(off.decay < 1.0 && off.end < 4.0, "{off:?}");
}

/// Holding a 30° drift in the Harlow with modified knuckles, correcting back and forth, at
/// the default force feedback with the base's damper at its most: the drift holds and the
/// force doesn't knock (nowhere near the rate limit).
#[test]
fn a_drift_with_modified_knuckles_doesnt_knock() {
    let config = WheelConfig::default();
    let setup = with_knuckles("harlow.5-0", "knuckle.modified");
    let drift = wheel_drift(setup, &config, Base::new(Damper::Max));
    assert!(
        !drift.spun && (drift.slip - 30.0).abs() < 2.0 && drift.spread < 2.0,
        "{drift:?}"
    );
    assert!(drift.knocks.knock < 6.0, "{drift:?}");
}
