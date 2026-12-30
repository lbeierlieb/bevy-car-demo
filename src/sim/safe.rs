//! The driving mode Safe (`filter::DrivingMode::Safe`, `input/filter/safe.rs`) in what a driver
//! on keys or a stick does with it: small steering at full gas, a bend at a good speed, the
//! steering held fully over at full gas, too fast, lifting off there slowly and at once,
//! braking in it, a lane change, and a patch of grass or water in a bend. Beside it the
//! same with the countersteer help Stable alone, with traction control and ABS (what keys and
//! pads had before). The printer is `safe_runs` (ignored).

use bevy::prelude::*;

use super::handling::slip_and_yaw;
use super::weather::held;
use super::{STEP, step_car};
use crate::car::{Car, CarSetup, DriverInput, Presses};
use crate::input::filter::{self, Asked, CountersteerHelp, DrivingMode};
use crate::input::{DEFAULT_THROTTLE_BY_GEAR, WheelInput, throttle_limit};
use crate::terrain::Terrain;
use crate::weather::Kind;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Scene {
    /// A little steering (a fifth of the grip) at full gas.
    Small,
    /// A bend at some two thirds of the grip at full gas.
    Good,
    /// The steering fully over at full gas: too fast, or a tight slow corner.
    Full,
    /// That, the gas let go over a second.
    LiftSlowly,
    /// Or at once.
    Lift,
    /// Or the brake put full on.
    Brake,
    /// Full gas, the steering fully over left, then right, then let go.
    LaneChange,
    /// A bend as in `Good` over a few metres of grass.
    Grass,
    /// The same over a wet patch on a dry road.
    Puddle,
}

const SCENES: [Scene; 9] = [
    Scene::Small,
    Scene::Good,
    Scene::Full,
    Scene::LiftSlowly,
    Scene::Lift,
    Scene::Brake,
    Scene::LaneChange,
    Scene::Grass,
    Scene::Puddle,
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hands {
    Keys,
    Stick,
}

/// When the driver lifts or brakes, the patch of grass or water comes (s), and how long a run
/// is.
const ACT: f32 = 2.5;
const PATCH: std::ops::Range<f32> = 2.0..2.25;
const LONG: f32 = 6.5;

#[derive(Clone, Copy, Debug)]
struct Run {
    scene: Scene,
    kmh: f32,
    wet: bool,
    hands: Hands,
    /// Safe, or the countersteer help alone.
    safe: bool,
}

/// A step: the time (s), the body's slip out of a left turn (°), how much of the grip all four
/// tires have together goes sideways, the speed (m/s), the controls, and how much gas and
/// brake (its least on a wheel) the aids let through.
#[derive(Clone, Copy, Debug)]
struct Sample {
    t: f32,
    slip: f32,
    turn: f32,
    speed: f32,
    steer: f32,
    gas: f32,
    brake: f32,
    aids: [f32; 2],
    gear: i8,
    use_of: [f32; 2],
}

fn sample(car: &Car, t: f32) -> Sample {
    let (slip, _) = slip_and_yaw(car);
    let left = car.body.rotation * Vec3::NEG_X;
    let mut most = [0.0; 2];
    let mut across = [0.0; 2];
    for (i, corner) in car.corners.iter().enumerate() {
        if let Some(contact) = &corner.contact {
            most[i / 2] += contact.patch.total_grip();
            across[i / 2] += contact.force.dot(left);
        }
    }
    Sample {
        t,
        slip: -slip.to_degrees(),
        turn: (across[0] + across[1]) / (most[0] + most[1]).max(1.0),
        speed: car.body.velocity.length(),
        steer: car.controls.steer * car.setup.max_steer.to_degrees(),
        gas: car.controls.throttle,
        brake: car.controls.brake,
        aids: [
            car.traction,
            car.abs_pressure.into_iter().fold(1.0, f32::min),
        ],
        gear: car.drivetrain.gear,
        use_of: [0, 1].map(|i| across[i] / most[i].max(1.0)),
    }
}

/// `run`, step by step, on `ground` (dry, and grass).
fn drive(run: Run, setup: &CarSetup, ground: &[Terrain; 2]) -> Vec<Sample> {
    let mut car = Car::spawn_at(setup.clone(), &ground[0], 0.0, 300.0, 0.0);
    let rain = held(Kind::HeavyRain, false);
    if run.wet {
        car.into_climate(rain, true);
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
        car.drivetrain.automatic = true;
        let gear = super::aero::gear_for(&car.setup, speed);
        car.drivetrain.shift_to(&engine, gear);
    }
    let mut samples = Vec::new();
    let (mut t, mut key, mut push) = (0.0, false, 0.0f32);
    while t < LONG {
        let turn = samples.last().map_or(0.0, |s: &Sample| s.turn);
        let act = t >= ACT;
        // How far the steering is over: all of it, or as a driver holds a bend: a key
        // tapped, a stick moved a little.
        let wanted = match run.scene {
            Scene::Small => Some(0.2),
            Scene::Good | Scene::Grass | Scene::Puddle => Some(0.65),
            _ => None,
        };
        let towards = match (run.scene, wanted) {
            (Scene::LaneChange, _) => match t {
                _ if t < 0.5 => 1.0,
                _ if (0.8..1.3).contains(&t) => -1.0,
                _ => 0.0,
            },
            (_, None) => 1.0,
            (_, Some(wanted)) => {
                key = turn < if key { wanted + 0.02 } else { wanted - 0.02 };
                push = (push + 1.5 * (wanted - turn) * STEP).clamp(0.0, 1.0);
                match run.hands {
                    Hands::Keys => f32::from(u8::from(key)),
                    Hands::Stick => (push + 0.5 * (wanted - turn)).clamp(0.0, 1.0),
                }
            }
        };
        let gas = match run.scene {
            Scene::LiftSlowly if act => (1.0 - (t - ACT)).max(0.0),
            Scene::Lift | Scene::Brake if act => 0.0,
            _ => 1.0,
        };
        let keys = run.hands == Hands::Keys;
        let slowly = run.scene == Scene::LiftSlowly;
        let limit = if keys && !run.safe {
            throttle_limit(&DEFAULT_THROTTLE_BY_GEAR, car.drivetrain.gear)
        } else {
            1.0
        };
        let asked = Asked {
            steer: (!keys).then_some(towards),
            stick: (!keys).then(default),
            steer_keys: towards,
            throttle: gas * limit,
            throttle_keys: keys && !slowly,
            brake: f32::from(u8::from(run.scene == Scene::Brake && act)),
            brake_keys: keys,
            countersteer_help: CountersteerHelp::Stable,
            safe: run.safe,
            ..default()
        };
        let input = DriverInput {
            traction_control: true,
            abs: true,
            ..default()
        };
        let patch = PATCH.contains(&t);
        if run.scene == Scene::Puddle && !run.wet {
            car.climate = patch.then_some(rain);
        }
        let grass = run.scene == Scene::Grass && patch;
        let input = filter::filtered(input, &asked, Some(&car), STEP);
        car.drive(&input, STEP);
        step_car(&mut car, &ground[usize::from(grass)], STEP);
        t += STEP;
        samples.push(sample(&car, t));
    }
    samples
}

/// What a run came to: whether the car spun, its deepest slip with the tail out (°), how much
/// of all the tires' grip it turned with (in the second before `ACT`), its speed (km/h) at
/// `ACT` and at the end against the start's, the gas then, how much gas and steering went
/// to and fro (shares of the pedal and ° a second, from a second in), and how much of the
/// time traction control and ABS held something back.
#[derive(Clone, Copy, Debug)]
struct Came {
    spun: bool,
    deepest: f32,
    turn: f32,
    kept: [f32; 2],
    gas: f32,
    rough: [f32; 2],
    aids: [f32; 2],
    after: f32,
}

fn came(run: Run, samples: &[Sample]) -> Came {
    let within = |from: f32, to: f32| samples.iter().filter(move |s| s.t >= from && s.t < to);
    let mean = |from: f32, to: f32, of: &dyn Fn(&Sample) -> f32| {
        within(from, to).map(of).sum::<f32>() / within(from, to).count() as f32
    };
    // How much further it went than from its lowest to its highest and back.
    let rough = |of: &dyn Fn(&Sample) -> f32| {
        let mut sum = 0.0;
        for (from, to) in [(1.0, ACT), (ACT, LONG)] {
            let all: Vec<f32> = within(from, to).map(of).collect();
            let way: f32 = all.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
            let net = (all[all.len() - 1] - all[0]).abs();
            sum += way - net;
        }
        sum / (LONG - 1.0)
    };
    let at = |t: f32| samples.iter().rfind(|s| s.t < t).unwrap().speed * 3.6 / run.kmh;
    Came {
        spun: samples.iter().any(|s| s.slip.abs() > 60.0),
        deepest: samples.iter().map(|s| s.slip).fold(0.0, f32::max),
        turn: mean(ACT - 1.0, ACT, &|s| s.turn),
        kept: [at(ACT), at(LONG)],
        gas: mean(ACT - 1.0, ACT, &|s| s.gas),
        rough: [rough(&|s| s.gas), rough(&|s| s.steer)],
        aids: [0, 1].map(|i| mean(0.0, LONG, &|s| f32::from(u8::from(s.aids[i] < 0.97)))),
        after: mean(ACT, ACT + 1.5, &|s| s.turn),
    }
}

impl std::fmt::Display for Came {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "{} slip {:4.1} turn {:.2} then {:.2} kept {:.2} {:.2} gas {:.2} rough {:.2} {:4.1} TC {:.2} ABS {:.2}",
            if self.spun { "SPUN" } else { "    " },
            self.deepest.min(99.0),
            self.turn,
            self.after,
            self.kept[0],
            self.kept[1],
            self.gas,
            self.rough[0],
            self.rough[1],
            self.aids[0],
            self.aids[1],
        )
    }
}

/// Rear-, front- and all-wheel drive, the engine behind the rear axle, and an automatic; and how
/// fast each goes (km/h).
const TRIMS: [(&str, f32); 6] = [
    ("harlow.5-0", 250.0),
    ("vireo.2-0", 200.0),
    ("bothy.2-4-awd", 180.0),
    ("shrike.4-0-r", 250.0),
    ("merrow.r80", 250.0),
    ("harlow.2-3t-auto", 200.0),
];

/// Prints the runs with the help alone and in Safe, and what they come to by scene:
/// `cargo test --profile release-dev safe_runs -- --ignored --nocapture`. `ONLY=a,b` only the
/// runs whose line holds each of those, `LINES=0` only the sums, `TRACE=12` each run every
/// so many steps.
#[test]
#[ignore]
fn safe_runs() {
    let only = std::env::var("ONLY").unwrap_or_default();
    let trace = std::env::var("TRACE").is_ok();
    let every: usize = std::env::var("TRACE").map_or(12, |n| n.parse().unwrap_or(12));
    let lines = std::env::var("LINES").map_or(true, |v| v != "0");
    let ground = [Terrain::flat(), Terrain::empty()];
    type Runs = (String, Vec<(Run, Came)>);
    let all: Vec<Runs> = std::thread::scope(|scope| {
        let handles = TRIMS.map(|(trim, fastest)| {
            let (only, ground) = (&only, &ground);
            scope.spawn(move || {
                let setup = CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("a trim");
                let (mut out, mut runs) = (String::new(), Vec::new());
                for scene in SCENES {
                    for kmh in [30.0, 60.0, 100.0, 130.0, 180.0, 250.0] {
                        for wet in [false, true] {
                            for hands in [Hands::Keys, Hands::Stick] {
                                let road = if wet { "Wet" } else { "Dry" };
                                let name = format!("{trim} {scene:?} {kmh} {road} {hands:?} ");
                                if kmh > fastest || !only.split(',').all(|p| name.contains(p)) {
                                    continue;
                                }
                                for safe in [false, true] {
                                    let run = Run {
                                        scene,
                                        kmh,
                                        wet,
                                        hands,
                                        safe,
                                    };
                                    let samples = drive(run, &setup, ground);
                                    for s in samples.iter().step_by(every).filter(|_| trace) {
                                        out += &format!(
                                            "  {:4.1} slip {:5.1} turn {:5.2} front {:5.2} rear {:5.2} {:5.1} m/s steer {:5.1} gas {:.2} brake {:.2} aids {:.2} {:.2} gear {}\n",
                                            s.t, s.slip, s.turn, s.use_of[0], s.use_of[1], s.speed, s.steer, s.gas, s.brake, s.aids[0], s.aids[1], s.gear
                                        );
                                    }
                                    let came = came(run, &samples);
                                    let mode = if safe { "Safe" } else { "help" };
                                    out += &format!("{name:46}{mode} {came}\n");
                                    runs.push((run, came));
                                }
                            }
                        }
                    }
                }
                (out, runs)
            })
        });
        handles.map(|h| h.join().unwrap()).into()
    });
    if lines {
        for (out, _) in &all {
            print!("{out}");
        }
    }
    println!("a scene's runs together: spun of them, then of the rest the deepest slip and means");
    for scene in SCENES {
        for safe in [false, true] {
            let of: Vec<&Came> = (all.iter().flat_map(|(_, runs)| runs))
                .filter(|(run, _)| run.scene == scene && run.safe == safe)
                .map(|(_, came)| came)
                .collect();
            if of.is_empty() {
                continue;
            }
            let fine: Vec<&&Came> = of.iter().filter(|c| !c.spun).collect();
            let mean = |x: &dyn Fn(&Came) -> f32| {
                fine.iter().map(|c| x(c)).sum::<f32>() / fine.len().max(1) as f32
            };
            let sums = Came {
                spun: false,
                deepest: fine.iter().map(|c| c.deepest).fold(0.0, f32::max),
                turn: mean(&|c| c.turn),
                after: mean(&|c| c.after),
                kept: [0, 1].map(|i| mean(&|c| c.kept[i])),
                gas: mean(&|c| c.gas),
                rough: [0, 1].map(|i| mean(&|c| c.rough[i])),
                aids: [0, 1].map(|i| mean(&|c| c.aids[i])),
            };
            println!(
                "{:11}{} {:3}/{:3} {sums}",
                format!("{scene:?}"),
                if safe { "Safe" } else { "help" },
                of.len() - fine.len(),
                of.len()
            );
        }
    }
}

/// One run in Safe at `kmh`, and what it came to.
fn safely(trim: &str, scene: Scene, kmh: f32, wet: bool, hands: Hands) -> (Vec<Sample>, Came) {
    let setup = CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("a trim");
    let run = Run {
        scene,
        kmh,
        wet,
        hands,
        safe: true,
    };
    let samples = drive(run, &setup, &[Terrain::flat(), Terrain::empty()]);
    let came = came(run, &samples);
    println!("{trim} {run:?}: {came}");
    (samples, came)
}

/// Everything a driver holds down in `SCENES`, dry and wet, on keys and a stick: nothing
/// spins `trim`, nor does its tail come far out, and traction control and ABS hardly act.
fn never_spins(trim: &str) {
    for scene in SCENES {
        for kmh in [60.0, 130.0, 250.0] {
            for wet in [false, true] {
                for hands in [Hands::Keys, Hands::Stick] {
                    let (_, came) = safely(trim, scene, kmh, wet, hands);
                    assert!(!came.spun, "spun: {trim} {scene:?} {kmh} {wet} {hands:?}");
                    // (Braking down to a walking pace the body's slip is only the turn's.)
                    assert!(came.deepest < 14.0, "{came}");
                    assert!(came.aids[0] < 0.25 && came.aids[1] < 0.15, "{came}");
                }
            }
        }
    }
}

#[test]
fn a_strong_rear_driven_car_never_spins_in_safe() {
    never_spins("harlow.5-0");
}

#[test]
fn a_mid_engined_car_never_spins_in_safe() {
    never_spins("merrow.r80");
}

#[test]
fn a_rear_engined_car_never_spins_in_safe() {
    never_spins("shrike.4-0-r");
}

/// A little steering at speed takes none of the gas, on the dry.
#[test]
fn small_steering_at_speed_keeps_the_gas_in_safe() {
    for trim in ["harlow.5-0", "vireo.2-0", "bothy.2-4-awd", "shrike.4-0-r"] {
        for hands in [Hands::Keys, Hands::Stick] {
            let (samples, _) = safely(trim, Scene::Small, 130.0, false, hands);
            let least = (samples.iter().filter(|s| s.t > 1.5)).fold(1.0f32, |m, s| m.min(s.gas));
            assert!(least > 0.98, "{trim} {hands:?}: gas {least}");
        }
    }
}

/// Too fast into a bend with everything held: the fronts turn the car with most of the grip,
/// the speed about holds (never dropping as it does lifting off), and the gas and steering
/// are steady.
#[test]
fn too_fast_on_the_gas_the_speed_holds_in_safe() {
    for (trim, kmh) in [
        ("harlow.5-0", 180.0),
        ("vireo.2-0", 130.0),
        ("bothy.2-4-awd", 130.0),
        ("shrike.4-0-r", 180.0),
    ] {
        let (_, on) = safely(trim, Scene::Full, kmh, false, Hands::Keys);
        let (_, off) = safely(trim, Scene::Lift, kmh, false, Hands::Keys);
        assert!((0.94..1.3).contains(&on.kept[1]), "{on}");
        assert!(off.kept[1] < on.kept[1] - 0.05, "{on} | {off}");
        assert!(on.turn > 0.8, "{on}");
        assert!(on.rough[0] < 0.2 && on.rough[1] < 3.0, "{on}");
    }
}

/// A tight slow corner holds a strong car's gas back clearly, and more comes as it
/// straightens.
#[test]
fn a_tight_corner_holds_the_gas_back_in_safe() {
    let (_, tight) = safely("harlow.5-0", Scene::Full, 60.0, false, Hands::Keys);
    assert!(tight.gas < 0.7, "{tight}");
    let (samples, _) = safely("harlow.5-0", Scene::LaneChange, 130.0, false, Hands::Keys);
    assert!(samples.last().unwrap().gas > 0.98);
}

/// The brake full on in a bend: no wheel locks, the car still turns, and it stops nearly as
/// well as with ABS alone.
#[test]
fn the_brake_doesnt_lock_in_a_bend_in_safe() {
    for trim in ["harlow.5-0", "vireo.2-0", "shrike.4-0-r"] {
        for wet in [false, true] {
            let (_, came) = safely(trim, Scene::Brake, 100.0, wet, Hands::Keys);
            assert!(came.after > 0.5, "{came}");
            assert!(came.kept[1] < 0.4, "{came}");
            assert!(came.aids[1] < 0.1, "{came}");
        }
    }
}

/// Flat out from a standstill, Safe loses nothing much to traction control: the times to
/// 100 km/h (s), dry and wet.
#[test]
fn a_launch_in_safe_is_as_quick_as_with_traction_control() {
    let ground = Terrain::flat();
    let launch = |trim: &str, wet: bool, safe: bool| {
        let setup = CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("a trim");
        let mut car = Car::spawn_at(setup, &ground, 0.0, 300.0, 0.0);
        if wet {
            car.into_climate(held(Kind::HeavyRain, false), true);
        }
        car.warm_tires();
        car.parking_brake = false;
        car.drivetrain.automatic = true;
        let asked = Asked {
            throttle: 1.0,
            throttle_keys: true,
            brake_keys: true,
            safe,
            ..default()
        };
        let input = DriverInput {
            traction_control: true,
            abs: true,
            ..default()
        };
        if car.setup.engine.automatic.is_some() {
            let engine = car.setup.engine.clone();
            car.drivetrain.move_lever(&engine, 1, 0.0, 0.0);
        }
        let mut t = 0.0;
        while car.forward_speed() < 100.0 / 3.6 && t < 30.0 {
            let input = filter::filtered(input, &asked, Some(&car), STEP);
            car.drive(&input, STEP);
            step_car(&mut car, &ground, STEP);
            t += STEP;
        }
        t
    };
    for trim in ["harlow.5-0", "vireo.2-0", "bothy.2-4-awd", "shrike.4-0-r"] {
        for wet in [false, true] {
            let [aided, safe] = [false, true].map(|safe| launch(trim, wet, safe));
            println!("{trim} wet {wet}: {aided:.2} s, in Safe {safe:.2} s");
            assert!(safe < 1.15 * aided, "{trim} {wet}: {safe} against {aided}");
        }
    }
}

/// `trim` rolling at 100 km/h, driven for four seconds by what `asks` has the devices say at a
/// time (s), the car's filtered input given to `check` each step beside the car it's for.
fn from_devices(
    asks: impl Fn(f32) -> WheelInput,
    mut check: impl FnMut(&WheelInput, &Car, &DriverInput),
) {
    let ground = Terrain::flat();
    let mut car = Car::spawn_at(CarSetup::named("vireo.2-0"), &ground, 0.0, 300.0, 0.0);
    car.warm_tires();
    car.parking_brake = false;
    car.rolling(100.0 / 3.6);
    let engine = car.setup.engine.clone();
    car.drivetrain.shift_to(&engine, 3);
    let mut presses = Presses::default();
    for i in 0..(4.0 / STEP) as usize {
        let wheel = asks(i as f32 * STEP);
        let input = DriverInput::take(&wheel, &mut presses, Some(&car));
        check(&wheel, &car, &input);
        car.drive(&input, STEP);
        step_car(&mut car, &ground, STEP);
    }
}

/// Gas, a turn, the brake in it, and the other way, on keys or a stick.
fn driven_about(t: f32, mode: DrivingMode, stick: bool) -> WheelInput {
    let turn = if t < 1.0 {
        0.0
    } else if t < 2.5 {
        1.0
    } else {
        -0.6
    };
    let mut wheel = WheelInput::default();
    wheel.steer = stick.then_some(turn);
    wheel.stick = stick.then(default);
    wheel.steer_keys = if stick {
        0.0
    } else {
        f32::signum(turn) * f32::ceil(turn.abs())
    };
    wheel.driving_mode = mode;
    wheel.throttle = Some(if (1.8..2.8).contains(&t) { 0.0 } else { 1.0 });
    wheel.brake = Some(if (2.0..2.6).contains(&t) { 1.0 } else { 0.0 });
    wheel.throttle_keys = !stick;
    wheel.brake_keys = !stick;
    wheel.throttle_limits = (!stick).then_some(DEFAULT_THROTTLE_BY_GEAR);
    wheel
}

/// Manual gives steering, gas and brake as the countersteer help's Off did, to the bit: the
/// steering by the rule from before there was a mode, the pedals as they were, the gas by the
/// gear on keys.
#[test]
fn manual_drives_as_the_help_off_did() {
    for stick in [false, true] {
        from_devices(
            |t| driven_about(t, DrivingMode::Manual, stick),
            |wheel, car, taken| {
                let asked = Asked {
                    steer: wheel.steer,
                    stick: wheel.stick,
                    steer_keys: wheel.steer_keys,
                    ..default()
                };
                let c = &car.controls;
                let limit = if stick {
                    1.0
                } else {
                    throttle_limit(&DEFAULT_THROTTLE_BY_GEAR, car.drivetrain.gear)
                };
                let pedal = |now: f32, to: f32, rise: f32, fall: f32| {
                    if stick {
                        to
                    } else {
                        now + (to - now).clamp(-fall * STEP, rise * STEP)
                    }
                };
                let (gas, brake) = (wheel.throttle.unwrap() * limit, wheel.brake.unwrap());
                let was = DriverInput {
                    steer: super::countersteer::steered_by_the_switch(car, &asked, STEP),
                    throttle: pedal(c.throttle, gas, filter::KEY_GAS_RISE, filter::KEY_GAS_FALL),
                    brake: pedal(
                        c.brake,
                        brake,
                        filter::KEY_BRAKE_RISE,
                        filter::KEY_BRAKE_FALL,
                    ),
                    ..*taken
                };
                let now = |x: &DriverInput| [x.steer, x.throttle, x.brake].map(f32::to_bits);
                assert_eq!(now(taken), now(&was.sent()));
            },
        );
    }
}

/// A steering wheel is never Safe's, whatever its profile says: its input is what it was.
#[test]
fn a_wheel_is_never_safe() {
    from_devices(
        |t| {
            let mut wheel = driven_about(t, DrivingMode::Safe, true);
            wheel.stick = None;
            wheel
        },
        |wheel, _, taken| {
            assert!(!wheel.safe());
            let was = DriverInput {
                steer: wheel.steer.unwrap(),
                throttle: wheel.throttle.unwrap(),
                brake: wheel.brake.unwrap(),
                ..*taken
            };
            assert_eq!(*taken, was.sent());
        },
    );
}

/// With the handbrake on Safe stands aside: a slide is asked for.
#[test]
fn the_handbrake_stands_safe_aside() {
    let ground = Terrain::flat();
    let mut car = Car::spawn_at(CarSetup::named("vireo.2-0"), &ground, 0.0, 300.0, 0.0);
    car.rolling(20.0);
    car.controls.handbrake = 1.0;
    let asked = |safe| Asked {
        steer_keys: 1.0,
        throttle: 1.0,
        countersteer_help: CountersteerHelp::Stable,
        safe,
        ..default()
    };
    let at = |car: &Car, safe| filter::filtered(default(), &asked(safe), Some(car), STEP);
    assert_eq!(at(&car, true), at(&car, false));
    car.controls.handbrake = 0.0;
    assert_ne!(at(&car, true), at(&car, false));
}
