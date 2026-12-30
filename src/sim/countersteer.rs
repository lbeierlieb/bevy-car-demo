//! Countersteer help (`filter::Asked::countersteer_help`): slides on keys or a stick, with
//! the help and without. The car lifts off in a bend on asphalt or on grass, or runs with
//! its right-hand wheels on the grass beside the road and steers back onto it off the gas;
//! the driver notices the tail coming out, reacts after a while, steers the other way (the
//! key, or the stick fully over) and lets go once the car points where it goes, or holds
//! on. The printer is `countersteer_runs` (ignored). The help here is `Stable` alone;
//! `Drift`, which lets the tail out, is in `tail_out`, the driving mode Safe with it in `safe`.

use bevy::prelude::*;

use super::handling::slip_and_yaw;
use super::{STEP, step_car};
use crate::car::{Car, CarSetup, DriverInput};
use crate::input::filter::{self, Asked, CountersteerHelp};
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
    /// The same in a gear the driver holds: a low one, the engine brakes the rears hard.
    LiftOffIn(f32, i8),
    /// As `LiftOff` on grass.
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

/// How a run differs a little from the scene as it is, to see how clearly it decides.
#[derive(Clone, Copy, Debug)]
struct Nudge {
    /// The gas let go this much later (s), and the driver reacting this much later (s).
    lift: f32,
    reaction: f32,
    /// The front wheels turned this many times as far as the filter has them.
    steer: f32,
    /// The engine's displacement, and so its torque, this many times as much.
    power: f32,
}

impl Nudge {
    const NONE: Self = Self {
        lift: 0.0,
        reaction: 0.0,
        steer: 1.0,
        power: 1.0,
    };
}

/// `trim` on warm tires in `scene`, steered by `hands`, with `help`, the driver doing
/// `after` once it's caught: step by step.
fn run(trim: &str, scene: Scene, hands: Hands, help: Help, after: After) -> Vec<Sample> {
    run_nudged(trim, scene, hands, help, after, Nudge::NONE)
}

/// `run`, a little different (`nudge`).
fn run_nudged(
    trim: &str,
    scene: Scene,
    hands: Hands,
    help: Help,
    after: After,
    nudge: Nudge,
) -> Vec<Sample> {
    let (terrain, x, kmh) = match scene {
        Scene::LiftOff(kmh) | Scene::LiftOffIn(kmh, _) => (Terrain::flat(), 0.0, kmh),
        Scene::GrassLiftOff(kmh) => (Terrain::empty(), 0.0, kmh),
        // The road is 6 m wide along z: the right-hand wheels just past its edge.
        Scene::OffTheEdge(kmh) => (Terrain::flat_meadow(), 3.6, kmh),
    };
    let mut setup = factory(trim);
    setup.engine.build.hardware.stroke *= nudge.power;
    setup.engine.build.ecu.displacement *= nudge.power;
    let (lift, reaction) = (LIFT + nudge.lift, REACTION + nudge.reaction);
    let mut car = Car::spawn_at(setup, &terrain, x, 300.0, 0.0);
    car.warm_tires();
    car.parking_brake = false;
    let speed = kmh / 3.6;
    car.rolling(speed);
    let engine = car.setup.engine.clone();
    if engine.automatic.is_some() {
        let omega = speed / car.setup.rear.tire.radius;
        car.drivetrain.move_lever(&engine, 1, speed, omega);
    } else {
        let held = match scene {
            Scene::LiftOffIn(_, gear) => Some(gear),
            _ => None,
        };
        let gear = super::aero::gear_for(&car.setup, speed);
        // (In a gear of the driver's own nothing shifts by itself.)
        car.drivetrain.automatic = held.is_none();
        car.drivetrain.shift_to(&engine, held.unwrap_or(gear));
    }
    let bend = !matches!(scene, Scene::OffTheEdge(_));
    let (mut noticed, mut countering, mut done) = (None, false, false);
    let mut samples = Vec::new();
    let mut t = 0.0;
    let mut steer = 0.0;
    while t < lift + WATCH {
        let (slip, _) = slip_and_yaw(&car);
        let slip = slip.to_degrees();
        if t >= lift && noticed.is_none() && -slip > NOTICE {
            noticed = Some(t);
        }
        if noticed.is_some_and(|at| t > at + reaction) && !done {
            countering = true;
        }
        if countering && after == After::LetGo && -slip < 1.0 {
            (countering, done) = (false, true);
        }
        let towards = if countering {
            -1.0
        } else if done || (t < lift && !bend) {
            0.0
        } else {
            1.0
        };
        let countersteer_help = match help {
            Help::Catch if countering || done => CountersteerHelp::Stable,
            Help::Off | Help::Catch => CountersteerHelp::Off,
            Help::On => CountersteerHelp::Stable,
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
        if t < lift {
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
        // (The filter goes on from where it had the wheels.)
        if nudge.steer != 1.0 {
            car.controls.steer = steer;
        }
        let mut input = filter::filtered(input, &asked, Some(&car), STEP);
        assert_eq!(input.steer, steered_by_the_switch(&car, &asked, STEP));
        steer = input.steer;
        input.steer *= nudge.steer;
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

/// Where the filter steers with the help off or Stable, written out apart from Drift: the
/// choice was a switch before, and those two are to steer exactly as it did, off and on
/// (user's decision). `run` holds every step of its scenes to this, as does
/// `tail_out`. (For a stick at the default reach.)
// (The filter's own functions, for the same bits: it's one of the modules `lib.rs` allows them.)
#[allow(clippy::disallowed_methods)]
pub(super) fn steered_by_the_switch(car: &Car, asked: &Asked, dt: f32) -> f32 {
    use filter::*;
    let on = match asked.countersteer_help {
        CountersteerHelp::Off => false,
        CountersteerHelp::Stable => car.controls.handbrake == 0.0,
        other => panic!("{other:?} was no switch"),
    };
    let (setup, body, now) = (&car.setup, &car.body, car.controls.steer);
    let lock = setup.max_steer.max(1e-3);
    let steadying = |towards: f32| {
        let along = |axis: Vec3| body.velocity.dot(body.rotation * axis);
        let (forward, left) = (along(Vec3::NEG_Z), along(Vec3::NEG_X));
        if !on || towards == 0.0 || forward < 2.0 * KEY_WINDOW_SPEED {
            return None;
        }
        let up = body.rotation * Vec3::Y;
        let yaw = body.angular_velocity.dot(up);
        let unsprung: f32 = setup.corners.iter().map(|c| c.unsprung_mass).sum();
        let force: Vec3 = (car.corners.iter())
            .filter_map(|corner| corner.contact.as_ref().map(|contact| contact.force))
            .sum();
        let acceleration = force / (body.mass + unsprung).max(1.0) + Vec3::NEG_Y * 9.81;
        let speed = forward.hypot(left);
        let excess = yaw - body.velocity.cross(acceleration).dot(up) / (speed * speed);
        let rear = (left - setup.rear_z * yaw).abs().atan2(forward);
        let ramp = |x: f32, (from, full): (f32, f32)| ((x - from) / (full - from)).clamp(0.0, 1.0);
        let share = ramp(rear / setup.rear.tire.peak_angle(), HELP_SLIP)
            .max(ramp(towards.signum() * excess, HELP_SWING));
        let (middle, half) = key_window(setup, body, true);
        let steady = (middle - HELP_YAW * excess).clamp(middle - half, middle + half);
        (share > 0.0).then_some((share, steady))
    };
    let speed = car.forward_speed().abs();
    let (middle, half) = key_window(
        setup,
        body,
        asked.steer.is_some() || asked.steer_keys != 0.0,
    );
    let (target, rate) = match (asked.steer, asked.stick) {
        (Some(push), Some(stick)) => {
            assert_eq!(stick.reach, 1.0);
            let mut target = stick_target(setup, body, push, 1.0);
            if let Some((share, steady)) = steadying(push) {
                target += share * ((push.abs() * steady / lock).clamp(-1.0, 1.0) - target);
            }
            (target, stick.rate)
        }
        (Some(steer), None) => return steer,
        (None, _) => {
            let keys = asked.steer_keys;
            let mut target = keys.clamp((middle - half) / lock, (middle + half) / lock);
            if let Some((share, steady)) = steadying(keys) {
                target += share * (steady / lock - target);
            }
            (target.clamp(-1.0, 1.0), KEY_STEER_RATE)
        }
    };
    let back = (target - now) * now < 0.0 || (target - now) * (middle / lock - now) > 0.0;
    let most = dt
        * if back {
            rate * KEY_STEER_RETURN_RATE / KEY_STEER_RATE / (1.0 + speed / KEY_RETURN_HALF)
        } else {
            rate / (1.0 + speed / KEY_STEER_HALF)
        };
    (now + (target - now).clamp(-most, most)).clamp(-1.0, 1.0)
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
    outcome_from(samples, after, LIFT)
}

/// `outcome`, the gas let go at `lift` (s).
fn outcome_from(samples: &[Sample], after: After, lift: f32) -> Outcome {
    let from: Vec<&Sample> = samples.iter().filter(|s| s.t >= lift).collect();
    let deepest = from.iter().map(|s| -s.slip).fold(0.0, f32::max);
    let spun = from.iter().any(|s| s.slip.abs() > 60.0);
    let at = from.iter().position(|s| -s.slip == deepest).unwrap_or(0);
    let snap = from[at..].iter().map(|s| s.slip).fold(0.0, f32::max);
    let calm = |s: &Sample| s.slip.abs() < 3.0 && (after == After::Hold || s.yaw.abs() < 5.0);
    let settled = match from.iter().rposition(|s| !calm(s)) {
        None => Some(0.0),
        Some(last) if last + 1 < from.len() && !spun => Some(from[last + 1].t - lift),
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
                        Scene::LiftOffIn(110.0, 2),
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

/// How clearly a scene decides: the Harlow 5.0 lifting off in second at speeds around the
/// test's, each a little different (`Nudge`). The verdicts of
/// `the_harlow_lifting_off_in_second_is_caught_on_keys` should be the same in all of them.
/// `cargo test --profile release-dev lift_off_margins -- --ignored --nocapture` (`TRIM`,
/// `SPEEDS=a,b` in km/h, `GEAR`: 0 for the one that suits the speed).
#[test]
#[ignore]
fn lift_off_margins() {
    let var = |name: &str, or: &str| std::env::var(name).unwrap_or(or.into());
    let trim = var("TRIM", "harlow.5-0");
    let gear: i8 = var("GEAR", "2").parse().unwrap();
    let speeds = var("SPEEDS", "100,104,107,110,113,116");
    let base = Nudge::NONE;
    let nudges = [
        base,
        Nudge {
            power: 0.95,
            ..base
        },
        Nudge {
            power: 1.05,
            ..base
        },
        Nudge {
            steer: 0.97,
            ..base
        },
        Nudge {
            steer: 1.03,
            ..base
        },
        Nudge { lift: -0.1, ..base },
        Nudge { lift: 0.1, ..base },
        Nudge {
            reaction: -0.05,
            ..base
        },
        Nudge {
            reaction: 0.05,
            ..base
        },
    ];
    let lines: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (speeds.split(','))
            .map(|kmh| {
                let trim = &trim;
                scope.spawn(move || {
                    let kmh: f32 = kmh.parse().unwrap();
                    let scene = match gear {
                        0 => Scene::LiftOff(kmh),
                        gear => Scene::LiftOffIn(kmh, gear),
                    };
                    let mut out = String::new();
                    for nudge in nudges {
                        out += &format!("{trim} {scene:?} {nudge:?}\n");
                        for after in [After::LetGo, After::Hold] {
                            for help in [Help::Off, Help::Catch, Help::On] {
                                let samples =
                                    run_nudged(trim, scene, Hands::Keys, help, after, nudge);
                                let came = outcome_from(&samples, after, LIFT + nudge.lift);
                                out += &format!("  {after:?} {help:?}: {came}\n");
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

/// Lifting off in a fast bend in second gear, the engine braking the rears hard: the Harlow
/// 5.0 spins without the help, let go or held (the tail 15° out and more before that); helped
/// from the catch it swings back a degree and settles in under two seconds, on all along the
/// tail comes out 6°. It decides clearly, a few km/h either way too, as with a little more or less
/// power, steering, or the lift and the driver a little later (`lift_off_margins`). In the gear
/// that suits the speed the tail comes out only about as far as the driver notices at all
/// (`NOTICE`), so whether there was a slide to catch was a matter of chance.
#[test]
fn the_harlow_lifting_off_in_second_is_caught_on_keys() {
    for kmh in [107.0, 110.0, 113.0] {
        let scene = Scene::LiftOffIn(kmh, 2);
        caught_and_let_go("harlow.5-0", scene, Hands::Keys, 9.0);
        caught_and_held("harlow.5-0", scene, Hands::Keys);
    }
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
