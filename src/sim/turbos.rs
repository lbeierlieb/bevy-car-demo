//! The factory turbo cars driven normally and hard, in S and in D: none wears its turbo
//! (the turbine's metal stays under its limit, the shaft under its speed limit).

use super::{CHASSIS_HZ, step_car};
use crate::car::{Car, CarSetup};
use crate::physics::drivetrain::Selector;
use crate::terrain::Terrain;

const DT: f32 = 1.0 / CHASSIS_HZ as f32;

/// How a drive asks for the pedals (throttle, brake) at `t` (s).
type Pattern = fn(f32, &Car) -> (f32, f32);

/// The throttle holding `kmh` on the level.
fn hold(car: &Car, kmh: f32) -> f32 {
    ((kmh / 3.6 - car.forward_speed()) * 0.3 + 0.15).clamp(0.0, 1.0)
}

/// Every factory trim with a turbo.
fn turbo_trims() -> Vec<String> {
    let catalogue = crate::catalogue::builtin();
    (catalogue.trims.iter())
        .filter(|trim| {
            let setup = CarSetup::of_trim(&catalogue, &trim.id).unwrap();
            setup.engine.build.hardware.turbo.is_some()
        })
        .map(|trim| trim.id.clone())
        .collect()
}

/// `trim` from standing in S (`sport`) or D for `seconds` of `pattern`, on the level
/// going straight: its turbo's wear at the end.
fn drive(trim: &str, sport: bool, seconds: f32, pattern: Pattern) -> f32 {
    let terrain = Terrain::flat();
    let setup = CarSetup::of_trim(&crate::catalogue::builtin(), trim).unwrap();
    let mut car = Car::standing(setup, &terrain);
    car.traction_control = true;
    car.abs = true;
    if car.setup.engine.automatic.is_some() {
        let place = |s: Selector| Selector::ALL.iter().position(|&x| x == s).unwrap() as i8;
        let selector = if sport {
            Selector::Sport
        } else {
            Selector::Drive
        };
        let steps = place(selector) - place(car.drivetrain.selector());
        let engine = car.setup.engine.clone();
        car.drivetrain.move_lever(&engine, steps, 0.0, 0.0);
    } else {
        car.drivetrain.automatic = true;
    }
    let mut t = 0.0;
    while t < seconds {
        let (throttle, brake) = pattern(t, &car);
        car.controls.throttle = throttle;
        car.controls.brake = brake;
        car.controls.steer = super::steer_straight(&car, crate::car::STANDING_YAW);
        step_car(&mut car, &terrain, DT);
        t += DT;
    }
    car.drivetrain.engine.damage.turbo
}

/// Every turbo trim driven by `pattern` for `seconds`, in S and in D, side by side: none
/// wears its turbo.
fn none_wear(seconds: f32, pattern: Pattern) {
    let trims = turbo_trims();
    assert!(trims.len() > 3, "{trims:?}");
    let worn: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (trims.iter())
            .flat_map(|trim| [(trim, true), (trim, false)])
            .map(|(trim, sport)| {
                scope.spawn(move || (trim, sport, drive(trim, sport, seconds, pattern)))
            })
            .collect();
        (handles.into_iter())
            .map(|handle| handle.join().unwrap())
            .filter(|&(_, _, wear)| wear > 0.0)
            .map(|(trim, sport, wear)| {
                format!("{trim} in {}: {wear}", if sport { "S" } else { "D" })
            })
            .collect()
    });
    assert!(worn.is_empty(), "{worn:?}");
}

/// Flat out from standing for three minutes, up through the gears and on at top speed
/// until the turbine's metal has settled.
#[test]
fn flat_out_wears_no_factory_turbo() {
    none_wear(180.0, |_, _| (1.0, 0.0));
}

/// Three minutes on the road: pulls, lifts, part throttle, braking and cruising at 80
/// km/h, over and over.
#[test]
fn road_driving_wears_no_factory_turbo() {
    none_wear(180.0, |t, car| match t % 30.0 {
        p if p < 6.0 => (1.0, 0.0),
        p if p < 9.0 => (0.0, 0.0),
        p if p < 12.0 => (0.3, 0.0),
        p if p < 14.0 => (0.0, 0.5),
        p if p < 17.0 => (1.0, 0.0),
        p if p < 18.0 => (0.1, 0.0),
        p if p < 22.0 => (0.6, 0.0),
        p if p < 25.0 => (0.0, 0.7),
        _ => (hold(car, 80.0), 0.0),
    });
}

/// Up to 200 km/h and held there, a minute and a half.
#[test]
fn cruising_fast_wears_no_factory_turbo() {
    none_wear(90.0, |_, car| (hold(car, 200.0), 0.0));
}
