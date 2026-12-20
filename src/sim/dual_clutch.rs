//! The dual-clutch gearbox in a car (the Shrike 3.6's): it creeps and holds against the
//! brake, pulls away and shifts without a break in the drive, shifts in D and S as a
//! converter automatic does, launch control, and the clutches heating up (M's gears and
//! S after a lift, the same for both kinds: `sim/automatic.rs`).

use super::{CHASSIS_HZ, step_car};
use crate::car::{Car, CarSetup};
use crate::physics::drivetrain::Selector;
use crate::terrain::Terrain;

const DT: f32 = 1.0 / CHASSIS_HZ as f32;
const TRIM: &str = "shrike.3-6";

/// The 3.6 standing on flat ground, warm tires, the aids on, the lever in `selector`.
fn standing(selector: Selector) -> (Car, Terrain) {
    let terrain = Terrain::flat();
    let setup = CarSetup::of_trim(&crate::catalogue::builtin(), TRIM).expect("the trim");
    assert!(setup.engine.automatic.is_some_and(|a| a.dual_clutch));
    let mut car = Car::standing(setup, &terrain);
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

fn run(car: &mut Car, terrain: &Terrain, seconds: f32) {
    for _ in 0..(seconds / DT) as usize {
        step_car(car, terrain, DT);
    }
}

/// Off the brake with the pedals up it creeps at a walk, the engine at idle; on the brake
/// it stands, the engine idling.
#[test]
fn it_creeps_and_stands_on_the_brake() {
    let (mut car, terrain) = standing(Selector::Drive);
    run(&mut car, &terrain, 15.0);
    let creep = car.forward_speed() * 3.6;
    let idle = car.setup.engine.idle_rpm();
    println!("creeps at {creep:.1} km/h, {:.0} rpm", car.drivetrain.rpm);
    assert!((2.0..10.0).contains(&creep), "{creep} km/h");
    assert!(car.drivetrain.running && car.drivetrain.rpm > idle - 200.0);
    car.controls.brake = 0.4;
    run(&mut car, &terrain, 5.0);
    assert!(car.forward_speed().abs() < 0.05, "{}", car.forward_speed());
    assert!(car.drivetrain.running && (car.drivetrain.rpm - idle).abs() < 100.0);
}

/// Floored it pulls away without stalling and the drive never breaks: the car speeds up
/// through every shift (over each tenth of a second: within a step traction control
/// braking a wheel can hold it back). S shifts up near the redline, D early (as a
/// converter's D: `it_shifts_as_a_converter_automatic_does`).
#[test]
fn it_shifts_without_a_break_in_the_drive() {
    for selector in [Selector::Drive, Selector::Sport] {
        let (mut car, terrain) = standing(selector);
        let ahead = crate::car::heading(car.body.rotation);
        let redline = car.setup.engine.redline_rpm();
        let (mut gear, mut speed, mut time, mut steps) = (1, 0.0f32, 0.0, 0);
        let mut shifts = Vec::new();
        while car.forward_speed() < 150.0 / 3.6 && time < 30.0 {
            car.controls.throttle = 1.0;
            car.controls.steer = crate::sim::steer_straight(&car, ahead);
            let rpm = turbine(&car);
            step_car(&mut car, &terrain, DT);
            time += DT;
            assert!(car.drivetrain.running);
            steps += 1;
            let now = car.forward_speed();
            // Past the launch, it never slows (a manual's clutch opens for each shift).
            if steps % 12 == 0 {
                if now > 15.0 / 3.6 {
                    assert!(now > speed, "{selector:?}: slowed at {:.1} km/h", now * 3.6);
                }
                speed = now;
            }
            if car.drivetrain.selected_gear() != gear {
                gear = car.drivetrain.selected_gear();
                shifts.push(rpm);
            }
        }
        println!("{selector:?}: 0-150 in {time:.1} s, shifting at {shifts:.0?} rpm (the gear's)");
        assert!(shifts.len() >= 2);
        for rpm in shifts {
            match selector {
                Selector::Sport => assert!(rpm > redline - 800.0, "S shifted at {rpm} rpm"),
                _ => assert!(rpm < 3400.0, "D shifted at {rpm} rpm"),
            }
        }
    }
}

/// The car's gearbox's turbine speed (rpm): the driven wheels' through the gear it's in.
pub(super) fn turbine(car: &Car) -> f32 {
    let shares = car.setup.engine.drive.shares();
    let omega: f32 = (0..4).map(|i| shares[i] * car.corners[i].omega).sum();
    car.setup.engine.rpm_in(car.drivetrain.gear, omega)
}

/// The car from standing with the pedal at `pedal` in `selector` to 160 km/h (or 40 s):
/// each upshift's gear and the turbine's speed as it began.
fn upshifts(mut car: Car, terrain: &Terrain, selector: Selector, pedal: f32) -> Vec<(i8, f32)> {
    lever(&mut car, selector);
    let ahead = crate::car::heading(car.body.rotation);
    let mut shifts = Vec::new();
    let mut time = 0.0;
    while car.forward_speed() < 160.0 / 3.6 && time < 40.0 {
        car.controls.throttle = pedal;
        car.controls.steer = crate::sim::steer_straight(&car, ahead);
        let (gear, rpm) = (car.drivetrain.selected_gear(), turbine(&car));
        step_car(&mut car, terrain, DT);
        time += DT;
        if car.drivetrain.selected_gear() > gear {
            shifts.push((car.drivetrain.selected_gear(), rpm));
        }
    }
    shifts
}

/// D and S shift a dual-clutch gearbox at a converter automatic's points (user's
/// decision): the 3.6 with its own gearbox and with the Harlow V8's converter in it
/// instead, on a light pedal and floored, shift up into the same gears at the same
/// turbine speeds (S's converter a little earlier: it shifts by the engine's speed too,
/// which slips ahead of the turbine).
#[test]
fn it_shifts_as_a_converter_automatic_does() {
    let catalogue = crate::catalogue::builtin();
    let harlow = CarSetup::of_trim(&catalogue, "harlow.5-0-auto").unwrap();
    for selector in [Selector::Drive, Selector::Sport] {
        for pedal in [0.3, 0.6, 1.0] {
            let (dual, terrain) = standing(Selector::Neutral);
            let mut setup = dual.setup.clone();
            setup.engine.automatic = harlow.engine.automatic;
            let converter = Car::standing(setup, &terrain);
            let dual = upshifts(dual, &terrain, selector, pedal);
            let converter = upshifts(converter, &terrain, selector, pedal);
            println!("{selector:?} at {pedal}: two clutches {dual:.0?}, converter {converter:.0?}");
            // (One may reach the next shift just before 160 km/h, the other just after.)
            assert!(dual.len() >= 2, "{selector:?} at {pedal}: {dual:?}");
            assert!(
                dual.len().abs_diff(converter.len()) <= 1,
                "{selector:?} at {pedal}"
            );
            for (&(a_gear, a), &(b_gear, b)) in dual.iter().zip(&converter) {
                assert_eq!(a_gear, b_gear, "{selector:?} at {pedal}");
                let early = if selector == Selector::Sport {
                    600.0
                } else {
                    150.0
                };
                assert!(
                    (a - early..a + 150.0).contains(&b),
                    "{selector:?} at {pedal}: {a} rpm, the converter's {b}"
                );
            }
        }
    }
}

/// Launch control: braking with the throttle floored, standing in D, the engine is held
/// at its launch speed; let go of the brake, it launches quicker than floored from idle.
#[test]
fn launch_control_holds_the_revs_and_launches() {
    let hundred = |launch: bool| {
        let (mut car, terrain) = standing(Selector::Drive);
        let ahead = crate::car::heading(car.body.rotation);
        car.controls.throttle = 1.0;
        car.controls.brake = if launch { 1.0 } else { 0.0 };
        if launch {
            run(&mut car, &terrain, 2.0);
            let rpm = car.drivetrain.rpm;
            println!("held at {rpm:.0} rpm");
            assert!((3600.0..4400.0).contains(&rpm), "{rpm} rpm");
            let speed = car.forward_speed();
            assert!(
                speed.abs() < 0.05,
                "{speed} m/s, {:?}",
                car.drivetrain.gear_label(&car.setup.engine)
            );
            car.controls.brake = 0.0;
        }
        let mut time = 0.0;
        while car.forward_speed() < 100.0 / 3.6 && time < 15.0 {
            car.controls.steer = crate::sim::steer_straight(&car, ahead);
            step_car(&mut car, &terrain, DT);
            time += DT;
        }
        time
    };
    let (launched, floored) = (hundred(true), hundred(false));
    println!("0-100 launched {launched:.2} s, floored {floored:.2} s");
    assert!(launched < floored, "{launched} against {floored}");
}

/// Held on the bite against the brake (half the pedal) the clutches heat up and wear;
/// once hot the gearbox lets the engine rev less pulling away; standing idle they cool.
#[test]
fn the_clutches_heat_up_slipping() {
    let (mut car, terrain) = standing(Selector::Drive);
    car.controls.brake = 1.0;
    car.controls.throttle = 0.5;
    run(&mut car, &terrain, 2.0);
    let cool = car.drivetrain.rpm;
    run(&mut car, &terrain, 90.0);
    let heat = car.drivetrain.clutch_heat;
    let hot = car.drivetrain.rpm;
    println!(
        "{heat:.0} K, wear {:.4}, {cool:.0} rpm cool, {hot:.0} hot",
        car.drivetrain.clutch_wear
    );
    assert!(
        heat > crate::physics::drivetrain::DUAL_CLUTCH_HOT,
        "{heat} K"
    );
    assert!(car.drivetrain.clutch_wear > 0.0);
    assert!(hot < cool - 300.0, "{hot} against {cool} rpm");
    car.controls.throttle = 0.0;
    run(&mut car, &terrain, 120.0);
    assert!(car.drivetrain.clutch_heat < heat / 2.0);
}

/// A racer's presses put a dual-clutch gearbox in S from N, P or D (user's decision), a
/// converter automatic's in D.
#[test]
fn racers_put_a_dual_clutch_gearbox_in_s() {
    for from in [Selector::Neutral, Selector::Park, Selector::Drive] {
        let (mut car, _) = standing(from);
        let engine = car.setup.engine.clone();
        let presses = car.drivetrain.presses_to_race(&engine);
        assert!(!car.drivetrain.move_lever(&engine, presses, 0.0, 0.0));
        assert_eq!(car.drivetrain.selector(), Selector::Sport, "from {from:?}");
    }
    let setup = CarSetup::of_trim(&crate::catalogue::builtin(), "harlow.5-0-auto").unwrap();
    let car = Car::standing(setup, &Terrain::flat());
    assert!(car.setup.engine.automatic.is_some_and(|a| !a.dual_clutch));
    let engine = car.setup.engine.clone();
    assert_eq!(
        car.drivetrain.presses_to_race(&engine),
        car.drivetrain.presses_to(&engine, 1)
    );
}
