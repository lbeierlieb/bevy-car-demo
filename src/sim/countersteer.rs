//! Countersteer help (`filter::Asked::countersteer_help`): slides on keys or a stick, with
//! the help and without. The car lifts off in a bend on asphalt or on grass, or runs with
//! its right-hand wheels on the grass beside the road and steers back onto it off the gas;
//! the driver notices the tail coming out, reacts after a while, steers the other way (the
//! key, or the stick fully over) and lets go once the car points where it goes, or holds
//! on. The printer is `countersteer_runs` (ignored).

use bevy::prelude::*;

use super::handling::slip_and_yaw;
use super::{STEP, step_car};
use crate::car::{Car, CarSetup, DriverInput};
use crate::input::filter::{self, Asked};
use crate::terrain::Terrain;

fn factory(trim: &str) -> CarSetup {
    CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("a trim")
}

/// How the driver steers.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hands {
    Keys,
    /// A pad's stick at the default settings, pushed fully over.
    Stick,
}

/// What the driver does once the countersteer has brought the car straight.
#[derive(Clone, Copy, Debug, PartialEq)]
enum After {
    /// Lets go.
    LetGo,
    /// Holds the countersteer on for good.
    Hold,
}

/// The help: off, on only from the countersteer (the slide comes as it does without), or
/// on all along (as the game has it: some slides don't come at all).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Help {
    Off,
    Catch,
    On,
}

/// Where the slide comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scene {
    /// A left bend on asphalt at `kmh`, the left key held (or the stick fully left) with
    /// the speed held on the gas, then off the gas key.
    LiftOff(f32),
    /// The same on grass.
    GrassLiftOff(f32),
    /// Straight on at `kmh` with the right-hand wheels on the grass beside the road, then
    /// steering left back onto it, off the gas key.
    OffTheEdge(f32),
}

/// When the gas is let go (and, off the edge, the car steered back), s into the run.
const LIFT: f32 = 2.5;
/// How far the tail must be out before the driver notices (°), and how long they take to
/// react (s).
const NOTICE: f32 = 5.0;
const REACTION: f32 = 0.3;
/// How long the run goes on after the lift (s).
const WATCH: f32 = 6.0;

/// A step of a run: the time (s), the body's slip angle (°, positive the nose right of
/// where the car goes) and yaw rate (°/s, positive left).
#[derive(Clone, Copy, Debug)]
struct Sample {
    t: f32,
    slip: f32,
    yaw: f32,
    steer: f32,
}

/// `trim` on warm tires in `scene`, steered by `hands`, with `help`, the driver doing
/// `after` once it's caught: step by step.
fn run(trim: &str, scene: Scene, hands: Hands, help: Help, after: After) -> Vec<Sample> {
    let (terrain, x, kmh) = match scene {
        Scene::LiftOff(kmh) => (Terrain::flat(), 0.0, kmh),
        Scene::GrassLiftOff(kmh) => (Terrain::empty(), 0.0, kmh),
        // The road is 6 m wide along z: the right-hand wheels just past its edge.
        Scene::OffTheEdge(kmh) => (Terrain::flat_meadow(), 3.6, kmh),
    };
    let mut car = Car::spawn_at(factory(trim), &terrain, x, 300.0, 0.0);
    car.warm_tires();
    car.parking_brake = false;
    let speed = kmh / 3.6;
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
    let bend = !matches!(scene, Scene::OffTheEdge(_));
    let (mut noticed, mut countering, mut done) = (None, false, false);
    let mut samples = Vec::new();
    let mut t = 0.0;
    while t < LIFT + WATCH {
        let (slip, _) = slip_and_yaw(&car);
        let slip = slip.to_degrees();
        if t >= LIFT && noticed.is_none() && -slip > NOTICE {
            noticed = Some(t);
        }
        if noticed.is_some_and(|at| t > at + REACTION) && !done {
            countering = true;
        }
        if countering && after == After::LetGo && -slip < 1.0 {
            (countering, done) = (false, true);
        }
        let towards = if countering {
            -1.0
        } else if done || (t < LIFT && !bend) {
            0.0
        } else {
            1.0
        };
        let countersteer_help = match help {
            Help::Off => false,
            Help::Catch => countering || done,
            Help::On => true,
        };
        let mut asked = match hands {
            Hands::Keys => Asked {
                steer_keys: towards,
                ..default()
            },
            Hands::Stick => Asked {
                steer: Some(towards),
                stick: Some(filter::StickSteering::default()),
                ..default()
            },
        };
        asked.countersteer_help = countersteer_help;
        if t < LIFT {
            // The speed held on an analogue pedal (the bend slows the car).
            asked.throttle = (0.4 + 0.5 * (speed - car.forward_speed())).clamp(0.0, 1.0);
        } else {
            asked.throttle_keys = true;
            asked.brake_keys = true;
        }
        let input = DriverInput {
            traction_control: true,
            abs: true,
            ..default()
        };
        let input = filter::filtered(input, &asked, Some(&car), STEP);
        car.drive(&input, STEP);
        step_car(&mut car, &terrain, STEP);
        t += STEP;
        let (slip, yaw) = slip_and_yaw(&car);
        samples.push(Sample {
            t,
            slip: slip.to_degrees(),
            yaw: yaw.to_degrees(),
            steer: car.controls.steer,
        });
    }
    samples
}

/// What a slide came to, from the lift: the deepest slip with the tail out (°), whether
/// the car spun (past 60°), the most it slid the other way after the deepest (°, the
/// snap), how long until it settled (s: the slip under 3° for good and, let go, the yaw
/// under 5°/s; `None` if never or spun), and the slip and yaw at the end.
#[derive(Clone, Copy, Debug)]
struct Outcome {
    deepest: f32,
    spun: bool,
    snap: f32,
    settled: Option<f32>,
    end: (f32, f32),
}

impl std::fmt::Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let settled = self.settled.map_or("never".into(), |t| format!("{t:.2} s"));
        write!(
            f,
            "deepest {:5.1}°{} snap {:5.1}°, settled {settled:>7}, end slip {:5.1}° yaw {:6.1}°/s",
            self.deepest.min(99.0),
            if self.spun { " SPUN" } else { "     " },
            self.snap.min(99.0),
            self.end.0,
            self.end.1,
        )
    }
}

fn outcome(samples: &[Sample], after: After) -> Outcome {
    let from: Vec<&Sample> = samples.iter().filter(|s| s.t >= LIFT).collect();
    let deepest = from.iter().map(|s| -s.slip).fold(0.0, f32::max);
    let spun = from.iter().any(|s| s.slip.abs() > 60.0);
    let at = from.iter().position(|s| -s.slip == deepest).unwrap_or(0);
    let snap = from[at..].iter().map(|s| s.slip).fold(0.0, f32::max);
    let calm = |s: &Sample| s.slip.abs() < 3.0 && (after == After::Hold || s.yaw.abs() < 5.0);
    let settled = match from.iter().rposition(|s| !calm(s)) {
        None => Some(0.0),
        Some(last) if last + 1 < from.len() && !spun => Some(from[last + 1].t - LIFT),
        Some(_) => None,
    };
    let last = from.last().expect("a run");
    Outcome {
        deepest,
        spun,
        snap,
        settled,
        end: (last.slip, last.yaw),
    }
}

fn outcome_of(trim: &str, scene: Scene, hands: Hands, help: Help, after: After) -> Outcome {
    let out = outcome(&run(trim, scene, hands, help, after), after);
    println!("{trim} {scene:?} {hands:?} {after:?} help {help:?}: {out}");
    out
}

/// Prints the runs: `cargo test --profile release-dev countersteer_runs -- --ignored
/// --nocapture` (`TRIMS=a,b` for other trims, `SCENES=…` only the scenes whose name holds
/// it, `TRACE=…` traces the runs whose line holds it, every 50 ms).
#[test]
#[ignore]
fn countersteer_runs() {
    let trims = std::env::var("TRIMS")
        .unwrap_or("shrike.4-0-r,shrike.3-7-tt,merrow.r80,harlow.5-0,vireo.2-0".into());
    let scenes = std::env::var("SCENES").unwrap_or_default();
    let trace = std::env::var("TRACE").ok();
    let lines: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (trims.split(','))
            .map(|trim| {
                let (scenes, trace) = (&scenes, &trace);
                scope.spawn(move || {
                    let mut out = String::new();
                    for scene in [
                        Scene::LiftOff(140.0),
                        Scene::GrassLiftOff(40.0),
                        Scene::OffTheEdge(80.0),
                    ] {
                        if !format!("{scene:?}").contains(scenes.as_str()) {
                            continue;
                        }
                        for hands in [Hands::Keys, Hands::Stick] {
                            for after in [After::LetGo, After::Hold] {
                                for help in [Help::Off, Help::Catch, Help::On] {
                                    let name = format!("{trim} {scene:?} {hands:?} {after:?} {help:?}");
                                    let samples = run(trim, scene, hands, help, after);
                                    let tracing = trace.as_ref().is_some_and(|t| name.contains(t.as_str()));
                                    for s in samples.iter().filter(|s| {
                                        tracing && s.t >= LIFT - 0.2 && ((s.t / STEP).round() as usize).is_multiple_of(6)
                                    }) {
                                        out += &format!(
                                            "    t {:5.2} slip {:6.1}° yaw {:6.1}°/s steer {:6.3}\n",
                                            s.t, s.slip, s.yaw, s.steer
                                        );
                                    }
                                    out += &format!("{name:52} {}\n", outcome(&samples, after));
                                }
                            }
                        }
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for line in lines {
        print!("{line}");
    }
}

/// `trim` in `scene` steered by `hands`, the driver letting go once straight: without the
/// help the car spins or snaps back past `snap_off`° the other way; helped from the
/// countersteer, and all along, it doesn't spin, snaps back less than 3.5° and settles
/// within 2.6 s (or, on all along, the slide doesn't come).
fn caught_and_let_go(trim: &str, scene: Scene, hands: Hands, snap_off: f32) {
    let off = outcome_of(trim, scene, hands, Help::Off, After::LetGo);
    assert!(off.spun || off.snap > snap_off, "{trim} without: {off}");
    for help in [Help::Catch, Help::On] {
        let out = outcome_of(trim, scene, hands, help, After::LetGo);
        if out.deepest < NOTICE {
            // On all along, the help kept the slide from coming.
            assert!(help == Help::On && !out.spun, "{trim} {help:?}: {out}");
            continue;
        }
        assert!(
            !out.spun && out.snap < 3.5 && out.settled.is_some_and(|t| t < 2.6),
            "{trim} {help:?}: {out}"
        );
    }
}

/// The same, the driver holding the countersteer on for good: without the help the car
/// spins the other way; with it, it turns that way steadily as a held key turns it (the
/// slip back under 9°, then under 4° and turning right at over 10°/s at the end).
fn caught_and_held(trim: &str, scene: Scene, hands: Hands) {
    let off = outcome_of(trim, scene, hands, Help::Off, After::Hold);
    assert!(off.spun, "{trim} without: {off}");
    for help in [Help::Catch, Help::On] {
        let out = outcome_of(trim, scene, hands, help, After::Hold);
        if out.deepest < NOTICE {
            assert!(help == Help::On && !out.spun, "{trim} {help:?}: {out}");
            continue;
        }
        assert!(
            !out.spun && out.snap < 9.0 && out.end.0.abs() < 4.0 && out.end.1 < -10.0,
            "{trim} {help:?}: {out}"
        );
    }
}

/// Off the edge at 80 km/h on keys, rear-engined (without the help: snapping back 10.4°,
/// spun held on; helped from the catch 1.2° and settled in 2.0 s, held on 5.8°).
#[test]
fn the_shrike_off_the_edge_is_caught_on_keys() {
    caught_and_let_go("shrike.4-0-r", Scene::OffTheEdge(80.0), Hands::Keys, 9.0);
    caught_and_held("shrike.4-0-r", Scene::OffTheEdge(80.0), Hands::Keys);
}

/// The same on a stick pushed fully over (without the help it spins let go too).
#[test]
fn the_shrike_off_the_edge_is_caught_on_a_stick() {
    caught_and_let_go("shrike.4-0-r", Scene::OffTheEdge(80.0), Hands::Stick, 9.0);
    caught_and_held("shrike.4-0-r", Scene::OffTheEdge(80.0), Hands::Stick);
}

/// Off the edge, mid-engined (without the help it spins either way).
#[test]
fn the_merrow_off_the_edge_is_caught_on_keys() {
    caught_and_let_go("merrow.r80", Scene::OffTheEdge(80.0), Hands::Keys, 9.0);
    caught_and_held("merrow.r80", Scene::OffTheEdge(80.0), Hands::Keys);
}

/// Off the edge, front-engined rear drive (without the help snapping back 29°).
#[test]
fn the_harlow_off_the_edge_is_caught_on_keys() {
    caught_and_let_go("harlow.5-0", Scene::OffTheEdge(80.0), Hands::Keys, 9.0);
    caught_and_held("harlow.5-0", Scene::OffTheEdge(80.0), Hands::Keys);
}

/// Off the edge, front drive (without the help it spins).
#[test]
fn the_vireo_off_the_edge_is_caught_on_keys() {
    caught_and_let_go("vireo.2-0", Scene::OffTheEdge(80.0), Hands::Keys, 9.0);
    caught_and_held("vireo.2-0", Scene::OffTheEdge(80.0), Hands::Keys);
}

/// Lifting off in a bend at 140 km/h: the Harlow 5.0 spins without the help (helped from
/// the catch, 3° back and settled in 1.6 s; on all along, it doesn't slide past 4°). How
/// it goes without the help is a knife-edge a few km/h either way (see the backlog).
#[test]
fn the_harlow_lifting_off_at_140_is_caught_on_keys() {
    caught_and_let_go("harlow.5-0", Scene::LiftOff(140.0), Hands::Keys, 9.0);
    caught_and_held("harlow.5-0", Scene::LiftOff(140.0), Hands::Keys);
}

/// Lifting off in a bend on grass at 40 km/h, the Merrow spins before the driver reacts;
/// with the help on all along, the key held into the bend keeps the tail from coming out.
#[test]
fn the_merrow_lifting_off_on_grass_doesnt_spin_with_the_help() {
    let scene = Scene::GrassLiftOff(40.0);
    let off = outcome_of("merrow.r80", scene, Hands::Keys, Help::Off, After::LetGo);
    assert!(off.spun, "without: {off}");
    let on = outcome_of("merrow.r80", scene, Hands::Keys, Help::On, After::LetGo);
    assert!(!on.spun && on.deepest < 5.0, "with: {on}");
}
