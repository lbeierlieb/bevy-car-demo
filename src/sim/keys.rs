//! Driving on keys and buttons: gas and brake ramp in (`car::KEY_GAS_RISE`), as key
//! steering turns the wheels gradually, so a full press doesn't upset the car.

use bevy::prelude::*;

use super::handling::with_knuckles;
use super::{STEP, step_car};
use crate::car::{Car, CarSetup, DriverInput};
use crate::terrain::Terrain;

/// Gas and brake on keys (or analogue, `keys` false), the aids on as for a keyboard.
fn pedals(throttle: f32, brake: f32, keys: bool) -> DriverInput {
    DriverInput {
        throttle,
        brake,
        throttle_keys: keys,
        brake_keys: keys,
        traction_control: true,
        abs: true,
        ..default()
    }
}

fn drive(car: &mut Car, input: DriverInput, steps: usize) {
    for _ in 0..steps {
        car.drive(&input, STEP);
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 2e-3
}

/// A press rises at its rate, a release falls at its (faster) one; an analogue pedal is
/// where it's pushed at once; the full power button lifts the limit and the gas rises on.
#[test]
fn pedals_on_keys_ramp_and_analogue_ones_dont() {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(CarSetup::factory(0, 0), &terrain, 0.0, 0.0, 0.0);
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
    // The profile's limit (0.6) is reached sooner; the full power button lifts it and the
    // gas rises on at the same rate.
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
    let mut input = pedals(1.0, 0.0, keys);
    input.traction_control = tc;
    let mut spin = 0.0;
    for _ in 0..(1.5 / STEP) as usize {
        car.drive(&input, STEP);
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
        assert!(went_ramped > 0.95 * went_at_once);
    }
}

/// The Vireo moving at `speed` (m/s) straight on, its controls driven but not the car (the
/// keys' rates only look at the speed): the front wheels (share of full lock) after a
/// tap of the left key for `tap` s, and `back` s after it's let go.
fn tapped(speed: f32, tap: f32, back: f32) -> (f32, f32) {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(CarSetup::factory(0, 0), &terrain, 0.0, 0.0, 0.0);
    car.body.velocity = car.body.rotation * Vec3::NEG_Z * speed;
    let keys = |left| DriverInput {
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
