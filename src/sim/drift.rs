//! The driving mode Drift (`filter::DrivingMode::Drift`, `input/filter/drift.rs`) in what a
//! driver on keys or a stick does with it: starting a drift, holding it shallow and deep,
//! tightening and widening it, ending it by the steering, the gas and the brake, changing
//! sides, and driving with little steering. The printer is `drift_runs` (ignored).

use bevy::prelude::*;

use super::handling::slip_and_yaw;
use super::weather::held;
use super::{STEP, step_car};
use crate::car::{Car, CarSetup, DriverAids, DriverInput, Presses};
use crate::input::WheelInput;
use crate::input::filter::{self, Asked, Drifting};
use crate::terrain::Terrain;
use crate::weather::Kind;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ground {
    Dry,
    Wet,
    Grass,
}

/// What the driver does from `ACT` on, having steered left with the gas on till then.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    /// Holds on.
    Hold,
    /// Taps the gas (half the time).
    Tap,
    /// Moves the stick, or the trigger, to there.
    Stick(f32),
    Trigger(f32),
    /// Lets go of the steering, the gas on; of the gas; of both; or brakes.
    LetGo,
    Lift,
    AllOff,
    Brake,
    /// Steers the other way, for good or for a moment.
    Change,
    Counter,
    /// Holds on, having pulled the handbrake at the start.
    Handbrake,
    /// Not turning in at the start but once the tail is thrown out (a yaw kick, as a kerb or a
    /// wet patch gives); holds on, or lets go of the steering.
    Slide,
    SlideLetGo,
    /// Left and right and straight on.
    LaneChange,
}

const ACT: f32 = 4.0;
const LONG: f32 = 8.0;
/// When the tail is thrown out (s), and how fast the car turns then (rad/s).
const THROWN: f32 = 0.5;
const KICK: f32 = 1.4;

/// How a run starts: the stick's push and the trigger, or (none) the keys.
#[derive(Clone, Copy, Debug)]
struct Run {
    kmh: f32,
    ground: Ground,
    stick: Option<(f32, f32)>,
    act: Act,
}

/// A step: the time (s), the rear axle's slip out of a left turn and the body's (°), the path's
/// turning (°/s, left), the speed (m/s) and the controls.
#[derive(Clone, Copy, Debug)]
struct Sample {
    t: f32,
    tail: f32,
    body: f32,
    path: f32,
    speed: f32,
    steer: f32,
    gas: f32,
    handbrake: f32,
    rpm: f32,
    on: bool,
}

impl Sample {
    /// How hard the path bends (g).
    fn across(&self) -> f32 {
        self.path.to_radians() * self.speed / 9.81
    }
}

impl std::fmt::Display for Sample {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "{:4.2} tail {:6.1} body {:6.1} path {:6.1} {:5.2}g {:5.1} m/s steer {:6.1} gas {:.2} hand {:.0} {:5.0} rpm",
            self.t,
            self.tail,
            self.body,
            self.path,
            self.across(),
            self.speed,
            self.steer,
            self.gas,
            self.handbrake,
            self.rpm,
        )
    }
}

fn drive(run: Run, setup: &CarSetup, ground: &Terrain) -> Vec<Sample> {
    let mut car = Car::spawn_at(setup.clone(), ground, 0.0, 300.0, 0.0);
    if run.ground == Ground::Wet {
        car.into_climate(held(Kind::HeavyRain, false), true);
    }
    car.warm_tires();
    car.parking_brake = false;
    let speed = run.kmh / 3.6;
    car.rolling(speed);
    let engine = car.setup.engine.clone();
    if engine.automatic.is_some() {
        let omega = speed / car.setup.rear.tire.radius;
        car.drivetrain.move_lever(&engine, 1, speed, omega);
    } else {
        car.drivetrain.automatic = false;
        let gear = super::aero::gear_for(&car.setup, speed * 1.25);
        car.drivetrain.shift_to(&engine, gear);
    }
    let mut drifting = Drifting::default();
    let mut samples: Vec<Sample> = Vec::new();
    let mut t = 0.0;
    // (Near a standstill the slip angles mean nothing.)
    while t < LONG && samples.last().is_none_or(|s| s.speed > 2.0) {
        let act = t >= ACT;
        let (mut push, mut gas) = run.stick.unwrap_or((1.0, 1.0));
        let mut brake = 0.0;
        match run.act {
            Act::Tap if t > 1.5 => gas = f32::from(u8::from(t % 0.4 < 0.2)),
            Act::Stick(to) if act => push = to,
            Act::Trigger(to) if act => gas = to,
            Act::LetGo if act => push = 0.0,
            Act::Lift if act => gas = 0.0,
            Act::AllOff if act => (push, gas) = (0.0, 0.0),
            Act::Brake if act => (gas, brake) = (0.0, 1.0),
            Act::Change if act => push = -push,
            Act::Slide | Act::SlideLetGo if t < THROWN => push = 0.0,
            Act::SlideLetGo if act => push = 0.0,
            Act::LaneChange => {
                push = match t {
                    t if t < 0.6 => 1.0,
                    t if (0.8..1.4).contains(&t) => -1.0,
                    _ => 0.0,
                }
            }
            Act::Counter if act => push = if t < ACT + 0.3 { -push } else { 0.0 },
            _ => {}
        }
        let keys = run.stick.is_none();
        let mut asked = Asked {
            steer: (!keys).then_some(push),
            stick: (!keys).then(default),
            steer_keys: push,
            throttle: gas,
            throttle_keys: keys,
            brake,
            brake_keys: keys,
            ..default()
        };
        drifting = drifting.next(&asked, &car, STEP);
        asked.drift = Some(drifting);
        let input = DriverInput {
            traction_control: false,
            abs: true,
            handbrake_held: run.act == Act::Handbrake && (0.4..0.7).contains(&t),
            ..default()
        };
        let input = filter::filtered(input, &asked, Some(&car), STEP);
        car.drive(&input, STEP);
        let thrown = matches!(run.act, Act::Slide | Act::SlideLetGo);
        if thrown && t < THROWN && t + STEP >= THROWN {
            let up = car.body.rotation * Vec3::Y;
            car.body.angular_velocity += KICK * up;
        }
        let before = car.body.velocity;
        step_car(&mut car, ground, STEP);
        t += STEP;
        let (body, yaw) = slip_and_yaw(&car);
        let rotation = car.body.rotation;
        let forward = car.body.velocity.dot(rotation * Vec3::NEG_Z);
        let left = car.body.velocity.dot(rotation * Vec3::NEG_X) - car.setup.rear_z * yaw;
        let turned = before.cross(car.body.velocity).y / before.length_squared().max(1.0) / STEP;
        samples.push(Sample {
            t,
            tail: -crate::maths::atan2(left, forward).to_degrees(),
            body: -body.to_degrees(),
            path: turned.to_degrees(),
            speed: car.body.velocity.length(),
            steer: car.controls.steer * car.setup.max_steer.to_degrees(),
            gas: car.controls.throttle,
            handbrake: car.controls.handbrake,
            rpm: car.drivetrain.rpm,
            on: drifting.on(),
        });
    }
    samples
}

/// What a run came to: whether the car spun; the tail's angle (°), its mean and how far it swung
/// about, over the 1.5 s before `ACT` and the last 1.5 s; when it was two thirds of the way out
/// (s); how hard the path bent (g) and the speed (km/h) in both; after `ACT`, when the tail was
/// in for good (s, under 5°) and how far it went out the other way (°); how much the steering
/// (°) and the gas (its travel) went to and fro a second, from a second in; for how long the mode
/// had a drift on (s).
#[derive(Clone, Copy, Debug)]
struct Came {
    spun: bool,
    held: [f32; 2],
    swing: [f32; 2],
    out: Option<f32>,
    across: [f32; 2],
    speed: [f32; 2],
    settled: Option<f32>,
    over: f32,
    rough: [f32; 2],
    on: f32,
}

fn came(samples: &[Sample]) -> Came {
    let parts = [(ACT - 1.5, ACT), (LONG - 1.5, LONG)];
    let within = |from: f32, to: f32| samples.iter().filter(move |s| s.t >= from && s.t < to);
    let mean = |(from, to): (f32, f32), of: &dyn Fn(&Sample) -> f32| {
        within(from, to).map(of).sum::<f32>() / within(from, to).count().max(1) as f32
    };
    let held = parts.map(|p| mean(p, &|s| s.tail));
    let swing = parts.map(|(from, to)| {
        let (low, high) = within(from, to).fold((f32::MAX, f32::MIN), |(l, h), s| {
            (l.min(s.tail), h.max(s.tail))
        });
        (high - low) / 2.0
    });
    let rough = |of: &dyn Fn(&Sample) -> f32| {
        let mut sum = 0.0;
        for (from, to) in [(1.0, ACT), (ACT, LONG)] {
            let all: Vec<f32> = within(from, to).map(of).collect();
            if all.is_empty() {
                continue;
            }
            let way: f32 = all.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
            sum += way - (all[all.len() - 1] - all[0]).abs();
        }
        sum / (LONG - 1.0)
    };
    let last = samples
        .iter()
        .rposition(|s| s.tail.abs() >= 5.0 && s.speed > 3.0);
    let settled = last.map_or(0.0, |i| (samples[i].t - ACT).max(0.0));
    Came {
        spun: samples.iter().any(|s| s.body.abs() > 75.0 && s.speed > 2.0),
        held,
        swing,
        out: (samples.iter())
            .find(|s| held[0] > 8.0 && s.tail > 0.67 * held[0])
            .map(|s| s.t),
        across: parts.map(|p| mean(p, &Sample::across)),
        speed: parts.map(|p| mean(p, &|s| s.speed) * 3.6),
        settled: (last.is_none_or(|i| i + 12 < samples.len())).then_some(settled),
        over: within(ACT, LONG).map(|s| -s.tail).fold(0.0, f32::max),
        rough: [rough(&|s| s.steer), rough(&|s| s.gas)],
        on: samples.iter().filter(|s| s.on).count() as f32 * STEP,
    }
}

impl std::fmt::Display for Came {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let time = |t: Option<f32>| t.map_or("  - ".into(), |t| format!("{t:3.1}s"));
        write!(
            f,
            "{} {:5.1} ±{:4.1} from {} {:4.2}g {:3.0} km/h | {:5.1} ±{:4.1} {:5.2}g {:3.0} km/h in {} over {:4.1} | rough {:5.1} {:4.2} | on {:3.1}s",
            if self.spun { "SPUN" } else { "    " },
            self.held[0],
            self.swing[0],
            time(self.out),
            self.across[0],
            self.speed[0],
            self.held[1],
            self.swing[1],
            self.across[1],
            self.speed[1],
            time(self.settled),
            self.over,
            self.rough[0],
            self.rough[1],
            self.on,
        )
    }
}

const TRIMS: [&str; 7] = [
    "harlow.5-0",
    "harlow.5-0-drift",
    "merrow.r80",
    "shrike.4-0-r",
    "vireo.2-0",
    "pipit.1-6-r4",
    "shrike.3-7-tt",
];

/// The runs the printer makes: on a stick by its push and the trigger, and on keys.
fn acts() -> Vec<(Option<(f32, f32)>, Act)> {
    let full = Some((1.0, 1.0));
    let mut acts = vec![
        (Some((1.0, 0.3)), Act::Hold),
        (Some((1.0, 0.6)), Act::Hold),
        (full, Act::Hold),
        (Some((0.7, 1.0)), Act::Hold),
        (full, Act::Stick(0.4)),
        (full, Act::Trigger(0.3)),
        (Some((1.0, 0.3)), Act::Trigger(1.0)),
        (Some((0.3, 1.0)), Act::Hold),
    ];
    let ends = [
        Act::LetGo,
        Act::Lift,
        Act::AllOff,
        Act::Brake,
        Act::Change,
        Act::Handbrake,
        Act::Slide,
        Act::SlideLetGo,
        Act::LaneChange,
    ];
    acts.extend(ends.map(|act| (full, act)));
    acts.extend([Act::Hold, Act::Tap, Act::Counter].map(|act| (None, act)));
    acts.extend(ends.map(|act| (None, act)));
    acts
}

/// Prints the runs, and how many of each scene spun: `cargo test --profile release-dev
/// drift_runs -- --ignored --nocapture`. `ONLY=a,b` only the runs whose line holds each of
/// those, `TRACE=12` each run every so many steps.
#[test]
#[ignore]
fn drift_runs() {
    let only = std::env::var("ONLY").unwrap_or_default();
    let every: Option<usize> = std::env::var("TRACE").ok().and_then(|n| n.parse().ok());
    let grounds = [Ground::Dry, Ground::Wet, Ground::Grass].map(|g| (g, terrain(g)));
    let all: Vec<(String, Vec<(Run, Came)>)> = std::thread::scope(|scope| {
        let handles = TRIMS.map(|trim| {
            let (only, grounds) = (&only, &grounds);
            scope.spawn(move || {
                let setup = CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("a trim");
                let (mut out, mut runs) = (String::new(), Vec::new());
                for (stick, act) in acts() {
                    let fast = matches!(act, Act::Slide | Act::SlideLetGo | Act::LaneChange);
                    let speeds: &[f32] = if fast {
                        &[130.0, 160.0, 200.0]
                    } else {
                        &[30.0, 50.0, 80.0, 105.0, 120.0, 160.0]
                    };
                    for ((ground, terrain), &kmh) in grounds
                        .iter()
                        .flat_map(|g| speeds.iter().map(move |v| (g, v)))
                    {
                        let hands =
                            stick.map_or("keys".into(), |(s, g)| format!("stick {s} gas {g}"));
                        let name = format!("{trim} {hands} {act:?} {ground:?} {kmh} ");
                        if !only.split(',').all(|p| name.contains(p)) {
                            continue;
                        }
                        let run = Run {
                            kmh,
                            ground: *ground,
                            stick,
                            act,
                        };
                        let samples = drive(run, &setup, terrain);
                        for s in samples.iter().step_by(every.unwrap_or(usize::MAX)) {
                            if every.is_some() {
                                out += &format!("  {s}\n");
                            }
                        }
                        let came = came(&samples);
                        out += &format!("{name:54}{came}\n");
                        runs.push((run, came));
                    }
                }
                (out, runs)
            })
        });
        handles.map(|h| h.join().unwrap()).into()
    });
    for (out, _) in &all {
        print!("{out}");
    }
    println!("spun, of the runs:");
    for (stick, act) in acts() {
        let runs = all.iter().flat_map(|(_, runs)| runs);
        let spun: Vec<bool> = runs
            .filter(|(r, _)| (r.stick, r.act) == (stick, act))
            .map(|(_, c)| c.spun)
            .collect();
        let count = spun.iter().filter(|s| **s).count();
        println!(
            "{:36} {count:3}/{:3}",
            format!("{stick:?} {act:?}"),
            spun.len()
        );
    }
}

fn terrain(ground: Ground) -> Terrain {
    match ground {
        Ground::Grass => Terrain::empty(),
        Ground::Dry | Ground::Wet => Terrain::flat(),
    }
}

/// The cars the tests drift: front-, mid- and rear-engined, all rear-drive.
const REAR_DRIVE: [&str; 3] = ["harlow.5-0", "merrow.r80", "shrike.4-0-r"];
/// The stick fully over and the trigger fully down.
const FULL: Option<(f32, f32)> = Some((1.0, 1.0));

/// `act` by `trim` at `kmh`; it never spins.
fn drifted(
    trim: &str,
    kmh: f32,
    ground: Ground,
    stick: Option<(f32, f32)>,
    act: Act,
) -> (Vec<Sample>, Came) {
    let setup = CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("a trim");
    let run = Run {
        kmh,
        ground,
        stick,
        act,
    };
    let samples = drive(run, &setup, &terrain(ground));
    let came = came(&samples);
    println!("{trim} {run:?}: {came}");
    assert!(!came.spun, "{trim} {run:?}");
    (samples, came)
}

/// Stick over and gas: the tail comes out within some 1.5 s and stays there steadily, on every
/// ground; more trigger is a deeper angle, in order.
#[test]
fn the_trigger_sets_how_deep() {
    for trim in REAR_DRIVE {
        for (ground, kmh) in [
            (Ground::Dry, 50.0),
            (Ground::Dry, 80.0),
            (Ground::Wet, 50.0),
            (Ground::Grass, 50.0),
        ] {
            let [light, half, deep] = [0.3, 0.6, 1.0].map(|gas| {
                let (_, came) = drifted(trim, kmh, ground, Some((1.0, gas)), Act::Hold);
                assert!(came.out.is_some_and(|t| t < 1.5), "{came}");
                assert!(came.swing[0] < 2.0, "{came}");
                // (The shallow one speeds up to the end of its gear.)
                let stays = came.held[1] > 8.0 && came.swing[1] < 2.0;
                assert!(gas < 0.5 || stays, "{came}");
                came.held[0]
            });
            assert!(
                light + 2.0 < half && half + 2.0 < deep,
                "{trim} {ground:?} {kmh}: {light} {half} {deep}"
            );
        }
    }
}

/// In a drift the stick further over makes a tighter arc.
#[test]
fn the_stick_sets_how_tight() {
    for trim in REAR_DRIVE {
        for ground in [Ground::Dry, Ground::Wet] {
            let radius = |push: f32| {
                let (_, came) = drifted(trim, 50.0, ground, FULL, Act::Stick(push));
                assert!(came.held[1] > 15.0, "{came}");
                crate::maths::powi(came.speed[1] / 3.6, 2) / (9.81 * came.across[1])
            };
            let [tight, middle, wide] = [1.0, 0.7, 0.4].map(radius);
            println!("{trim} {ground:?}: {tight:.0} {middle:.0} {wide:.0} m");
            assert!(1.1 * tight < middle && middle < wide && 1.3 * tight < wide);
        }
    }
}

/// The steering let go, the gas on or not, or the other arrow tapped: straight within about a
/// second, hardly swinging over. The brake too, and the car slows.
#[test]
fn a_drift_ends_straight() {
    for trim in REAR_DRIVE {
        for ground in [Ground::Dry, Ground::Wet] {
            for (stick, act) in [
                (FULL, Act::LetGo),
                (FULL, Act::AllOff),
                (FULL, Act::Brake),
                (None, Act::LetGo),
                (None, Act::Counter),
                (None, Act::Brake),
            ] {
                let (_, came) = drifted(trim, 50.0, ground, stick, act);
                assert!(came.held[0] > 15.0, "{came}");
                assert!(came.settled.is_some_and(|t| t < 1.2), "{came}");
                assert!(came.over < 8.0, "{came}");
                assert!(act != Act::Brake || came.speed[1] < 0.5 * came.speed[0]);
            }
        }
    }
}

/// The gas let go, the angle shrinks away and the car drives on through the bend.
#[test]
fn the_gas_let_go_shrinks_the_angle() {
    for trim in REAR_DRIVE {
        for stick in [FULL, None] {
            let (samples, came) = drifted(trim, 50.0, Ground::Dry, stick, Act::Lift);
            assert!(came.held[0] > 15.0, "{came}");
            assert!(came.settled.is_some_and(|t| t < 2.5), "{came}");
            let after = samples.iter().find(|s| s.t > ACT + 1.0).unwrap();
            assert!(after.path > 10.0, "{after}");
        }
    }
}

/// The stick pushed across, or the other arrow held: the drift goes over to the other side, no
/// deeper there, and stays.
#[test]
fn a_drift_changes_sides_calmly() {
    for trim in REAR_DRIVE {
        for ground in [Ground::Dry, Ground::Wet] {
            for stick in [FULL, None] {
                let (_, came) = drifted(trim, 50.0, ground, stick, Act::Change);
                assert!(came.held[0] > 15.0 && came.held[1] < -15.0, "{came}");
                assert!(came.over < 40.0 && came.swing[1] < 3.0, "{came}");
            }
        }
    }
}

/// On keys the angle grows while the gas is held, shrinks let go, and tapping about holds it.
#[test]
fn the_gas_key_grows_the_angle_and_tapping_holds_it() {
    for trim in REAR_DRIVE {
        let (samples, came) = drifted(trim, 50.0, Ground::Wet, None, Act::Hold);
        let at = |samples: &[Sample], t: f32| samples.iter().find(|s| s.t >= t).unwrap().tail;
        assert!(at(&samples, 1.0) + 5.0 < at(&samples, 2.5), "{came}");
        let (samples, came) = drifted(trim, 50.0, Ground::Wet, None, Act::Tap);
        assert!(came.held[1] > 10.0 && came.swing[0] < 4.0, "{came}");
        assert!(
            (at(&samples, 2.5) - at(&samples, 5.0)).abs() < 8.0,
            "{came}"
        );
        let (samples, came) = drifted(trim, 50.0, Ground::Wet, None, Act::Lift);
        assert!(at(&samples, ACT + 1.0) < 0.8 * came.held[0], "{came}");
    }
}

/// Little and half steering at full gas starts no drift, from one bend into the next either.
#[test]
fn normal_steering_on_the_gas_starts_no_drift() {
    for trim in REAR_DRIVE {
        for ground in [Ground::Dry, Ground::Wet] {
            for (kmh, push, act) in [
                (50.0, 0.3, Act::Hold),
                (100.0, 0.3, Act::Change),
                (50.0, 0.6, Act::Hold),
                (80.0, 0.6, Act::Change),
            ] {
                let (samples, came) = drifted(trim, kmh, ground, Some((push, 1.0)), act);
                assert_eq!(came.on, 0.0, "{came}");
                assert!(samples.iter().all(|s| s.tail.abs() < 8.0), "{came}");
            }
        }
    }
}

/// Fast it drives as in Safe: a lane change at full gas starts nothing, and neither does the
/// steering held fully over.
#[test]
fn fast_nothing_starts_a_drift_by_itself() {
    for trim in REAR_DRIVE {
        for ground in [Ground::Dry, Ground::Wet] {
            for (kmh, stick) in [130.0, 160.0, 200.0]
                .map(|v| [(v, FULL), (v, None)])
                .as_flattened()
            {
                let (samples, came) = drifted(trim, *kmh, ground, *stick, Act::LaneChange);
                assert_eq!(came.on, 0.0, "{came}");
                assert!(samples.iter().all(|s| s.tail.abs() < 10.0), "{came}");
                assert!(came.held[1].abs() < 1.0, "{came}");
            }
            for stick in [FULL, None] {
                let (_, came) = drifted(trim, 130.0, ground, stick, Act::Hold);
                assert_eq!(came.on, 0.0, "{came}");
            }
        }
    }
}

/// A slide that's there at 160 km/h, steered into with the gas on, is held at a shallow angle,
/// and let go the car straightens; so is one the player's own handbrake starts.
#[test]
fn fast_a_slide_is_taken_up_and_let_go() {
    for trim in REAR_DRIVE {
        for ground in [Ground::Dry, Ground::Wet] {
            for stick in [FULL, None] {
                let (samples, came) = drifted(trim, 160.0, ground, stick, Act::SlideLetGo);
                assert!(samples.iter().all(|s| s.handbrake == 0.0), "{came}");
                // (In a tall gear on a dry road the others haven't the power to keep it out.)
                let holds = ground == Ground::Wet || trim == "harlow.5-0";
                assert!(!holds || came.held[0] > 5.0, "{came}");
                assert!(came.held[0] < 14.0, "{came}");
                assert!(came.settled.is_some_and(|t| t < 1.0), "{came}");
                assert!(came.over < 4.0, "{came}");
                let (_, came) = drifted(trim, 160.0, ground, stick, Act::Handbrake);
                assert!(came.on > 1.0 && came.held[0] < 14.0, "{came}");
            }
        }
    }
}

/// One started below the speed up to which it does so by itself goes on past it, its angle
/// shrinking without a jump.
#[test]
fn a_drift_goes_on_as_it_speeds_up() {
    for trim in REAR_DRIVE {
        let (samples, came) = drifted(trim, 100.0, Ground::Dry, Some((1.0, 0.3)), Act::Hold);
        let out = samples.iter().position(|s| s.on).unwrap();
        assert!(samples[out..].iter().all(|s| s.on), "{came}");
        assert!(
            samples[out].speed < 110.0 / 3.6 && came.speed[1] > 115.0,
            "{came}"
        );
        assert!(
            came.held[1] > 6.0 && came.held[1] <= came.held[0] + 0.5,
            "{came}"
        );
        assert!(came.swing[0] < 2.0 && came.swing[1] < 2.0, "{came}");
    }
}

/// Front-wheel drive drives tidily: no drift, no handbrake, the gas and the steering calm.
#[test]
fn front_wheel_drive_stays_tidy() {
    for ground in [Ground::Dry, Ground::Wet] {
        for stick in [FULL, None] {
            let (samples, came) = drifted("vireo.2-0", 50.0, ground, stick, Act::Hold);
            assert!(samples.iter().all(|s| s.handbrake == 0.0));
            assert!(came.swing[1] < 2.0 && came.rough[0] < 8.0, "{came}");
            assert!(came.rough[1] < 0.5, "{came}");
        }
    }
}

/// A wheel, one the game can't tell from the device either, is untouched, whatever the mode's
/// state; the aids are the mode's only without one.
#[test]
fn a_wheel_never_drifts() {
    let setup = CarSetup::of_trim(&crate::catalogue::builtin(), "harlow.5-0").expect("a trim");
    let mut car = Car::spawn_at(setup, &terrain(Ground::Dry), 0.0, 0.0, 0.0);
    car.rolling(14.0);
    car.body.angular_velocity = car.body.rotation * Vec3::Y;
    let mut wheel = WheelInput::default();
    (wheel.steer, wheel.throttle) = (Some(0.9), Some(1.0));
    wheel.driving_mode = filter::DrivingMode::Drift;
    let off = DriverAids {
        traction_control: true,
        abs: false,
    };
    let mut presses = Presses::default();
    // Its steering and gas through the filter with no mode at all.
    let asked = Asked {
        steer: wheel.steer,
        throttle: 1.0,
        ..default()
    };
    let input = DriverInput {
        traction_control: true,
        abs: true,
        ..default()
    };
    let plain = filter::filtered(input, &asked, Some(&car), STEP).sent();
    for _ in 0..240 {
        let input = DriverInput::take(&wheel, &mut presses, Some(&car));
        assert_eq!(input, plain);
        assert_eq!(presses.drifting, Drifting::default());
    }
    assert!(!wheel.drifts());
    assert_eq!(off.with(&wheel), (true, false));
    wheel.stick = Some(default());
    for _ in 0..240 {
        DriverInput::take(&wheel, &mut presses, Some(&car));
    }
    assert!(wheel.drifts() && presses.drifting.on());
    assert_eq!(off.with(&wheel), (false, true));
}
