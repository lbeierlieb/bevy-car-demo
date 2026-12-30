//! What the countersteer help (`filter::CountersteerHelp`) and the driving mode Drift do on the
//! gas: turned into a
//! bend in a low gear with the gas on, on keys or a stick, and then the driver holds on,
//! lets go, countersteers, steers the other way for good or pulls the handbrake. What
//! each mode does: how far the tail comes out and is held, how far the car turns, and how
//! the slide ends. The printer is `tail_runs` (ignored).

use bevy::prelude::*;

use super::countersteer::steered_by_the_switch;
use super::handling::slip_and_yaw;
use super::weather::held;
use super::{STEP, step_car};
use crate::car::{Car, CarSetup, DriverInput};
use crate::input::filter::{self, Asked, CountersteerHelp, Drifting};
use crate::input::{DEFAULT_THROTTLE_BY_GEAR, throttle_limit};
use crate::terrain::Terrain;
use crate::weather::Kind;

/// What helps the driver: the countersteer help, or the driving mode Drift.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Help {
    Off,
    Stable,
    Drift,
}

impl Help {
    const ALL: [Self; 3] = [Self::Off, Self::Stable, Self::Drift];

    fn countersteer(self) -> CountersteerHelp {
        match self {
            Self::Stable => CountersteerHelp::Stable,
            Self::Off | Self::Drift => CountersteerHelp::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ground {
    Dry,
    Wet,
    Grass,
}

/// How the gas key is held, from the turn in: all of it (the full power button), by the
/// gear's limit, or half.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gas {
    Full,
    Gear,
    Half,
}

/// What the driver does at `ACT`, after holding the left key (or the stick fully left).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    /// Holds on.
    Hold,
    /// Lets go of the steering, the gas on.
    LetGo,
    /// Steers right until the tail is in, then lets go; the gas on.
    Counter,
    /// Steers right for good, the gas on.
    Change,
    /// Holds on, having pulled the handbrake from `FLICK` on for a while.
    Handbrake,
    /// Lets go of steering and gas.
    AllOff,
}

const ACTS: [Act; 6] = [
    Act::Hold,
    Act::LetGo,
    Act::Counter,
    Act::Change,
    Act::Handbrake,
    Act::AllOff,
];

/// When the driver acts (s), when the handbrake is on, and how long a run is.
const ACT: f32 = 3.5;
const FLICK: std::ops::Range<f32> = 0.4..0.7;
const LONG: f32 = 7.5;

#[derive(Clone, Copy, Debug)]
struct Scene {
    trim: &'static str,
    kmh: f32,
    ground: Ground,
    gas: Gas,
    traction_control: bool,
    /// The stick's push, or a key's (`None`).
    stick: Option<f32>,
    act: Act,
}

/// A step: the time (s), how far the rear axle slides out of a left turn (°), the body's
/// slip angle the same way (°), the yaw rate (°/s, positive left), the front wheels
/// (share of lock) and the speed (m/s).
#[derive(Clone, Copy, Debug)]
struct Sample {
    t: f32,
    tail: f32,
    body: f32,
    yaw: f32,
    steer: f32,
    speed: f32,
}

fn sample(car: &Car, t: f32) -> Sample {
    let (body, yaw) = slip_and_yaw(car);
    let rotation = car.body.rotation;
    let forward = car.body.velocity.dot(rotation * Vec3::NEG_Z);
    let left = car.body.velocity.dot(rotation * Vec3::NEG_X) - car.setup.rear_z * yaw;
    Sample {
        t,
        tail: -crate::maths::atan2(left, forward).to_degrees(),
        body: -body.to_degrees(),
        yaw: yaw.to_degrees(),
        steer: car.controls.steer,
        speed: car.body.velocity.length(),
    }
}

fn setup(trim: &str) -> CarSetup {
    CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("a trim")
}

fn terrain(ground: Ground) -> Terrain {
    match ground {
        Ground::Grass => Terrain::empty(),
        Ground::Dry | Ground::Wet => Terrain::flat(),
    }
}

/// `scene` driven step by step by `setup` (its trim's) on `terrain` (its ground's).
fn run_on(scene: Scene, help: Help, setup: &CarSetup, terrain: &Terrain) -> Vec<Sample> {
    let mut car = Car::spawn_at(setup.clone(), terrain, 0.0, 0.0, 0.0);
    if scene.ground == Ground::Wet {
        car.into_climate(held(Kind::HeavyRain, false), true);
    }
    car.warm_tires();
    car.parking_brake = false;
    let speed = scene.kmh / 3.6;
    car.rolling(speed);
    let engine = car.setup.engine.clone();
    car.drivetrain.automatic = false;
    let gear = super::aero::gear_for(&car.setup, speed * 1.25);
    car.drivetrain.shift_to(&engine, gear);
    let mut samples = Vec::new();
    let (mut caught, mut t) = (false, 0.0);
    let mut drifting = Drifting::default();
    while t < LONG {
        let now = sample(&car, t);
        caught |= t >= ACT && now.tail < 1.0;
        let towards = match scene.act {
            _ if t < ACT => 1.0,
            Act::Hold | Act::Handbrake => 1.0,
            Act::LetGo | Act::AllOff => 0.0,
            Act::Counter if caught => 0.0,
            Act::Counter | Act::Change => -1.0,
        };
        let throttle = match scene.gas {
            _ if t >= ACT && scene.act == Act::AllOff => 0.0,
            Gas::Full => 1.0,
            Gas::Gear => throttle_limit(&DEFAULT_THROTTLE_BY_GEAR, car.drivetrain.gear),
            Gas::Half => 0.5,
        };
        let mut asked = Asked {
            steer: scene.stick.map(|push| push * towards),
            stick: scene.stick.map(|_| default()),
            steer_keys: towards,
            throttle,
            // (In Drift a trigger says how deep; else they were measured on the gas key.)
            throttle_keys: scene.stick.is_none() || help != Help::Drift,
            brake_keys: true,
            countersteer_help: help.countersteer(),
            ..default()
        };
        if help == Help::Drift {
            drifting = drifting.next(&asked, &car, STEP);
            asked.drift = Some(drifting);
        }
        let input = DriverInput {
            traction_control: scene.traction_control,
            abs: true,
            handbrake_held: scene.act == Act::Handbrake && FLICK.contains(&t),
            ..default()
        };
        let input = filter::filtered(input, &asked, Some(&car), STEP);
        if help != Help::Drift {
            assert_eq!(input.steer, steered_by_the_switch(&car, &asked, STEP));
        }
        car.drive(&input, STEP);
        step_car(&mut car, terrain, STEP);
        t += STEP;
        samples.push(sample(&car, t));
    }
    samples
}

/// What a run came to: whether the car spun (sideways or worse), the deepest the tail was
/// out (°), its mean and how far it swung about over the last 1.5 s before the driver
/// acts (or, holding on, of the run), how far the car turned till `ACT` (°); after it, the
/// most the tail went out the other way (°), when it was in for good (s: under 4°; `None`
/// if never), and the speed at `ACT` and at the end (km/h).
#[derive(Clone, Copy, Debug)]
struct Came {
    spun: bool,
    deepest: f32,
    held: f32,
    swing: f32,
    turned: f32,
    snap: f32,
    settled: Option<f32>,
    speeds: (f32, f32),
}

fn came(scene: Scene, samples: &[Sample]) -> Came {
    let holds = matches!(scene.act, Act::Hold | Act::Handbrake);
    let till = if holds { LONG } else { ACT };
    let tails = |from: f32, to: f32| {
        (samples.iter())
            .filter(move |s| s.t >= from && s.t < to)
            .map(|s| s.tail)
    };
    let most = |tails: &mut dyn Iterator<Item = f32>| tails.fold(f32::MIN, f32::max);
    let count = tails(till - 1.5, till).count() as f32;
    let last = |t: f32| samples.iter().rfind(|s| s.t < t).unwrap().speed * 3.6;
    let settled = (samples.iter().rposition(|s| s.tail.abs() >= 4.0))
        .map_or(0.0, |last| samples[last].t - ACT)
        .max(0.0);
    Came {
        spun: samples.iter().any(|s| s.body.abs() > 75.0),
        deepest: most(&mut tails(0.0, till)),
        held: tails(till - 1.5, till).sum::<f32>() / count,
        swing: most(&mut tails(till - 1.5, till)) + most(&mut tails(till - 1.5, till).map(|t| -t)),
        turned: (samples.iter())
            .filter(|s| s.t < ACT)
            .map(|s| s.yaw * STEP)
            .sum(),
        snap: most(&mut tails(ACT, LONG).map(|t| -t)).max(0.0),
        settled: (settled < LONG - ACT - 0.1).then_some(settled),
        speeds: (last(ACT), last(LONG)),
    }
}

impl std::fmt::Display for Came {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let settled = self.settled.map_or("never".into(), |t| format!("{t:.1}s"));
        write!(
            f,
            "{} held {:5.1} ±{:4.1} most {:5.1} turned {:4.0} | snap {:4.1} in {settled:>5} | {:3.0} {:3.0}",
            if self.spun { "SPUN" } else { "    " },
            self.held,
            self.swing / 2.0,
            self.deepest,
            self.turned,
            self.snap,
            self.speeds.0,
            self.speeds.1,
        )
    }
}

/// Prints the runs, a line a mode: `cargo test --profile release-dev tail_runs --
/// --ignored --nocapture`. `ONLY=a,b` only the scenes whose line holds each of those (all take some minutes),
/// `HELP=Stable,Drift` only those, `TRACE=1` each run every 100 ms.
#[test]
#[ignore]
fn tail_runs() {
    let only = std::env::var("ONLY").unwrap_or_default();
    let modes = std::env::var("HELP").unwrap_or("Off,Stable,Drift".into());
    let trace = std::env::var("TRACE").is_ok();
    let trims = [
        "harlow.5-0",
        "merrow.r80",
        "shrike.4-0-r",
        "harlow.5-0-drift",
        "vireo.2-0",
        "bothy.2-4-awd",
    ];
    let lines: Vec<String> = std::thread::scope(|scope| {
        let handles = trims.map(|trim| {
            let (only, modes) = (&only, &modes);
            scope.spawn(move || {
                let mut out = String::new();
                let setup = setup(trim);
                let grounds = [Ground::Dry, Ground::Wet, Ground::Grass].map(|g| (g, terrain(g)));
                for i in 0..4 * 3 * 3 * 2 * 3 * 6 {
                    let at = |every: usize, of: usize| i / every % of;
                    let scene = Scene {
                        trim,
                        kmh: [30.0, 50.0, 80.0, 120.0][at(324, 4)],
                        ground: grounds[at(108, 3)].0,
                        gas: [Gas::Full, Gas::Gear, Gas::Half][at(36, 3)],
                        traction_control: at(18, 2) == 1,
                        stick: [None, Some(1.0), Some(0.5)][at(6, 3)],
                        act: ACTS[at(1, 6)],
                    };
                    let hands = scene.stick.map_or("keys".into(), |p| format!("stick{p}"));
                    let tc = if scene.traction_control { "TC" } else { "noTC" };
                    let name = format!(
                        "{trim} {} {:?} {:?} {tc} {hands} {:?} ",
                        scene.kmh, scene.ground, scene.gas, scene.act
                    );
                    if !only.split(',').all(|part| name.contains(part)) {
                        continue;
                    }
                    for help in Help::ALL {
                        let word = format!("{help:?}");
                        if !modes.contains(&word) {
                            continue;
                        }
                        let samples = run_on(scene, help, &setup, &grounds[at(108, 3)].1);
                        for s in samples.iter().step_by(12).filter(|_| trace) {
                            out += &format!(
                                "   {:4.1} s tail {:6.1} body {:6.1} yaw {:6.1} steer {:6.3} {:5.1} m/s\n",
                                s.t, s.tail, s.body, s.yaw, s.steer, s.speed
                            );
                        }
                        out += &format!("{name:52}{word:7}{}\n", came(scene, &samples));
                    }
                }
                out
            })
        });
        handles.map(|h| h.join().unwrap()).into()
    });
    for line in lines {
        print!("{line}");
    }
}

/// The cars the tests slide: front-, mid- and rear-engined, all rear-drive.
const REAR_DRIVE: [&str; 3] = ["harlow.5-0", "merrow.r80", "shrike.4-0-r"];

/// `trim` on a wet road at `kmh`, traction control off, the gas key held by the gear's limit.
fn in_the_wet(trim: &'static str, kmh: f32, stick: Option<f32>, act: Act) -> Scene {
    Scene {
        trim,
        kmh,
        ground: Ground::Wet,
        gas: Gas::Gear,
        traction_control: false,
        stick,
        act,
    }
}

/// `scene` with each of `helps`.
fn came_of<const N: usize>(scene: Scene, helps: [Help; N]) -> [Came; N] {
    let (setup, terrain) = (setup(scene.trim), terrain(scene.ground));
    helps.map(|help| {
        let came = came(scene, &run_on(scene, help, &setup, &terrain));
        println!("{scene:?} {help:?}: {came}");
        came
    })
}

/// Turned into a bend with wheelspin at 30 and 50 km/h, on keys and a stick: Stable keeps the
/// tail in; Drift lets it out up to some 30° as the gas is held, held there steadily without a spin, and the car turns
/// further the way steered.
#[test]
fn drift_holds_the_tail_out_and_turns_further() {
    use Help::{Drift, Stable};
    for (kmh, stick) in [(30.0, None), (50.0, None), (30.0, Some(1.0))] {
        for trim in REAR_DRIVE {
            let scene = in_the_wet(trim, kmh, stick, Act::LetGo);
            let [drift] = came_of(scene, [Drift]);
            // (Held on: a stick let go in Stable doesn't catch the car, user's decision.)
            let held = in_the_wet(trim, kmh, stick, Act::Hold);
            let [stable] = came_of(held, [Stable]);
            assert!(!stable.spun && !drift.spun);
            assert!(drift.turned > stable.turned + 8.0, "{drift} {stable}");
            assert!((14.0..32.0).contains(&drift.held), "{drift}");
            assert!(drift.deepest < 32.0, "{drift}");
            // Let go, the gas still on: straight again, without swinging over.
            assert!(drift.snap < 3.0, "{drift}");
            assert!(drift.settled.is_some_and(|t| t < 3.5), "{drift}");
        }
    }
}

/// Countersteered out of that, the car comes straight without a snap; and the key held on
/// the other way for good, it turns that way, its tail let out calmly, no further than the
/// first time.
#[test]
fn a_countersteer_ends_the_slide_or_leads_calmly_into_the_other() {
    use Help::Drift;
    for trim in REAR_DRIVE {
        let [came] = came_of(in_the_wet(trim, 50.0, None, Act::Counter), [Drift]);
        assert!(!came.spun && came.snap < 5.0, "{came}");
        assert!(came.settled.is_some_and(|t| t < 2.5), "{came}");
        let [came] = came_of(in_the_wet(trim, 50.0, None, Act::Change), [Drift]);
        assert!(!came.spun && came.snap < 38.0, "{came}");
    }
}

/// Half the trigger lets the tail out less than all of it.
#[test]
fn the_trigger_sets_the_tails_angle() {
    for trim in REAR_DRIVE {
        let [half, full] = [Gas::Half, Gas::Full].map(|gas| {
            let scene = Scene {
                gas,
                ..in_the_wet(trim, 50.0, Some(1.0), Act::Hold)
            };
            came_of(scene, [Help::Drift])[0]
        });
        assert!(!half.spun && !full.spun && half.held > 3.0, "{half}");
        assert!(half.held < 0.75 * full.held, "{half} {full}");
    }
}

/// How far the tail is let out shrinks with speed: some 25° and more in town, less than that
/// at 80 km/h, and less again at 105.
#[test]
fn the_tail_is_let_out_less_at_speed() {
    for trim in REAR_DRIVE {
        let [town, road, fast] = [40.0, 80.0, 105.0].map(|kmh| {
            let scene = Scene {
                gas: Gas::Full,
                ..in_the_wet(trim, kmh, Some(1.0), Act::Hold)
            };
            came_of(scene, [Help::Drift])[0].held
        });
        assert!((24.0..32.0).contains(&town), "{town}");
        assert!(road < town - 2.0 && fast < road - 2.0, "{road} {fast}");
    }
}

/// In a slide none of them touches a wheel's steering (one the game can't tell from
/// the device either, `Profile::plain_wheel`: both ask for it without a stick), and with
/// the handbrake on keys and a stick steer as with the help off.
#[test]
fn a_wheel_and_the_handbrake_keep_the_help_out() {
    let terrain = terrain(Ground::Dry);
    let mut car = Car::spawn_at(setup("harlow.5-0"), &terrain, 0.0, 0.0, 0.0);
    let rotation = car.body.rotation;
    car.body.velocity = rotation * Vec3::new(5.0, 0.0, -14.0);
    car.body.angular_velocity = rotation * Vec3::new(0.0, 0.8, 0.0);
    let steer = |car: &Car, asked: Asked, help: Help| {
        let asked = Asked {
            countersteer_help: help.countersteer(),
            drift: (help == Help::Drift).then(Drifting::default),
            ..asked
        };
        filter::filtered(DriverInput::default(), &asked, Some(car), STEP).steer
    };
    let wheel = Asked {
        steer: Some(0.3),
        ..default()
    };
    // (Quick, so a step gets as far as its target.)
    let quick = filter::StickSteering {
        rate: 1e6,
        ..default()
    };
    let stick = Asked {
        steer: Some(1.0),
        stick: Some(quick),
        ..default()
    };
    let off = Help::Off;
    let without = steer(&car, stick, off);
    for help in Help::ALL {
        assert_eq!(steer(&car, wheel, help), 0.3);
        assert_eq!(steer(&car, stick, help) == without, help == off, "{help:?}");
    }
    car.controls.handbrake = 1.0;
    for help in Help::ALL {
        assert_eq!(steer(&car, stick, help), without, "{help:?}");
    }
}
