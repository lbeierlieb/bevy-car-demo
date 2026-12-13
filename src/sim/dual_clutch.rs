//! The dual-clutch gearbox in a car (the Shrike 3.6's): it creeps and holds against the
//! brake, pulls away and shifts without a break in the drive, revs out in D floored,
//! launch control, M's gears, and the clutches heating up.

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

/// Floored in D it pulls away without stalling, shifts up near the redline, and the drive
/// never breaks: the car speeds up through every shift (over each tenth of a second:
/// within a step traction control braking a wheel can hold it back).
#[test]
fn it_shifts_without_a_break_in_the_drive() {
    let (mut car, terrain) = standing(Selector::Drive);
    let ahead = crate::car::heading(car.body.rotation);
    let redline = car.setup.engine.redline_rpm();
    let (mut gear, mut speed, mut time, mut steps) = (1, 0.0f32, 0.0, 0);
    let mut shifts = Vec::new();
    while car.forward_speed() < 150.0 / 3.6 && time < 20.0 {
        car.controls.throttle = 1.0;
        car.controls.steer = crate::sim::steer_straight(&car, ahead);
        let rpm = car.drivetrain.rpm;
        step_car(&mut car, &terrain, DT);
        time += DT;
        assert!(car.drivetrain.running);
        steps += 1;
        let now = car.forward_speed();
        // Past the launch, it never slows (a manual's clutch opens for each shift).
        if steps % 12 == 0 {
            if now > 15.0 / 3.6 {
                assert!(now > speed, "slowed at {:.1} km/h", now * 3.6);
            }
            speed = now;
        }
        if car.drivetrain.selected_gear() != gear {
            gear = car.drivetrain.selected_gear();
            shifts.push(rpm);
        }
    }
    println!("0-150 in {time:.1} s, shifting at {shifts:.0?} rpm");
    assert!(shifts.len() >= 2);
    for rpm in shifts {
        assert!(rpm > redline - 800.0, "shifted at {rpm} rpm");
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

/// M is past S on the lever: there up and down shift gears, a downshift that would
/// over-rev is refused, and down in first goes back to S. A converter's lever has no M.
#[test]
fn m_shifts_the_gears() {
    let (mut car, terrain) = standing(Selector::Sport);
    let engine = car.setup.engine.clone();
    car.drivetrain.shift_by(&engine, 1, 0.0, 0.0);
    assert_eq!(car.drivetrain.selector(), Selector::Manual);
    assert_eq!(car.drivetrain.gear_label(&engine), "M1");
    let ahead = crate::car::heading(car.body.rotation);
    // Pull away in first and hold it: it doesn't shift up by itself.
    for _ in 0..(4.0 / DT) as usize {
        car.controls.throttle = 1.0;
        car.controls.steer = crate::sim::steer_straight(&car, ahead);
        step_car(&mut car, &terrain, DT);
    }
    assert_eq!(car.drivetrain.selected_gear(), 1);
    let omega = |car: &Car| car.forward_speed() / car.setup.rear.tire.radius;
    car.drivetrain
        .shift_by(&engine, 1, omega(&car), car.forward_speed());
    assert_eq!(car.drivetrain.selected_gear(), 2);
    car.controls.throttle = 0.0;
    run(&mut car, &terrain, 1.0);
    // At speed in second, first would over-rev: refused.
    let fast = engine.rpm_in(1, omega(&car)) > engine.redline_rpm();
    car.drivetrain
        .shift_by(&engine, -1, omega(&car), car.forward_speed());
    assert_eq!(car.drivetrain.selected_gear(), if fast { 2 } else { 1 });
    // Stopped, down from first puts the lever back in S.
    car.controls.brake = 1.0;
    run(&mut car, &terrain, 6.0);
    assert_eq!(car.drivetrain.selected_gear(), 1);
    car.drivetrain.shift_by(&engine, -1, 0.0, 0.0);
    assert_eq!(car.drivetrain.selector(), Selector::Sport);
    // The Harlow's converter has none.
    let harlow = CarSetup::of_trim(&crate::catalogue::builtin(), "harlow.5-0-auto").unwrap();
    let mut other = Car::standing(harlow, &terrain);
    let engine = other.setup.engine.clone();
    other.drivetrain.move_lever(&engine, 4, 0.0, 0.0);
    assert_eq!(other.drivetrain.selector(), Selector::Sport);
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
