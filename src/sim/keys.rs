//! Driving on keys and buttons: gas and brake ramp in (`filter::KEY_GAS_RISE`), as key
//! steering turns the wheels gradually, so a full press doesn't upset the car. The
//! controls go through the game's filter (`input::filter`) before the car takes them.
//! A pad's stick too, by the profile's mode, at the end.

use bevy::prelude::*;

use super::handling::with_knuckles;
use super::{STEP, step_car};
use crate::car::{Car, CarSetup, DriverInput};
use crate::input::filter::{self, Asked, CountersteerHelp};
use crate::terrain::Terrain;

/// Gas and brake on keys (or analogue, `keys` false).
fn pedals(throttle: f32, brake: f32, keys: bool) -> Asked {
    Asked {
        throttle,
        brake,
        throttle_keys: keys,
        brake_keys: keys,
        ..default()
    }
}

/// What a gas key gives in `gear` for the printers' and tests' plain drivers, to compare the driving
/// modes with: a beginner's care not to spin the wheels, 60 % in first and reverse, 80 % in second,
/// all of it from third and in neutral.
pub(super) fn careful_gas(gear: i8) -> f32 {
    match gear {
        -1 | 1 => 0.6,
        2 => 0.8,
        _ => 1.0,
    }
}

/// The aids on, as for a keyboard.
fn aids() -> DriverInput {
    DriverInput {
        traction_control: true,
        abs: true,
        ..default()
    }
}

/// `car` driven a step by what's `asked`, through the filter, the rest of the input
/// `input`.
fn drive_one(car: &mut Car, asked: &Asked, input: DriverInput) {
    let input = filter::filtered(input, asked, Some(car), STEP);
    car.drive(&input, STEP);
}

fn drive(car: &mut Car, asked: Asked, steps: usize) {
    for _ in 0..steps {
        drive_one(car, &asked, aids());
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 2e-3
}

/// A press rises at its rate, a release falls at its (faster) one; an analogue pedal is
/// where it's pushed at once; asked for more, the gas rises on.
#[test]
fn pedals_on_keys_ramp_and_analogue_ones_dont() {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
    let c = |car: &Car| (car.controls.throttle, car.controls.brake);
    // Gas: half in 0.2 s, full in 0.4 s, off from full in 0.125 s.
    drive(&mut car, pedals(1.0, 0.0, true), 24);
    assert!(near(c(&car).0, 0.5), "{:?}", c(&car));
    drive(&mut car, pedals(1.0, 0.0, true), 30);
    assert_eq!(c(&car).0, 1.0);
    drive(&mut car, pedals(0.0, 0.0, true), 6);
    assert!(near(c(&car).0, 0.6), "{:?}", c(&car));
    drive(&mut car, pedals(0.0, 0.0, true), 10);
    assert!(near(c(&car).0, 0.0), "{:?}", c(&car));
    // Brake: 0.4 after 0.1 s, full after 0.25 s, half off 0.05 s after letting go.
    drive(&mut car, pedals(0.0, 1.0, true), 12);
    assert!(near(c(&car).1, 0.4), "{:?}", c(&car));
    drive(&mut car, pedals(0.0, 1.0, true), 20);
    assert_eq!(c(&car).1, 1.0);
    drive(&mut car, pedals(0.0, 0.0, true), 6);
    assert!(near(c(&car).1, 0.5), "{:?}", c(&car));
    drive(&mut car, pedals(0.0, 0.0, true), 6);
    assert!(near(c(&car).1, 0.0), "{:?}", c(&car));
    // Analogue: at once, either way.
    drive(&mut car, pedals(0.7, 0.3, false), 1);
    assert_eq!(c(&car), (0.7, 0.3));
    drive(&mut car, pedals(0.0, 0.0, false), 1);
    assert_eq!(c(&car), (0.0, 0.0));
    // Asked for a part of it (0.6), the gas is there sooner; then asked for all, it rises on at
    // the same rate.
    drive(&mut car, pedals(0.6, 0.0, true), 36);
    assert!(near(c(&car).0, 0.6), "{:?}", c(&car));
    drive(&mut car, pedals(1.0, 0.0, true), 12);
    assert!(near(c(&car).0, 0.85), "{:?}", c(&car));
    drive(&mut car, pedals(1.0, 0.0, true), 12);
    assert_eq!(c(&car).0, 1.0);
}

/// `setup` launched in first from standing with the gas key (or an analogue pedal, `keys`
/// false) held for 1.5 s, traction control on or off (`tc`): how much the driven wheels spun (m: their
/// rims' travel past the car's) and how far the car went (m).
fn launch(setup: CarSetup, keys: bool, tc: bool) -> (f32, f32) {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    car.parking_brake = false;
    car.drivetrain.gear = 1;
    let start = car.body.position;
    let asked = pedals(1.0, 0.0, keys);
    let input = DriverInput {
        traction_control: tc,
        ..aids()
    };
    let mut spin = 0.0;
    for _ in 0..(1.5 / STEP) as usize {
        drive_one(&mut car, &asked, input);
        step_car(&mut car, &terrain, STEP);
        spin += (car.shaft_speed() - car.forward_speed()).max(0.0) * STEP;
    }
    (spin, car.body.position.distance(start))
}

/// A strong car launched on the gas key spins its wheels less than with the gas full at
/// once, and isn't slower off the line for it. The Harlow 5.0, spun (m) and gone (m):
/// traction control on (keys' default) 3.2 and 4.9 at once, 1.3 and 4.9 ramped; off,
/// 22.3 and 4.0 against 17.7 and 4.1 (the ramp is over in 0.4 s: a burnout's a burnout).
/// The Vireo 2.0: on 1.8 against 0.8, off 10.4 against 6.7.
#[test]
fn a_launch_on_keys_spins_less() {
    let setup = with_knuckles("harlow.5-0", "knuckle.standard");
    for (tc, most) in [(true, 0.6), (false, 0.85)] {
        let (at_once, went_at_once) = launch(setup.clone(), false, tc);
        let (ramped, went_ramped) = launch(setup.clone(), true, tc);
        println!(
            "traction control {tc}: spun {at_once:.2} m at once, {ramped:.2} m ramped; \
             went {went_at_once:.1}, {went_ramped:.1} m"
        );
        assert!(ramped < most * at_once, "{ramped} against {at_once}");
        // Within a tenth (from 5 %): on dampers stiffer in rebound than bump the ramp's
        // launch goes 3.8 m against 4.1 with traction control (linear ones: 4.3 and 4.5).
        assert!(
            went_ramped > 0.9 * went_at_once,
            "{went_ramped} against {went_at_once}"
        );
    }
}

/// The Vireo moving at `speed` (m/s) straight on, its controls driven but not the car (the
/// keys' rates only look at the speed): the front wheels (share of full lock) after a
/// tap of the left key for `tap` s, and `back` s after it's let go.
fn tapped(speed: f32, tap: f32, back: f32) -> (f32, f32) {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
    car.body.velocity = car.body.rotation * Vec3::NEG_Z * speed;
    let keys = |left| Asked {
        steer_keys: left,
        ..default()
    };
    drive(&mut car, keys(1.0), (tap / STEP).round() as usize);
    let turned = car.controls.steer;
    drive(&mut car, keys(0.0), (back / STEP).round() as usize);
    (turned, car.controls.steer)
}

/// A tap of 0.1 s at 30 m/s turns the wheels about a third as far as at walking pace, and
/// letting go brings them back about as quickly as it put them there.
#[test]
fn the_keys_steer_slower_at_speed() {
    let (walking, _) = tapped(1.4, 0.1, 0.0);
    let (fast, back) = tapped(30.0, 0.1, 0.03);
    println!("0.1 s tap: {walking:.4} walking, {fast:.4} at 30 m/s, {back:.4} 0.03 s after");
    assert!(
        (fast / walking - 0.36).abs() < 0.02,
        "{fast} against {walking}"
    );
    assert!(back < 0.01, "{back}: back in 0.03 s");
}

/// One step of a run on keys: the time (s), the front wheels (share of lock), how far
/// they point off the way the front axle goes (°), the body's slip angle (°, positive the
/// car's nose right of where it goes) and yaw rate (°/s, positive left), and the speed
/// (m/s).
#[derive(Clone, Copy, Debug)]
struct Sample {
    t: f32,
    steer: f32,
    front_slip: f32,
    body_slip: f32,
    yaw: f32,
    speed: f32,
}

fn sample(car: &Car, t: f32) -> Sample {
    let (middle, _) = filter::key_window(&car.setup, &car.body, true);
    let (slip, yaw) = super::handling::slip_and_yaw(car);
    Sample {
        t,
        steer: car.controls.steer,
        front_slip: (car.controls.steer * car.setup.max_steer - middle).to_degrees(),
        body_slip: slip.to_degrees(),
        yaw: yaw.to_degrees(),
        speed: car.body.velocity.length(),
    }
}

/// `setup` on warm tires brought up to `speed` (m/s) straight on, on the automatic, then
/// driven for `seconds` by `keys` (the time since, and the car: what's asked for; the
/// throttle left at 0 holds the speed by an analogue pedal; it may nudge the car too):
/// what happened, step by step.
fn on_keys(
    setup: CarSetup,
    speed: f32,
    seconds: f32,
    mut keys: impl FnMut(f32, &mut Car) -> Asked,
) -> Vec<Sample> {
    pulling(setup, speed, seconds, |t, car| (keys(t, car), false))
}

/// The same, `keys` also saying whether the handbrake is held.
fn pulling(
    setup: CarSetup,
    speed: f32,
    seconds: f32,
    mut keys: impl FnMut(f32, &mut Car) -> (Asked, bool),
) -> Vec<Sample> {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    car.parking_brake = false;
    car.drivetrain.automatic = true;
    car.drivetrain.gear = 1;
    let hold = |car: &Car| (0.3 + 0.5 * (speed - car.forward_speed())).clamp(0.0, 1.0);
    let mut t = 0.0;
    while car.forward_speed() < speed && t < 60.0 {
        drive_one(&mut car, &pedals(1.0, 0.0, false), aids());
        step_car(&mut car, &terrain, STEP);
        t += STEP;
    }
    assert!(
        car.forward_speed() >= speed,
        "up to {speed} m/s: {} in {t} s, gear {}",
        car.forward_speed(),
        car.drivetrain.gear
    );
    let mut samples = Vec::new();
    for step in 0..(seconds / STEP) as usize {
        let t = step as f32 * STEP;
        let (mut asked, handbrake_held) = keys(t, &mut car);
        if asked.throttle == 0.0 && asked.brake == 0.0 && !handbrake_held {
            asked.throttle = hold(&car);
        }
        let input = DriverInput {
            handbrake_held,
            ..aids()
        };
        drive_one(&mut car, &asked, input);
        step_car(&mut car, &terrain, STEP);
        samples.push(sample(&car, t + STEP));
    }
    samples
}

/// The keys steering `left`, with the countersteer help as the game has it by default.
fn steering(left: f32) -> Asked {
    Asked {
        steer_keys: left,
        countersteer_help: CountersteerHelp::Stable,
        ..default()
    }
}

/// What a slide came to, from the step it was provoked: the deepest body slip (°, the
/// rear out of the bend), whether the car spun (sideways or worse: 75°), the most it
/// slipped the other way after (°, the snap back), how often the yaw rate changed sign
/// after (beyond ±5°/s: swinging to and fro), and the body slip and yaw rate at the end.
#[derive(Debug)]
struct Caught {
    deepest: f32,
    spun: bool,
    snap_back: f32,
    swings: usize,
    end: (f32, f32),
}

fn caught(samples: &[Sample], from: f32) -> Caught {
    let after: Vec<&Sample> = samples.iter().filter(|s| s.t >= from).collect();
    let deepest = after.iter().map(|s| -s.body_slip).fold(0.0, f32::max);
    let spun = after.iter().any(|s| s.body_slip.abs() > 75.0);
    let at = after
        .iter()
        .position(|s| -s.body_slip == deepest)
        .unwrap_or(0);
    let snap_back = after[at..].iter().map(|s| s.body_slip).fold(0.0, f32::max);
    let (mut swings, mut sign) = (0, 0.0f32);
    for s in &after[at..] {
        if s.yaw.abs() > 5.0 {
            if sign != 0.0 && s.yaw.signum() != sign {
                swings += 1;
            }
            sign = s.yaw.signum();
        }
    }
    let last = after.last().expect("a run");
    Caught {
        deepest,
        spun,
        snap_back,
        swings,
        end: (last.body_slip, last.yaw),
    }
}

/// A left bend at `speed` with the front wheels turned to `bend` of the lock (a wheel's,
/// for 2 s), then on keys: the handbrake pulled for `pull` s and `catch` driving (the
/// time since the pull began, and the car). The pull begins at 2 s.
fn handbrake_slide(
    setup: CarSetup,
    speed: f32,
    bend: f32,
    pull: f32,
    mut catch: impl FnMut(f32, &Car) -> Asked,
) -> Vec<Sample> {
    pulling(setup, speed, 7.0, |t, car| {
        if t < 2.0 {
            let wheel = Asked {
                steer: Some(bend),
                ..default()
            };
            (wheel, false)
        } else {
            (catch(t - 2.0, car), t < 2.0 + pull)
        }
    })
}

/// A driver on keys catching a slide: `reaction` s after the rear is `notice`° out, the key
/// against it while it's still swinging out (the yaw rate the bend's way), let go once
/// it swings back.
fn key_catcher(reaction: f32) -> impl FnMut(f32, &Car) -> Asked {
    const NOTICE: f32 = 5.0;
    let mut noticed: Option<f32> = None;
    move |t, car| {
        let s = sample(car, t);
        if noticed.is_none() && -s.body_slip > NOTICE {
            noticed = Some(t);
        }
        let against =
            noticed.is_some_and(|at| t > at + reaction) && s.yaw > 0.0 && -s.body_slip > 2.0;
        steering(if against { -1.0 } else { 0.0 })
    }
}

/// Prints runs on keys: `cargo test --profile release-dev key_runs -- --ignored
/// --nocapture` (`TRACE=…` traces the runs whose name holds it, every 50 ms).
#[test]
#[ignore]
fn key_runs() {
    let trace = std::env::var("TRACE").ok();
    let show = |name: &str, samples: &[Sample]| {
        let tracing = trace.as_ref().is_some_and(|t| name.contains(t.as_str()));
        for s in samples
            .iter()
            .filter(|s| tracing && ((s.t / STEP).round() as usize).is_multiple_of(6))
        {
            println!(
                "  t {:5.2} steer {:6.3} front slip {:6.1}° body slip {:6.1}° yaw {:6.1}°/s speed {:5.1}",
                s.t, s.steer, s.front_slip, s.body_slip, s.yaw, s.speed
            );
        }
    };
    for trim in ["vireo.2-0", "harlow.5-0", "merrow.r80"] {
        let setup = with_knuckles(trim, "knuckle.standard");
        println!(
            "{trim}: lock {:.1}°, front peak slip {:.1}°",
            setup.max_steer.to_degrees(),
            setup.front.tire.peak_angle().to_degrees()
        );
        for kmh in [100.0, 130.0] {
            let held = on_keys(setup.clone(), kmh / 3.6, 4.0, |_, _| steering(1.0));
            let name = format!("{trim} left key held at {kmh} km/h");
            show(&name, &held);
            let last = held.last().unwrap();
            let spun = held.iter().any(|s| s.body_slip.abs() > 30.0);
            println!(
                "  key held at {kmh} km/h: steer {:.3} front slip {:.1}° body slip {:.1}° yaw {:.1}°/s ({:.2} g){}",
                last.steer,
                last.front_slip,
                last.body_slip,
                last.yaw,
                last.yaw.to_radians() * last.speed / 9.81,
                if spun { " SPUN" } else { "" }
            );
        }
        let release = on_keys(setup.clone(), 27.8, 6.0, |t, _| {
            steering(if t < 3.0 { 1.0 } else { 0.0 })
        });
        let name = format!("{trim} left key let go at 100 km/h");
        show(&name, &release);
        println!("  {name}: {:?}", caught(&release, 3.0));
        for (gap, hold) in [(0.3, 0.3), (0.5, 0.5)] {
            let change = on_keys(setup.clone(), 36.1, 5.0, |t, _| {
                steering(if t < hold {
                    1.0
                } else if (hold + gap..hold + gap + hold).contains(&t) {
                    -1.0
                } else {
                    0.0
                })
            });
            let name = format!("{trim} lane change {hold} s each way at 130 km/h");
            show(&name, &change);
            let most = change.iter().map(|s| s.body_slip.abs()).fold(0.0, f32::max);
            let yaw = change.iter().map(|s| s.yaw.abs()).fold(0.0, f32::max);
            println!(
                "  {name}: most body slip {most:.1}°, yaw {yaw:.1}°/s, end {:?}",
                change.last().map(|s| (s.body_slip, s.yaw))
            );
        }
        for pull in [0.1, 0.2, 0.3] {
            for (who, keys) in [("nobody", false), ("keys 0.25 s", true)] {
                let name = format!("{trim} handbrake {pull} s at 80 km/h, {who}");
                let samples = handbrake_slide(setup.clone(), 22.2, 0.08, pull, {
                    let mut catcher = key_catcher(0.25);
                    move |t, car| if keys { catcher(t, car) } else { steering(0.0) }
                });
                show(&name, &samples);
                let bend = samples.iter().find(|s| s.t >= 2.0).unwrap();
                println!(
                    "  {name} (bend {:.2} g): {:?}",
                    bend.yaw.to_radians() * bend.speed / 9.81,
                    caught(&samples, 2.0)
                );
            }
        }
    }
}

/// A key held at 100 km/h turns the front wheels to about the tires' peak slip off the
/// way the front axle goes (not today's 45 % of the lock), and the car corners at about
/// 0.9 g without spinning (Vireo 0.30 of the lock, 11.2° off, 0.90 g; Harlow 0.28,
/// 10.1°, 0.94 g; both 2.7° body slip).
#[test]
fn a_held_key_at_speed_turns_to_the_grips_peak() {
    for trim in ["vireo.2-0", "harlow.5-0"] {
        let setup = with_knuckles(trim, "knuckle.standard");
        let peak = setup.front.tire.peak_angle().to_degrees();
        let held = on_keys(setup, 27.8, 4.0, |_, _| steering(1.0));
        let last = held.last().unwrap();
        let g = last.yaw.to_radians() * last.speed / 9.81;
        println!("{trim}: {last:?}, {g:.2} g, peak {peak:.1}°");
        assert!((last.front_slip - peak).abs() < 1.0, "{trim}: {last:?}");
        assert!(last.steer < 0.35, "{trim}: {last:?}");
        assert!(g > 0.85, "{trim}: {g} g");
        assert!(held.iter().all(|s| s.body_slip.abs() < 8.0), "{trim} slid");
    }
}

/// A handbrake pulled for 0.3 s in a bend at 80 km/h (0.64–0.71 g) puts a rear-drive car
/// sideways; the front wheels let go catch it by themselves, swinging past straight once
/// at most and only a degree or two, and a driver on the keys (0.25 s to react) catches it
/// too. (Harlow 7.4° deepest, 0.3° back; Merrow 9.6°, 0.5°.) The bound on how deep was
/// 10°: the bushings' compliance steer (the outside front toeing out under the side force)
/// takes the Harlow's from 12.2° to 7.4° and the Merrow's from 14.9° to 9.6° (any of it:
/// half the Harlow's front's gives 8.4°), so a slide is now 6° or more.
#[test]
fn a_handbrake_slide_is_caught() {
    for trim in ["harlow.5-0", "merrow.r80"] {
        let setup = with_knuckles(trim, "knuckle.standard");
        let alone = caught(
            &handbrake_slide(setup.clone(), 22.2, 0.08, 0.3, |_, _| steering(0.0)),
            2.0,
        );
        let keys = caught(
            &handbrake_slide(setup, 22.2, 0.08, 0.3, key_catcher(0.25)),
            2.0,
        );
        println!("{trim}: alone {alone:?}, on keys {keys:?}");
        for (who, caught) in [("alone", alone), ("on keys", keys)] {
            assert!(caught.deepest > 6.0, "{trim} {who}: a slide: {caught:?}");
            assert!(
                !caught.spun && caught.deepest < 35.0,
                "{trim} {who}: {caught:?}"
            );
            assert!(
                caught.snap_back < 10.0 && caught.swings <= 2,
                "{trim} {who}: {caught:?}"
            );
            assert!(
                caught.end.0.abs() < 1.0 && caught.end.1.abs() < 2.0,
                "{trim} {who}: {caught:?}"
            );
        }
    }
}

/// A lane change at 130 km/h on the keys (0.5 s left, 0.5 s straight, 0.5 s right)
/// doesn't spin the car, and it settles (with the window at the tires' peak when let go
/// too, the Harlow spun).
#[test]
fn a_lane_change_at_130_on_keys_doesnt_spin() {
    for trim in ["vireo.2-0", "harlow.5-0"] {
        let change = on_keys(
            with_knuckles(trim, "knuckle.standard"),
            36.1,
            5.0,
            |t, _| {
                steering(if t < 0.5 {
                    1.0
                } else if (1.0..1.5).contains(&t) {
                    -1.0
                } else {
                    0.0
                })
            },
        );
        let most = change.iter().map(|s| s.body_slip.abs()).fold(0.0, f32::max);
        let last = change.last().unwrap();
        println!("{trim}: most body slip {most:.1}°, end {last:?}");
        assert!(most < 10.0, "{trim}: {most}°");
        assert!(last.yaw.abs() < 2.0, "{trim}: {last:?}");
    }
}

/// Hands off at 130 km/h after a yaw kick of 15°/s: the wheels following where the front
/// axle goes don't swing the car to and fro.
#[test]
fn let_go_at_speed_the_car_runs_straight() {
    for trim in ["vireo.2-0", "harlow.5-0"] {
        let samples = on_keys(
            with_knuckles(trim, "knuckle.standard"),
            36.1,
            4.0,
            |t, car| {
                if t == 0.0 {
                    let up = car.body.rotation * Vec3::Y;
                    car.body.angular_velocity += up * 15f32.to_radians();
                }
                steering(0.0)
            },
        );
        let calm = caught(&samples, 0.0);
        let most = samples.iter().map(|s| s.yaw.abs()).fold(0.0, f32::max);
        println!("{trim}: {calm:?}, most yaw {most:.1}°/s");
        assert!(
            calm.swings <= 1 && calm.end.1.abs() < 0.5,
            "{trim}: {calm:?}"
        );
    }
}

/// At walking pace the keys still turn the wheels to full lock (the window is open there),
/// and at 5 m/s about as far as the car turns on them.
#[test]
fn full_lock_at_walking_pace() {
    for (speed, least) in [(1.4, 1.0), (5.0, 0.9)] {
        let samples = on_keys(CarSetup::named("vireo.1-6"), speed, 3.0, |_, _| {
            steering(1.0)
        });
        let last = samples.last().unwrap();
        println!("{speed} m/s: {last:?}");
        assert!(last.steer >= least, "{speed} m/s: {last:?}");
    }
}

// A pad's stick (`filter::StickSteering`).

/// The stick pushed `push` (after its curve), at the default settings (or `STICK_RATE`'s
/// and `STICK_REACH`'s, to try others in `stick_runs`).
fn stick(push: f32) -> Asked {
    let given = |name| std::env::var(name).ok().and_then(|v| v.parse::<f32>().ok());
    let settings = filter::StickSteering::default();
    stick_with(
        push,
        filter::StickSteering {
            rate: given("STICK_RATE").unwrap_or(settings.rate),
            reach: given("STICK_REACH").unwrap_or(settings.reach),
            ..settings
        },
    )
}

/// The stick at `settings`, with the countersteer help as the game has it by default.
fn stick_with(push: f32, settings: filter::StickSteering) -> Asked {
    Asked {
        steer: Some(push),
        stick: Some(settings),
        countersteer_help: CountersteerHelp::Stable,
        ..default()
    }
}

/// Prints runs on a stick: `cargo test --profile release-dev stick_runs -- --ignored
/// --nocapture` (`STICK_RATE=…`, `STICK_REACH=…` to try other settings).
#[test]
#[ignore]
fn stick_runs() {
    for trim in ["vireo.2-0", "harlow.5-0", "merrow.r80"] {
        let setup = with_knuckles(trim, "knuckle.standard");
        println!(
            "{trim}: lock {:.1}°, front peak slip {:.1}°",
            setup.max_steer.to_degrees(),
            setup.front.tire.peak_angle().to_degrees()
        );
        let held = on_keys(setup.clone(), 27.8, 4.0, |_, _| stick(1.0));
        let last = held.last().unwrap();
        let most = held.iter().map(|s| s.body_slip.abs()).fold(0.0, f32::max);
        println!(
            "  full stick at 100 km/h: steer {:.3} front slip {:.1}° body slip {:.1}° (most {most:.1}°) {:.2} g",
            last.steer,
            last.front_slip,
            last.body_slip,
            last.yaw.to_radians() * last.speed / 9.81,
        );
        for push in [0.5, 1.0] {
            let change = on_keys(setup.clone(), 36.1, 5.0, |t, _| {
                stick(lane_change(t) * push)
            });
            let most = change.iter().map(|s| s.body_slip.abs()).fold(0.0, f32::max);
            let yaw = change.iter().map(|s| s.yaw.abs()).fold(0.0, f32::max);
            println!(
                "  lane change at 130 km/h, push {push}: most body slip {most:.1}°, yaw {yaw:.1}°/s, end {:?}",
                change.last().map(|s| (s.body_slip, s.yaw))
            );
        }
        let slide = handbrake_slide(setup.clone(), 22.2, 0.08, 0.3, |_, _| stick(0.0));
        println!(
            "  handbrake 0.3 s at 80 km/h, stick let go: {:?}",
            caught(&slide, 2.0)
        );
    }
}

/// A lane change on a stick: fully left, then right, then let go (`t` in s).
fn lane_change(t: f32) -> f32 {
    if t < 0.4 {
        1.0
    } else if (0.7..1.1).contains(&t) {
        -1.0
    } else {
        0.0
    }
}

/// A stick turns the wheels no faster than its rate.
#[test]
fn a_stick_is_rate_limited() {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
    drive(&mut car, stick(1.0), 6);
    let most = filter::StickSteering::default().rate * 6.0 * STEP;
    assert!(
        (car.controls.steer - most).abs() < 1e-4,
        "{} against {most}",
        car.controls.steer
    );
}

/// Where a stick asks the wheels to point, in a slide: let go, straight ahead (not where
/// the front axle goes); full push where the front tires sit at their peak slip angle
/// times the reach, either way; half a push half that; never past full lock (in a deep
/// slide, or slow, where the window opens up).
#[test]
fn a_stick_steers_from_straight_to_the_grips_peak() {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(CarSetup::named("vireo.1-6"), &terrain, 0.0, 0.0, 0.0);
    let rotation = car.body.rotation;
    let (lock, peak) = (car.setup.max_steer, car.setup.front.tire.peak_angle());
    // Sliding: going 20 m/s ahead and 3 m/s to the left, turning right.
    car.body.velocity = rotation * Vec3::new(-3.0, 0.0, -20.0);
    car.body.angular_velocity = rotation * Vec3::new(0.0, -0.3, 0.0);
    let (middle, _) = filter::key_window(&car.setup, &car.body, true);
    assert!(middle > 0.1, "a slide: {middle}");
    let at =
        |car: &Car, push: f32, reach: f32| filter::stick_target(&car.setup, &car.body, push, reach);
    for reach in [0.8, 1.0, 1.2] {
        assert_eq!(at(&car, 0.0, reach), 0.0);
        let left = (middle + reach * peak) / lock;
        let right = (middle - reach * peak) / lock;
        assert!(left < 1.0, "{left}");
        assert!((at(&car, 1.0, reach) - left).abs() < 1e-5, "{reach}");
        assert!((at(&car, -1.0, reach) - right).abs() < 1e-5, "{reach}");
        assert!((at(&car, 0.5, reach) - left / 2.0).abs() < 1e-5, "{reach}");
        assert!(
            (at(&car, -0.5, reach) - right / 2.0).abs() < 1e-5,
            "{reach}"
        );
    }
    // The filter takes it there (at a rate high enough for one step), and let go, back
    // (without the countersteer help, which would steady this slide).
    let quick = filter::StickSteering {
        rate: 1e6,
        ..default()
    };
    let input = DriverInput::default();
    let steer = |car: &Car, push| {
        let asked = Asked {
            countersteer_help: CountersteerHelp::Off,
            ..stick_with(push, quick)
        };
        filter::filtered(input, &asked, Some(car), STEP).steer
    };
    assert!((steer(&car, 1.0) - at(&car, 1.0, 1.0)).abs() < 1e-5);
    car.controls.steer = 0.5;
    assert_eq!(steer(&car, 0.0), 0.0);
    // A deep slide: full push the way it goes, full lock.
    car.body.velocity = rotation * Vec3::new(-12.0, 0.0, -20.0);
    assert_eq!(at(&car, 1.0, 1.2), 1.0);
    assert!(at(&car, -1.0, 1.2) < 1.0);
    // Slow: full lock either way.
    car.body.velocity = rotation * Vec3::new(0.0, 0.0, -1.0);
    car.body.angular_velocity = Vec3::ZERO;
    assert_eq!(at(&car, 1.0, 0.8), 1.0);
    assert_eq!(at(&car, -1.0, 0.8), -1.0);
}

/// A handbrake slide in a bend with the stick let go: the front wheels stay straight,
/// whichever way the car slides.
#[test]
fn a_stick_let_go_keeps_the_wheels_straight_in_a_slide() {
    let setup = with_knuckles("harlow.5-0", "knuckle.standard");
    let slide = handbrake_slide(setup, 22.2, 0.08, 0.3, |_, _| stick(0.0));
    let after: Vec<&Sample> = slide.iter().filter(|s| s.t > 2.2).collect();
    let deepest = after.iter().map(|s| s.body_slip.abs()).fold(0.0, f32::max);
    assert!(deepest > 5.0, "a slide: {deepest}°");
    assert!(after.iter().all(|s| s.steer == 0.0), "{after:?}");
}

/// Full stick at 100 km/h turns the front wheels to about the tires' peak slip (times the
/// reach), and at the default the car corners hard without sliding.
#[test]
fn a_full_stick_at_speed_turns_to_the_grips_peak() {
    for trim in ["vireo.2-0", "harlow.5-0"] {
        let setup = with_knuckles(trim, "knuckle.standard");
        let peak = setup.front.tire.peak_angle().to_degrees();
        for reach in [0.8, 1.0, 1.2] {
            let settings = filter::StickSteering { reach, ..default() };
            let held = on_keys(setup.clone(), 27.8, 4.0, |_, _| stick_with(1.0, settings));
            let last = held.last().unwrap();
            let g = last.yaw.to_radians() * last.speed / 9.81;
            println!("{trim} {reach}: {last:?}, {g:.2} g, peak {peak:.1}°");
            assert!(
                (last.front_slip - reach * peak).abs() < 1.0,
                "{trim} {reach}: {last:?}"
            );
            if reach == 1.0 {
                assert!(g > 0.85, "{trim}: {g} g");
                assert!(held.iter().all(|s| s.body_slip.abs() < 8.0), "{trim} slid");
            }
        }
    }
}

/// At walking pace a stick reaches full lock (parking).
#[test]
fn a_stick_reaches_full_lock_at_walking_pace() {
    let samples = on_keys(CarSetup::named("vireo.1-6"), 1.4, 2.0, |_, _| stick(1.0));
    let last = samples.last().unwrap();
    assert!(last.steer > 0.85, "{last:?}");
}

/// A lane change at 130 km/h flicking the stick fully left and right doesn't spin even
/// the rear- and mid-engined cars.
#[test]
fn a_full_stick_lane_change_doesnt_spin() {
    for trim in ["vireo.2-0", "harlow.5-0", "merrow.r80"] {
        let change = on_keys(
            with_knuckles(trim, "knuckle.standard"),
            36.1,
            5.0,
            |t, _| stick(lane_change(t)),
        );
        let most = change.iter().map(|s| s.body_slip.abs()).fold(0.0, f32::max);
        let last = change.last().unwrap();
        println!("{trim}: most body slip {most:.1}°, end {last:?}");
        assert!(most < 12.0, "{trim}: {most}°");
        assert!(last.yaw.abs() < 2.0, "{trim}: {last:?}");
    }
}

/// A handbrake turn on keys: `trim` at 40 km/h, the left key held from the start and the
/// handbrake for a second from 0.3 s, with the countersteer help or not: how far the car
/// turned in 2.5 s (°) and its deepest body slip (°, the rear out of the turn).
fn handbrake_turn(trim: &str, help: CountersteerHelp) -> (f32, f32) {
    let setup = with_knuckles(trim, "knuckle.standard");
    let samples = pulling(setup, 11.1, 2.5, |t, _| {
        let asked = Asked {
            countersteer_help: help,
            ..steering(1.0)
        };
        (asked, (0.3..1.3).contains(&t))
    });
    let turned = samples.iter().map(|s| s.yaw * STEP).sum();
    let deepest = samples.iter().map(|s| -s.body_slip).fold(0.0, f32::max);
    (turned, deepest)
}

/// The handbrake held, the countersteer help stands aside: a handbrake turn on keys turns
/// the car as far as without the help.
#[test]
fn a_handbrake_turn_on_keys_isnt_held_back_by_the_help() {
    for trim in ["harlow.5-0", "merrow.r80", "vireo.2-0"] {
        let (off, off_slip) = handbrake_turn(trim, CountersteerHelp::Off);
        let (on, on_slip) = handbrake_turn(trim, CountersteerHelp::Stable);
        println!("{trim}: off {off:.0}° (slip {off_slip:.0}°), on {on:.0}° (slip {on_slip:.0}°)");
        assert!(
            on > 0.9 * off,
            "{trim}: {on}° with the help, {off}° without"
        );
    }
}
