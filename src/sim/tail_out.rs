//! The countersteer help's modes (`filter::CountersteerHelp`) on the gas: turned into a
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
use crate::input::filter::{self, Asked, CountersteerHelp};
use crate::input::{DEFAULT_THROTTLE_BY_GEAR, throttle_limit};
use crate::terrain::Terrain;
use crate::weather::Kind;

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
fn run_on(
    scene: Scene,
    help: CountersteerHelp,
    setup: &CarSetup,
    terrain: &Terrain,
) -> Vec<Sample> {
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
        let asked = Asked {
            steer: scene.stick.map(|push| push * towards),
            stick: scene.stick.map(|_| default()),
            steer_keys: towards,
            throttle,
            throttle_keys: true,
            brake_keys: true,
            countersteer_help: help,
            ..default()
        };
        let input = DriverInput {
            traction_control: scene.traction_control,
            abs: true,
            handbrake_held: scene.act == Act::Handbrake && FLICK.contains(&t),
            ..default()
        };
        let input = filter::filtered(input, &asked, Some(&car), STEP);
        if matches!(help, CountersteerHelp::Off | CountersteerHelp::Stable) {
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
/// `HELP=Lively,Drift` only those modes, `TRACE=1` each run every 100 ms.
#[test]
#[ignore]
fn tail_runs() {
    let only = std::env::var("ONLY").unwrap_or_default();
    let modes = std::env::var("HELP").unwrap_or("Off,Stable,Lively,Drift".into());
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
                    for help in CountersteerHelp::ALL {
                        if !modes.contains(help.name()) {
                            continue;
                        }
                        let samples = run_on(scene, help, &setup, &grounds[at(108, 3)].1);
                        for s in samples.iter().step_by(12).filter(|_| trace) {
                            out += &format!(
                                "   {:4.1} s tail {:6.1} body {:6.1} yaw {:6.1} steer {:6.3} {:5.1} m/s\n",
                                s.t, s.tail, s.body, s.yaw, s.steer, s.speed
                            );
                        }
                        out += &format!("{name:52}{:7}{}\n", help.name(), came(scene, &samples));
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
fn came_of<const N: usize>(scene: Scene, helps: [CountersteerHelp; N]) -> [Came; N] {
    let (setup, terrain) = (setup(scene.trim), terrain(scene.ground));
    helps.map(|help| {
        let came = came(scene, &run_on(scene, help, &setup, &terrain));
        println!("{scene:?} {help:?}: {came}");
        came
    })
}

/// Turned into a bend with wheelspin at 30 and 50 km/h, on keys and a stick: Stable keeps the
/// tail in; Lively lets it out some 10° and Drift some 20°, held there steadily without a
/// spin, and the further out, the further the car turns the way steered.
#[test]
fn lively_and_drift_hold_the_tail_out_and_turn_further() {
    use CountersteerHelp::{Drift, Lively, Stable};
    for (kmh, stick) in [(30.0, None), (50.0, None), (30.0, Some(1.0))] {
        for trim in REAR_DRIVE {
            let scene = in_the_wet(trim, kmh, stick, Act::LetGo);
            let [lively, drift] = came_of(scene, [Lively, Drift]);
            // (Held on: a stick let go in Stable doesn't catch the car, user's decision.)
            let held = in_the_wet(trim, kmh, stick, Act::Hold);
            let [stable] = came_of(held, [Stable]);
            assert!(!stable.spun && !lively.spun && !drift.spun);
            assert!(lively.turned > stable.turned + 5.0, "{lively} {stable}");
            assert!(drift.turned > lively.turned + 3.0, "{drift} {lively}");
            assert!((8.0..17.0).contains(&lively.held), "{lively}");
            assert!((14.0..27.0).contains(&drift.held), "{drift}");
            assert!(
                lively.deepest < 24.0 && drift.deepest < 32.0,
                "{lively} {drift}"
            );
            // Let go, the gas still on: straight again, without swinging over.
            for came in [lively, drift] {
                assert!(came.snap < 3.0, "{came}");
                assert!(came.settled.is_some_and(|t| t < 3.5), "{came}");
            }
        }
    }
}

/// Countersteered out of that, the car comes straight without a snap; and the key held on
/// the other way for good, it turns that way, its tail let out calmly, no further than the
/// first time.
#[test]
fn a_countersteer_ends_the_slide_or_leads_calmly_into_the_other() {
    use CountersteerHelp::{Drift, Lively};
    for trim in REAR_DRIVE {
        for (help, most) in [(Lively, 17.0), (Drift, 27.0)] {
            let [came] = came_of(in_the_wet(trim, 50.0, None, Act::Counter), [help]);
            assert!(!came.spun && came.snap < 5.0, "{came}");
            assert!(came.settled.is_some_and(|t| t < 2.5), "{came}");
            let [came] = came_of(in_the_wet(trim, 50.0, None, Act::Change), [help]);
            assert!(!came.spun && came.snap < most, "{came}");
        }
    }
}

/// Half a push of the stick lets the tail out less than all of it.
#[test]
fn the_sticks_push_sets_the_tails_angle() {
    for trim in REAR_DRIVE {
        let [half, full] = [0.5, 1.0].map(|push| {
            let scene = in_the_wet(trim, 30.0, Some(push), Act::LetGo);
            came_of(scene, [CountersteerHelp::Drift])[0]
        });
        assert!(!half.spun && half.held > 3.0, "{half}");
        assert!(half.held < 0.75 * full.held, "{half} {full}");
    }
}

/// How far the tail is let out shrinks with speed: about 25° in town, half of that from 100
/// km/h, never that far at 150, and Drift no more than Lively there.
#[test]
fn the_tail_is_let_out_less_at_speed() {
    use CountersteerHelp::*;
    let tail = |help: CountersteerHelp, kmh: f32| help.tail(kmh / 3.6).map(f32::to_degrees);
    assert_eq!((tail(Off, 50.0), tail(Stable, 50.0)), (None, None));
    assert!((24.0..29.0).contains(&tail(Drift, 40.0).unwrap()));
    assert!((12.0..15.0).contains(&tail(Lively, 40.0).unwrap()));
    assert!(tail(Drift, 100.0).unwrap() < 14.0);
    assert!(tail(Drift, 150.0).unwrap() < 10.0);
    assert_eq!(tail(Drift, 150.0), tail(Lively, 150.0));
}

/// In a slide none of the modes touches a wheel's steering (one the game can't tell from
/// the device either, `Profile::plain_wheel`: both ask for it without a stick), and with
/// the handbrake on keys and a stick steer as with the help off.
#[test]
fn a_wheel_and_the_handbrake_keep_the_help_out() {
    let terrain = terrain(Ground::Dry);
    let mut car = Car::spawn_at(setup("harlow.5-0"), &terrain, 0.0, 0.0, 0.0);
    let rotation = car.body.rotation;
    car.body.velocity = rotation * Vec3::new(5.0, 0.0, -14.0);
    car.body.angular_velocity = rotation * Vec3::new(0.0, 0.8, 0.0);
    let steer = |car: &Car, asked: Asked, help: CountersteerHelp| {
        let asked = Asked {
            countersteer_help: help,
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
    let off = CountersteerHelp::Off;
    let without = steer(&car, stick, off);
    for help in CountersteerHelp::ALL {
        assert_eq!(steer(&car, wheel, help), 0.3);
        assert_eq!(steer(&car, stick, help) == without, help == off, "{help:?}");
    }
    car.controls.handbrake = 1.0;
    for help in CountersteerHelp::ALL {
        assert_eq!(steer(&car, stick, help), without, "{help:?}");
    }
}
