//! The automatic gearbox in a car (the Harlow's 10-speed): the converter's stall speed and
//! creep, how quickly D and S pull against the manual, D's calm shift points, S's
//! kickdown, P on a slope, the lever's refusals, no hunting, a drift in S; on both kinds
//! (with the Shrike 3.6's dual-clutch), M's gears from the shift buttons and S coming down
//! when pressed again after a lift.

use crate::maths;
use bevy::prelude::*;

use super::{STEP, step_car};
use crate::car::{Car, CarSetup};
use crate::physics::drivetrain::{PROP_SHAFT, Selector};
use crate::terrain::Terrain;

fn setup(trim: &str) -> CarSetup {
    CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("the trim")
}

/// The car on flat ground, standing, warm tires, the parking brake off, the lever in
/// `selector` (from N, moved back).
fn standing(trim: &str, selector: Selector) -> (Car, Terrain) {
    let terrain = Terrain::flat();
    let mut car = Car::standing(setup(trim), &terrain);
    car.traction_control = true;
    car.abs = true;
    lever(&mut car, selector);
    (car, terrain)
}

/// Moves the lever to `selector`.
fn lever(car: &mut Car, selector: Selector) {
    let place = |s: Selector| Selector::ALL.iter().position(|&x| x == s).unwrap() as i8;
    let steps = place(selector) - place(car.drivetrain.selector());
    let speed = car.forward_speed();
    let engine = car.setup.engine.clone();
    assert!(!car.drivetrain.move_lever(&engine, steps, speed, 0.0));
    assert_eq!(car.drivetrain.selector(), selector);
}

/// The converter's stall speed: the engine's speed after 3 s at full throttle in D with
/// the wheels held (the brakes alone don't hold the V8's rear wheels: they spin).
fn stall_speed(trim: &str) -> f32 {
    let (mut car, _) = standing(trim, Selector::Drive);
    for _ in 0..(3.0 / STEP) as usize {
        car.drivetrain
            .step(&car.setup.engine, 1.0, None, 0.0, true, STEP);
    }
    car.drivetrain.rpm
}

/// The speed it creeps at in D (R: backwards) without the pedals (km/h), and the engine's
/// speed then.
fn creep(trim: &str, selector: Selector) -> (f32, f32) {
    let (mut car, terrain) = standing(trim, selector);
    for _ in 0..(20.0 / STEP) as usize {
        step_car(&mut car, &terrain, STEP);
    }
    assert!(car.drivetrain.running);
    (car.forward_speed() * 3.6, car.drivetrain.rpm)
}

/// What a run at full throttle from standing does: the time to 100 km/h, the highest
/// engine speed on the way to `to` km/h, and the shifts (km/h, rpm before, into gear).
struct Run {
    hundred: f32,
    highest: f32,
    shifts: Vec<(f32, f32, i8)>,
}

fn flat_out(trim: &str, selector: Selector, to: f32) -> Run {
    let (mut car, terrain) = standing(trim, selector);
    let mut run = Run {
        hundred: f32::NAN,
        highest: 0.0,
        shifts: Vec::new(),
    };
    let mut time = 0.0;
    let mut gear = car.drivetrain.selected_gear();
    let ahead = crate::car::heading(car.body.rotation);
    while car.forward_speed() < to / 3.6 && time < 60.0 {
        car.controls.throttle = if time < 0.5 { 0.0 } else { 1.0 };
        car.controls.steer = crate::sim::steer_straight(&car, ahead);
        let rpm = car.drivetrain.rpm;
        step_car(&mut car, &terrain, STEP);
        time += STEP;
        if time > 0.5 {
            run.highest = run.highest.max(car.drivetrain.rpm);
        }
        if car.drivetrain.selected_gear() != gear {
            gear = car.drivetrain.selected_gear();
            run.shifts.push((car.forward_speed() * 3.6, rpm, gear));
        }
        if run.hundred.is_nan() && car.forward_speed() >= 100.0 / 3.6 {
            run.hundred = time - 0.5;
        }
    }
    run
}

/// Prints what the automatic does in both Harlows: stall, creep, 0–100 in D and S against
/// the manual, D's and S's shift points:
/// `cargo test --profile release-dev automatic_numbers -- --ignored --nocapture`.
#[test]
#[ignore]
fn automatic_numbers() {
    for (auto, manual) in [
        ("harlow.2-3t-auto", "harlow.2-3t"),
        ("harlow.5-0-auto", "harlow.5-0"),
    ] {
        let stall = stall_speed(auto);
        let (creeps, idle) = creep(auto, Selector::Drive);
        let (back, _) = creep(auto, Selector::Reverse);
        println!(
            "{auto}: stall {stall:.0} rpm, creeps {creeps:.1} km/h at {idle:.0} rpm, \
             backwards {back:.1}"
        );
        let manual = super::handling::time_to_hundred(setup(manual));
        for selector in [Selector::Drive, Selector::Sport] {
            let run = flat_out(auto, selector, 160.0);
            println!(
                "  {selector:?}: 0-100 {:.2} s (manual {manual:.2}), up to {:.0} rpm",
                run.hundred, run.highest
            );
            for (speed, rpm, gear) in run.shifts {
                println!("    {speed:5.1} km/h {rpm:5.0} rpm -> {gear}");
            }
        }
    }
}

/// The converter stalls the V8 at about 2600 rpm (the turbo four, off boost, lower), and
/// in D or R at idle the car creeps at walking pace without the engine stalling.
#[test]
fn the_converter_stalls_and_creeps() {
    let eight = stall_speed("harlow.5-0-auto");
    let four = stall_speed("harlow.2-3t-auto");
    assert!((2400.0..2900.0).contains(&eight), "{eight} rpm");
    assert!((1600.0..2600.0).contains(&four), "{four} rpm");
    for trim in ["harlow.2-3t-auto", "harlow.5-0-auto"] {
        let (forward, _) = creep(trim, Selector::Drive);
        let (back, _) = creep(trim, Selector::Reverse);
        assert!((5.0..9.0).contains(&forward), "{trim}: {forward} km/h");
        assert!((-9.0..-5.0).contains(&back), "{trim}: {back} km/h");
    }
}

/// Flat out, D stays calm (the engine never much past 3500 rpm) and S runs to near the
/// redline; S reaches 100 km/h quicker than D, about as quickly as the test bot's manual
/// or a little quicker (the bot's launches bog), D a little slower (more so beside the V8's
/// manual, which launches on sport tires; and the 2.3 T's, whose turbo spools late in D's
/// low revs).
#[test]
fn d_is_calm_and_s_quick() {
    for (auto, manual) in [
        ("harlow.2-3t-auto", "harlow.2-3t"),
        ("harlow.5-0-auto", "harlow.5-0"),
    ] {
        let manual = super::handling::time_to_hundred(setup(manual));
        let redline = setup(auto).engine.redline_rpm();
        let d = flat_out(auto, Selector::Drive, 160.0);
        let s = flat_out(auto, Selector::Sport, 160.0);
        println!(
            "{auto}: D {:.2} s up to {:.0} rpm, S {:.2} s up to {:.0}, manual {manual:.2}",
            d.hundred, d.highest, s.hundred, s.highest
        );
        assert!(d.highest < 3700.0, "{auto}: D up to {}", d.highest);
        assert!(s.highest > redline - 600.0, "{auto}: S up to {}", s.highest);
        assert!(s.hundred < d.hundred, "{auto}");
        assert!(
            (manual - 1.2..manual + 0.5).contains(&s.hundred),
            "{auto}: S {} against {manual}",
            s.hundred
        );
        assert!(
            (manual - 0.5..manual + 2.0).contains(&d.hundred),
            "{auto}: D {} against {manual}",
            d.hundred
        );
        // Through the gears one at a time, never back down.
        for run in [&d, &s] {
            assert!(
                run.shifts.windows(2).all(|w| w[1].2 == w[0].2 + 1),
                "{auto}"
            );
        }
    }
}

/// The car rolling at 60 km/h on a light pedal for a while in `selector`, then the pedal
/// pressed further to `pressed` quickly: the gear before and a second after.
fn press_further(selector: Selector, pressed: f32) -> (i8, i8) {
    let (mut car, terrain) = standing("harlow.5-0-auto", selector);
    car.rolling(60.0 / 3.6);
    let mut before = 0;
    for step in 0..(6.0 / STEP) as usize {
        let t = step as f32 * STEP;
        // Holding about 60 km/h, then pressing further.
        car.controls.throttle = if t < 5.0 {
            (0.15 + 0.1 * (60.0 / 3.6 - car.forward_speed())).clamp(0.0, 0.3)
        } else {
            pressed
        };
        if t < 5.0 {
            before = car.drivetrain.selected_gear();
        }
        step_car(&mut car, &terrain, STEP);
    }
    (before, car.drivetrain.selected_gear())
}

/// S shifts down when the pedal goes further at 60 km/h; D doesn't at 60 %, only past
/// the kickdown point, and then not as far as S.
#[test]
fn s_shifts_down_for_more_d_kicks_down() {
    let (d_before, d_after) = press_further(Selector::Drive, 0.6);
    assert_eq!(d_before, d_after, "D at 60 %");
    let (s_before, s_after) = press_further(Selector::Sport, 0.6);
    assert!(s_after < s_before, "S: {s_before} -> {s_after}");
    let (_, kicked) = press_further(Selector::Drive, 1.0);
    let (_, sport) = press_further(Selector::Sport, 1.0);
    println!("D {d_before} -> {kicked} floored, S {s_before} -> {s_after} at 60 %, {sport}");
    assert!(kicked < d_before && sport < kicked, "D {kicked}, S {sport}");
}

/// A steady speed on a steady pedal makes no shifts back and forth, in D or S, at any of
/// a few pedals.
#[test]
fn a_steady_pedal_doesnt_hunt() {
    for selector in [Selector::Drive, Selector::Sport] {
        for pedal in [0.1, 0.2, 0.3, 0.5] {
            let (mut car, terrain) = standing("harlow.5-0-auto", selector);
            car.controls.throttle = pedal;
            let mut gears = Vec::new();
            for step in 0..(60.0 / STEP) as usize {
                step_car(&mut car, &terrain, STEP);
                let gear = car.drivetrain.selected_gear();
                if step as f32 * STEP > 30.0 && gears.last() != Some(&gear) {
                    gears.push(gear);
                }
            }
            assert!(gears.len() <= 2, "{selector:?} at {pedal}: {gears:?}");
            assert!(
                gears.windows(2).all(|w| w[1] > w[0]),
                "{selector:?}: {gears:?}"
            );
        }
    }
}

/// P holds the car on a 15 % slope without the brakes; P and R are refused rolling, and
/// the starter only turns the engine in P or N.
#[test]
fn park_holds_and_the_lever_refuses() {
    let (mut car, terrain) = standing("harlow.5-0-auto", Selector::Park);
    for _ in 0..(1.0 / STEP) as usize {
        step_car(&mut car, &terrain, STEP);
    }
    let slope = maths::sin(maths::atan(0.15f32)) * 9.81 * car.body.mass;
    for way in [Vec3::NEG_Z, Vec3::Z] {
        let start = car.body.position;
        for _ in 0..(4.0 / STEP) as usize {
            car.body
                .add_force_at_center(car.body.rotation * way * slope);
            step_car(&mut car, &terrain, STEP);
        }
        let moved = (car.body.position - start).length();
        assert!(moved < 0.05, "rolled {moved} m");
    }
    // Rolling forward: N and D go in, R and P not.
    let (mut car, terrain) = standing("harlow.5-0-auto", Selector::Drive);
    car.rolling(5.0);
    step_car(&mut car, &terrain, STEP);
    let engine = car.setup.engine.clone();
    assert!(car.drivetrain.move_lever(&engine, -2, 5.0, 0.0));
    assert_eq!(car.drivetrain.selector(), Selector::Neutral);
    assert!(car.drivetrain.move_lever(&engine, -1, 5.0, 0.0));
    assert_eq!(car.drivetrain.selector(), Selector::Neutral);
    // Backing up quickly, R stays in (as a manual's reverse does), P doesn't.
    assert!(!car.drivetrain.move_lever(&engine, -1, -3.0, 0.0));
    assert_eq!(car.drivetrain.selector(), Selector::Reverse);
    assert!(car.drivetrain.move_lever(&engine, -1, -3.0, 0.0));
    // Switched off in D, the starter does nothing; in N it starts.
    let (mut car, terrain) = standing("harlow.5-0-auto", Selector::Drive);
    car.drivetrain.switch_off();
    car.drivetrain.starter = true;
    for _ in 0..(2.0 / STEP) as usize {
        step_car(&mut car, &terrain, STEP);
    }
    assert!(!car.drivetrain.running && !car.drivetrain.cranking());
    lever(&mut car, Selector::Neutral);
    for _ in 0..(3.0 / STEP) as usize {
        step_car(&mut car, &terrain, STEP);
    }
    assert!(car.drivetrain.running);
}

/// With the prop shaft broken, P holds nothing: the pawl is on the gearbox's output, which
/// no longer turns the rear wheels, so the car rolls down a 15 % slope.
#[test]
fn park_holds_nothing_past_a_broken_prop_shaft() {
    let (mut car, terrain) = standing("harlow.5-0-auto", Selector::Park);
    car.drivetrain.shaft_wear[PROP_SHAFT] = 1.0;
    for _ in 0..(1.0 / STEP) as usize {
        step_car(&mut car, &terrain, STEP);
    }
    let slope = maths::sin(maths::atan(0.15f32)) * 9.81 * car.body.mass;
    let start = car.body.position;
    for _ in 0..(4.0 / STEP) as usize {
        car.body
            .add_force_at_center(car.body.rotation * Vec3::NEG_Z * slope);
        step_car(&mut car, &terrain, STEP);
    }
    let moved = (car.body.position - start).length();
    assert!(moved > 1.0, "rolled only {moved} m");
}

/// The V8 automatic in S drifts round the circle as the manual does in second, holding
/// its gear while the rear wheels spin.
#[test]
fn the_v8_automatic_drifts_in_s() {
    let drift = super::handling::drift(setup("harlow.5-0-auto"), 30.0);
    println!("{drift:?}");
    assert!(drift.held(30.0), "{drift:?}");
    assert_eq!(drift.gears, (2, 2), "{drift:?}");
}

/// A car put into the world afresh as the server does it (`Shadow::start`: switched off,
/// placed, `Car::start_engine`) idles in N and in P, standing still, with a converter or
/// two clutches.
#[test]
fn a_car_started_afresh_idles_in_n_and_p() {
    let terrain = Terrain::flat();
    for trim in ["harlow.5-0-auto", "shrike.3-6"] {
        for selector in [Selector::Neutral, Selector::Park] {
            let mut car = Car::spawn_at(setup(trim), &terrain, 0.0, 0.0, 0.0);
            car.drivetrain.stop();
            car.place(&terrain, Vec2::ZERO, 0.0);
            car.start_engine();
            lever(&mut car, selector);
            for _ in 0..(3.0 / STEP) as usize {
                step_car(&mut car, &terrain, STEP);
            }
            let idle = car.setup.engine.idle_rpm();
            let rpm = car.drivetrain.rpm;
            assert!(car.drivetrain.running, "{trim} in {selector:?}");
            assert!(
                (rpm - idle).abs() < 150.0,
                "{trim} in {selector:?}: {rpm} rpm, idle {idle}"
            );
            assert!(car.body.velocity.length() < 0.05, "{trim} in {selector:?}");
        }
    }
}

/// Both kinds of automatic: the Harlow V8's converter and the Shrike 3.6's two clutches.
const KINDS: [&str; 2] = ["harlow.5-0-auto", "shrike.3-6"];

/// A step of `car` driven through the driver's input as a player's car is (`Car::drive`):
/// the pedals, straight on along `ahead`, and `press` pressed once.
fn drive_step(
    car: &mut Car,
    terrain: &Terrain,
    (throttle, brake): (f32, f32),
    press: Option<crate::car::Button>,
    ahead: f32,
) {
    let mut input = crate::car::DriverInput::for_car(car);
    input.throttle = throttle;
    input.brake = brake;
    input.steer = crate::sim::steer_straight(car, ahead);
    input.traction_control = true;
    input.abs = true;
    if let Some(button) = press {
        input = input.pressing(button, 1);
    }
    car.drive(&input, STEP);
    step_car(car, terrain, STEP);
}

/// M on both kinds, through the shift buttons: up from S in fourth puts the lever in M
/// still in fourth (the lever's move shifts nothing), there up and down shift gears (a
/// downshift that would over-rev refused); held floored it keeps its gear on the limiter;
/// braking to a stop it comes down by itself (only where the engine would stall); down
/// in first goes back to S.
#[test]
fn m_shifts_the_gears_from_the_shift_buttons() {
    use crate::car::Button::{ShiftDown, ShiftUp};
    for trim in KINDS {
        let (mut car, terrain) = standing(trim, Selector::Sport);
        let ahead = crate::car::heading(car.body.rotation);
        let label = |car: &Car| car.drivetrain.gear_label(&car.setup.engine);
        let gear = |car: &Car| car.drivetrain.selected_gear();
        let redline = car.setup.engine.redline_rpm();
        let mut time = 0.0;
        while gear(&car) < 4 && time < 30.0 {
            drive_step(&mut car, &terrain, (1.0, 0.0), None, ahead);
            time += STEP;
        }
        assert_eq!(label(&car), "S4", "{trim}");
        drive_step(&mut car, &terrain, (1.0, 0.0), Some(ShiftUp), ahead);
        assert_eq!(car.drivetrain.selector(), Selector::Manual, "{trim}");
        assert_eq!(label(&car), "M4", "{trim}");
        for _ in 0..60 {
            drive_step(&mut car, &terrain, (1.0, 0.0), None, ahead);
        }
        drive_step(&mut car, &terrain, (1.0, 0.0), Some(ShiftUp), ahead);
        assert_eq!(label(&car), "M5", "{trim}");
        for _ in 0..60 {
            drive_step(&mut car, &terrain, (1.0, 0.0), None, ahead);
        }
        drive_step(&mut car, &terrain, (1.0, 0.0), Some(ShiftDown), ahead);
        assert_eq!(label(&car), "M4", "{trim}");
        for _ in 0..60 {
            drive_step(&mut car, &terrain, (1.0, 0.0), None, ahead);
        }
        // Third would over-rev now (fourth went in near the redline in third).
        drive_step(&mut car, &terrain, (1.0, 0.0), Some(ShiftDown), ahead);
        assert_eq!(
            label(&car),
            "M4",
            "{trim}: third at {:.0} km/h",
            car.forward_speed() * 3.6
        );
        // Floored in fourth it runs to the limiter and stays in fourth.
        let mut highest = 0.0f32;
        for _ in 0..(8.0 / STEP) as usize {
            drive_step(&mut car, &terrain, (1.0, 0.0), None, ahead);
            assert_eq!(gear(&car), 4, "{trim}");
            highest = highest.max(car.drivetrain.rpm);
        }
        println!(
            "{trim}: M4 up to {highest:.0} rpm at {:.0} km/h",
            car.forward_speed() * 3.6
        );
        assert!(highest > redline - 200.0, "{trim}: up to {highest} rpm");
        // Braking to a stop: down by itself, never up, and the engine runs on.
        let mut last = gear(&car);
        for _ in 0..(12.0 / STEP) as usize {
            drive_step(&mut car, &terrain, (0.0, 1.0), None, ahead);
            assert!(gear(&car) <= last, "{trim}");
            last = gear(&car);
        }
        assert!(car.forward_speed().abs() < 0.1, "{trim}");
        assert!(car.drivetrain.running, "{trim}");
        assert_eq!(label(&car), "M1", "{trim}");
        drive_step(&mut car, &terrain, (0.0, 1.0), Some(ShiftDown), ahead);
        assert_eq!(label(&car), "S1", "{trim}");
        // And on from S as before: D, N.
        drive_step(&mut car, &terrain, (0.0, 1.0), Some(ShiftDown), ahead);
        assert_eq!(label(&car), "D1", "{trim}");
    }
}

/// Pressed again after a lift has taken S up the gears, on both kinds, quickly or slowly
/// pressed: it comes down within a second and a half into S's range for the pedal
/// (`sport_points`) and pulls there, not shifting back up for 2 s (it stayed up pressed
/// slowly to a quarter of the pedal; pressed quickly it came down for the pedal's rate
/// and went straight back up once the pedal stopped).
#[test]
fn s_comes_down_when_pressed_again_after_a_lift() {
    for trim in KINDS {
        for (pedal, ramp) in [(0.25, 1.0), (0.4, 0.5), (0.5, 0.0), (0.7, 0.0)] {
            let (mut car, terrain) = standing(trim, Selector::Sport);
            let ahead = crate::car::heading(car.body.rotation);
            let top = car.setup.engine.top_gear();
            let mut time = 0.0;
            while car.forward_speed() < 170.0 / 3.6 && time < 30.0 {
                drive_step(&mut car, &terrain, (1.0, 0.0), None, ahead);
                time += STEP;
            }
            for _ in 0..(10.0 / STEP) as usize {
                drive_step(&mut car, &terrain, (0.0, 0.0), None, ahead);
            }
            let lifted = car.drivetrain.selected_gear();
            assert!(lifted >= top - 1, "{trim}: S{lifted} after the lift");
            let (mut lowest, mut down_at, mut up_at) = (lifted, None, None);
            let speed = car.forward_speed();
            for step in 0..(4.0 / STEP) as usize {
                let t = step as f32 * STEP;
                let pressed = if ramp > 0.0 {
                    pedal * (t / ramp).min(1.0)
                } else {
                    pedal
                };
                let before = car.drivetrain.selected_gear();
                drive_step(&mut car, &terrain, (pressed, 0.0), None, ahead);
                let now = car.drivetrain.selected_gear();
                if now < before {
                    lowest = now;
                    down_at = Some(t);
                }
                if now > before && up_at.is_none() {
                    up_at = Some(t);
                }
            }
            let gained = (car.forward_speed() - speed) * 3.6;
            let rpm = super::dual_clutch::turbine(&car);
            let (down, up) = crate::physics::drivetrain::sport_points(&car.setup.engine, pedal);
            println!(
                "{trim} at {pedal}: S{lifted} down to S{lowest} at {down_at:.2?} s, up at \
                 {up_at:.2?} s; {gained:.1} km/h gained in 4 s, at {rpm:.0} rpm in \
                 {down:.0}..{up:.0}"
            );
            let down_at = down_at.unwrap_or(f32::INFINITY);
            assert!(lowest < lifted && down_at < 1.5, "{trim} at {pedal}");
            assert!(
                up_at.is_none_or(|up| up > down_at + 2.0),
                "{trim} at {pedal}"
            );
            assert!(
                (down..up + 100.0).contains(&rpm),
                "{trim} at {pedal}: {rpm} rpm"
            );
            assert!(gained > 0.0, "{trim} at {pedal}");
        }
    }
}
