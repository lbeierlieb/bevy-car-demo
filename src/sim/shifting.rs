//! Taking a gear out and putting first in, driven through `Car::drive` with the input the
//! game sends (an H-shifter's gates, shift presses, a clutch pedal or none): the engine
//! runs on when the lever leaves a gate with the clutch up, however low it was dragged,
//! and idles on steadily while first goes in at a standstill with the automatic clutch.

use bevy::prelude::*;

use super::{CHASSIS_HZ, step_car};
use crate::car::{Car, CarSetup, DriverInput};
use crate::terrain::Terrain;

const DT: f32 = 1.0 / CHASSIS_HZ as f32;

/// The car standing on flat ground, warm tires, the parking brake off, as built (a manual
/// in first).
fn standing(trim: &str) -> (Car, Terrain) {
    let setup = CarSetup::of_trim(&crate::catalogue::builtin(), trim).expect("the trim");
    let terrain = Terrain::flat();
    let angle = -0.75 * std::f32::consts::PI;
    let mut car = Car::spawn_at(0, setup, &terrain, -480.0, -480.0, angle);
    car.warm_tires();
    car.parking_brake = false;
    (car, terrain)
}

/// Moving at `speed` (m/s) on flat ground.
fn rolling(car: &mut Car, speed: f32) {
    car.body.velocity = car.body.rotation * Vec3::NEG_Z * speed;
    for corner in car.corners.iter_mut() {
        corner.omega = speed / car.setup.axle(corner.front).tire.radius;
    }
}

/// A step driven by `input`, as the game and the server do it.
fn step(car: &mut Car, terrain: &Terrain, input: DriverInput) {
    car.drive(&input, DT);
    step_car(car, terrain, DT);
}

/// How the driver takes the gear out.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Out {
    /// An H-shifter's lever pulled out of its gate.
    Lever,
    /// A shift down from first (keys, paddles, the shifter's sequential buttons).
    Press,
}

/// What the engine did when a gear came out.
#[derive(Debug)]
struct Taken {
    /// Its speed as the gear came out (rpm), and whether it still ran then.
    before: f32,
    ran: bool,
    /// Over the 2.5 s after: the lowest speed, the speed at the end, still running.
    lowest: f32,
    end: f32,
    running: bool,
    /// The gear a step after the lever left the gate.
    gear: i8,
}

/// Rolls in `gear` with the clutch up at the speed that turns the engine at `rpm`, drives
/// 0.2 s on `throttle` and `brake`, then takes the gear out without touching the clutch
/// (`pedal`: a clutch pedal is bound, and not pressed) and keeps the pedals for 2.5 s.
fn out_of_gear(
    trim: &str,
    pedal: bool,
    how: Out,
    gear: i8,
    rpm: f32,
    throttle: f32,
    brake: f32,
) -> Taken {
    let (mut car, terrain) = standing(trim);
    let engine = car.setup.engine.clone();
    let speed = rpm / engine.rpm_in(gear, 1.0) * car.setup.axle(true).tire.radius;
    let lever = |gate: i8| (how == Out::Lever).then_some(gate);
    let free = DriverInput {
        clutch: pedal.then_some(0.0),
        shifter: lever(0),
        traction_control: true,
        abs: true,
        ..default()
    };
    let pressed = DriverInput {
        clutch: pedal.then_some(1.0),
        ..free
    };
    let in_gear = DriverInput {
        shifter: lever(gear),
        ..free
    };
    // Into the gear: with the lever through neutral, by presses from the first it's built in.
    step(&mut car, &terrain, pressed);
    for i in 0..90 {
        rolling(&mut car, speed);
        let shift = (how == Out::Press && i == 0) as i8 * (gear - 1);
        step(
            &mut car,
            &terrain,
            DriverInput {
                shift,
                shifter: lever(gear),
                ..pressed
            },
        );
    }
    // The clutch comes up, the wheels bring the engine to their speed.
    for _ in 0..120 {
        rolling(&mut car, speed);
        step(&mut car, &terrain, in_gear);
    }
    assert_eq!(car.drivetrain.gear, gear, "{trim} into {gear}");
    for _ in 0..24 {
        step(
            &mut car,
            &terrain,
            DriverInput {
                throttle,
                brake,
                ..in_gear
            },
        );
    }
    let (before, ran) = (car.drivetrain.rpm, car.drivetrain.running);
    let out = DriverInput {
        throttle,
        brake,
        ..free
    };
    let shift = if how == Out::Press { -gear } else { 0 };
    step(&mut car, &terrain, DriverInput { shift, ..out });
    let gear = car.drivetrain.gear;
    let mut lowest = car.drivetrain.rpm;
    for _ in 0..300 {
        step(&mut car, &terrain, out);
        lowest = lowest.min(car.drivetrain.rpm);
    }
    assert_eq!(car.drivetrain.gear, 0);
    Taken {
        before,
        ran,
        lowest,
        end: car.drivetrain.rpm,
        running: car.drivetrain.running,
        gear,
    }
}

/// Out of every gear without the clutch, rolling from under idle to 3000 rpm, coasting,
/// on the gas and braking: an engine that ran in gear runs on in neutral.
fn runs_on_out_of_gear(trim: &str) {
    let idle = (standing(trim).0.setup.engine).idle_rpm();
    let pedals = [(0.0, 0.0), (0.3, 0.0), (0.0, 0.6)];
    let mut cases = Vec::new();
    for pedal in [true, false] {
        for rpm in [650.0, 800.0, 1000.0, 1500.0, 3000.0] {
            cases.extend(pedals.map(|(gas, brake)| (pedal, Out::Lever, 2, rpm, gas, brake)));
        }
        for gear in [1, 3] {
            for rpm in [800.0, 1000.0] {
                cases.push((pedal, Out::Lever, gear, rpm, 0.0, 0.0));
                cases.push((pedal, Out::Lever, gear, rpm, 0.0, 0.6));
            }
        }
        for rpm in [800.0, 1000.0, 1500.0] {
            cases.push((pedal, Out::Press, 1, rpm, 0.0, 0.0));
            cases.push((pedal, Out::Press, 1, rpm, 0.0, 0.6));
        }
    }
    for (pedal, how, gear, rpm, gas, brake) in cases {
        let taken = out_of_gear(trim, pedal, how, gear, rpm, gas, brake);
        let case = format!(
            "{trim} pedal {pedal} {how:?} gear {gear} at {rpm} rpm gas {gas} brake {brake}: {taken:?}"
        );
        println!("{case}");
        // Braked under the stall speed in gear with the clutch up, it has stalled before.
        if !taken.ran {
            continue;
        }
        assert!(taken.running, "stalled: {case}");
        if pedal && how == Out::Lever {
            assert_eq!(taken.gear, 0, "the gear stays in: {case}");
        }
        if gas == 0.0 {
            // Back at idle, and never far under where it was or under what idle control
            // lets a free engine fall to coming down (up to 330 rpm under idle, the V8).
            assert!((taken.end - idle).abs() < 150.0, "not idling: {case}");
            assert!(
                taken.lowest > taken.before.min(idle * 0.6) - 30.0,
                "dips: {case}"
            );
        } else {
            // In neutral on the gas it revs up; at once when the driver's hand took the
            // gear out (the automatic clutch's shift shuts the throttle while it lasts).
            assert!(taken.end > 3000.0, "{case}");
            if pedal && how == Out::Lever {
                assert!(taken.lowest > taken.before - 30.0, "the gas waits: {case}");
            }
        }
    }
}

#[test]
fn the_start_car_runs_on_out_of_gear_without_the_clutch() {
    runs_on_out_of_gear("vireo.1-6");
}

#[test]
fn a_two_litre_runs_on_out_of_gear_without_the_clutch() {
    runs_on_out_of_gear("tessel.2-0r");
}

#[test]
fn a_turbo_runs_on_out_of_gear_without_the_clutch() {
    runs_on_out_of_gear("harlow.2-3t");
}

#[test]
fn a_v8_runs_on_out_of_gear_without_the_clutch() {
    runs_on_out_of_gear("corwin.4-7");
}

/// Standing, idling in neutral with no clutch pedal, first goes in by a shift press and
/// by an H-shifter's gate: the automatic clutch stays open, so the engine idles on as in
/// neutral (within 3 rpm in these four) and the car stands.
#[test]
fn first_goes_in_at_idle_without_pulling_the_revs_down() {
    for trim in ["vireo.1-6", "corwin.4-7", "harlow.2-3t", "merrow.r80"] {
        for gate in [false, true] {
            let (mut car, terrain) = standing(trim);
            let idle = car.setup.engine.idle_rpm();
            let neutral = DriverInput {
                shifter: gate.then_some(0),
                traction_control: true,
                abs: true,
                ..default()
            };
            let press = |shift: i8| if gate { 0 } else { shift };
            step(
                &mut car,
                &terrain,
                DriverInput {
                    shift: press(-1),
                    ..neutral
                },
            );
            let mut band = (f32::MAX, 0.0f32);
            for i in 0..600 {
                step(&mut car, &terrain, neutral);
                if i >= 300 {
                    band = (
                        band.0.min(car.drivetrain.rpm),
                        band.1.max(car.drivetrain.rpm),
                    );
                }
            }
            assert_eq!(car.drivetrain.gear, 0);
            let first = DriverInput {
                shifter: gate.then_some(1),
                ..neutral
            };
            step(
                &mut car,
                &terrain,
                DriverInput {
                    shift: press(1),
                    ..first
                },
            );
            let mut lowest = f32::MAX;
            for _ in 0..360 {
                step(&mut car, &terrain, first);
                lowest = lowest.min(car.drivetrain.rpm);
            }
            let (rpm, speed) = (car.drivetrain.rpm, car.forward_speed());
            let case = format!(
                "{trim} gate {gate}: idle {idle}, in neutral {band:?}, lowest {lowest} into first, then {rpm}, {speed} m/s"
            );
            println!("{case}");
            assert!(car.drivetrain.running && car.drivetrain.gear == 1, "{case}");
            assert!(band.0 > idle - 20.0 && band.1 < idle + 20.0, "{case}");
            assert!(
                lowest > band.0 - 10.0 && (rpm - idle).abs() < 10.0,
                "{case}"
            );
            assert!(speed.abs() < 0.05, "{case}");
        }
    }
}
