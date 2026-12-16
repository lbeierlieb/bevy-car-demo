//! Anti-dive, anti-lift and anti-squat: what the side view's geometry
//! (`ArmGeometry::side_swing`) says against what the springs of a braking and a pulling
//! car do, measured against the same car with no side view.

use crate::maths;
use bevy::prelude::*;

use super::aero::gear_for;
use super::{CHASSIS_HZ, steer_straight, step_car};
use crate::car::{Car, CarSetup};
use crate::physics::drivetrain::Drive;
use crate::physics::suspension::AxleSetup;
use crate::terrain::Terrain;

/// How far an axle's patch and hub move back per metre the wheel goes up at the ride
/// height (m/m; forward: less than nothing).
fn paths(axle: &AxleSetup) -> (f32, f32) {
    let g = &axle.geometry;
    let pose = |t: f32| g.pose(t, 0.0, 1.0, 0.0);
    let at = |theta: f32| {
        let (low, high) = (pose(theta - 1e-3), pose(theta + 1e-3));
        (low, high, high.wheel_center.y - low.wheel_center.y)
    };
    let design = g.design_angle();
    let theta = design + g.ride / (at(design).2 / 2e-3);
    let (low, high, rise) = at(theta);
    let r = axle.tire.radius;
    (
        (high.contact_point(r).z - low.contact_point(r).z) / rise,
        (high.wheel_center.z - low.wheel_center.z) / rise,
    )
}

/// What the geometry gives (shares of the load moved, 1 the whole): the front's
/// anti-dive and the rear's anti-lift braking (by the brakes' balance), and pulling away
/// the front's anti-lift and the rear's anti-squat (by the drive's split).
#[derive(Clone, Copy, Debug)]
struct Anti {
    dive: f32,
    rear_lift: f32,
    front_lift: f32,
    squat: f32,
}

fn drive_shares(setup: &CarSetup) -> [f32; 2] {
    match setup.engine.drive {
        Drive::Front => [1.0, 0.0],
        Drive::Rear => [0.0, 1.0],
        Drive::All { front } => [front, 1.0 - front],
    }
}

fn anti(setup: &CarSetup) -> Anti {
    let height = setup.front.tire.radius - setup.front.geometry.wheel_center.y;
    let lever = (setup.rear_z - setup.front_z) / height;
    let (front_patch, front_hub) = paths(&setup.front);
    let (rear_patch, rear_hub) = paths(&setup.rear);
    let [front_drive, rear_drive] = drive_shares(setup);
    Anti {
        dive: setup.brake_bias * -front_patch * lever,
        rear_lift: (1.0 - setup.brake_bias) * rear_patch * lever,
        front_lift: front_drive * -front_hub * lever,
        squat: rear_drive * rear_hub * lever,
    }
}

/// The car with no side view.
fn without_side_view(mut setup: CarSetup) -> CarSetup {
    for axle in [&mut setup.front, &mut setup.rear]
        .into_iter()
        .chain(setup.corners.iter_mut())
    {
        axle.geometry.side_swing = 0.0;
    }
    setup
}

/// What a car's springs did: each axle's travel from where it was (m, up), the body's
/// pitch (degrees, nose up) and the car's acceleration (g, forward), over the last half
/// second of a second and a half braking or pulling (its pitch settled by then).
#[derive(Clone, Copy, Debug)]
struct Pitched {
    front: f32,
    rear: f32,
    pitch: f32,
    accel: f32,
}

impl Pitched {
    /// Each axle's travel per g, front and rear.
    fn per_g(&self) -> [f32; 2] {
        [self.front / self.accel, self.rear / self.accel]
    }
}

/// A car going straight at `kmh` on warm tires, then for a second and a half braking at
/// `brake` out of gear, or (`brake` 0) pulling at half throttle in the gear for that
/// speed (short of wheelspin and traction control, whose brake on a driven wheel pulls
/// the body down as the drive holds it up).
fn pitched(setup: CarSetup, kmh: f32, brake: f32) -> Pitched {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    let speed = kmh / 3.6;
    let gear = if brake > 0.0 {
        0
    } else {
        gear_for(&car.setup, speed)
    };
    car.drivetrain.automatic = true;
    car.drivetrain.shift_to(&car.setup.engine, gear);
    car.rolling(speed);
    let dt = 1.0 / CHASSIS_HZ as f32;
    let steps = CHASSIS_HZ as usize;
    let travel = |car: &Car| {
        let t = |i: usize| (car.corners[i].travel + car.corners[i + 1].travel) / 2.0;
        [t(0), t(2)]
    };
    let pitch = |car: &Car| maths::asin((car.body.rotation * Vec3::NEG_Z).y).to_degrees();
    // Settling from where it was put down (three seconds), the throttle holding the
    // speed.
    for _ in 0..3 * steps {
        let forward = car.forward_speed();
        car.controls.steer = steer_straight(&car, 0.0);
        car.controls.throttle = if brake > 0.0 {
            0.0
        } else {
            (0.3 + 0.5 * (speed - forward)).clamp(0.0, 1.0)
        };
        step_car(&mut car, &terrain, dt);
    }
    let (was, was_pitch) = (travel(&car), pitch(&car));
    let mut sum = [0.0; 4];
    let mut count = 0.0;
    let mut last = car.forward_speed();
    for step in 0..steps * 3 / 2 {
        car.controls.steer = steer_straight(&car, 0.0);
        car.controls.brake = brake;
        car.controls.throttle = if brake > 0.0 { 0.0 } else { 0.5 };
        step_car(&mut car, &terrain, dt);
        let forward = car.forward_speed();
        if step >= steps {
            let now = travel(&car);
            let sample = [
                now[0] - was[0],
                now[1] - was[1],
                pitch(&car) - was_pitch,
                (forward - last) / dt / 9.81,
            ];
            for (s, v) in sum.iter_mut().zip(sample) {
                *s += v;
            }
            count += 1.0;
        }
        last = forward;
    }
    let [front, rear, pitch, accel] = sum.map(|s| s / count);
    Pitched {
        front,
        rear,
        pitch,
        accel,
    }
}

/// The share of a travel per g that the side view takes away.
fn measured(with: f32, without: f32) -> f32 {
    1.0 - with / without
}

/// The Harlow 5.0 (struts in front, wishbones at the rear, rear drive) dives braking and
/// squats pulling away less, by what its geometry says: anti-dive and the rear's
/// anti-lift braking, anti-squat pulling (each within 0.1 of it, as the load moved on and
/// off the tires isn't quite the step's lever).
#[test]
fn the_side_view_holds_the_body_up_as_its_geometry_says() {
    let setup = CarSetup::of_trim(&crate::catalogue::builtin(), "harlow.5-0").unwrap();
    let geometry = anti(&setup);
    let flat = without_side_view(setup.clone());
    let [braking, braking_flat] = [&setup, &flat].map(|s| pitched(s.clone(), 90.0, 0.4));
    let [pulling, pulling_flat] = [&setup, &flat].map(|s| pitched(s.clone(), 30.0, 0.0));
    let (b, bf) = (braking.per_g(), braking_flat.per_g());
    let (p, pf) = (pulling.per_g(), pulling_flat.per_g());
    let dive = measured(b[0], bf[0]);
    let rear_lift = measured(b[1], bf[1]);
    let squat = measured(p[1], pf[1]);
    println!(
        "geometry {geometry:?}; measured dive {dive:.2}, rear lift {rear_lift:.2}, squat \
         {squat:.2}; braking {braking:?} / {braking_flat:?}; pulling {pulling:?} / \
         {pulling_flat:?}"
    );
    assert!(
        braking.accel < -0.4 && pulling.accel > 0.2,
        "{braking:?} {pulling:?}"
    );
    assert!((0.1..0.35).contains(&geometry.dive), "{geometry:?}");
    assert!((dive - geometry.dive).abs() < 0.1, "{dive} {geometry:?}");
    assert!(
        (rear_lift - geometry.rear_lift).abs() < 0.1,
        "{rear_lift} {geometry:?}"
    );
    assert!((squat - geometry.squat).abs() < 0.1, "{squat} {geometry:?}");
    // The body pitches less both ways.
    assert!(braking.pitch.abs() < braking_flat.pitch.abs());
    assert!(pulling.pitch.abs() < pulling_flat.pitch.abs());
}

/// Prints every trim's anti-dive, anti-lift and anti-squat as its geometry has them, and
/// its body's pitch braking at 0.4 of the pedal from 90 km/h and pulling at half
/// throttle from 30, with and without its side view.
#[test]
#[ignore]
fn anti_geometry() {
    let catalogue = crate::catalogue::builtin();
    let only = std::env::var("TRIMS").unwrap_or_default();
    for trim in &catalogue.trims {
        if !(only.is_empty() || only.split(',').any(|t| t == trim.id)) {
            continue;
        }
        let setup = CarSetup::of_trim(&catalogue, &trim.id).expect("a trim");
        let a = anti(&setup);
        let flat = without_side_view(setup.clone());
        let [braking, braking_flat] = [&setup, &flat].map(|s| pitched(s.clone(), 90.0, 0.4));
        let [pulling, pulling_flat] = [&setup, &flat].map(|s| pitched(s.clone(), 30.0, 0.0));
        let (b, bf) = (braking.per_g(), braking_flat.per_g());
        let (p, pf) = (pulling.per_g(), pulling_flat.per_g());
        println!(
            "{}: anti-dive {:.0} % (measured {:.0}), rear anti-lift {:.0} % ({:.0}), front \
             anti-lift {:.0} % ({:.0}), anti-squat {:.0} % ({:.0}); braking {:.2} g pitch \
             {:.2}° (without {:.2}°), pulling {:.2} g pitch {:.2}° (without {:.2}°)",
            trim.id,
            100.0 * a.dive,
            100.0 * measured(b[0], bf[0]),
            100.0 * a.rear_lift,
            100.0 * measured(b[1], bf[1]),
            100.0 * a.front_lift,
            100.0 * measured(p[0], pf[0]),
            100.0 * a.squat,
            100.0 * measured(p[1], pf[1]),
            braking.accel,
            braking.pitch,
            braking_flat.pitch,
            pulling.accel,
            pulling.pitch,
            pulling_flat.pitch,
        );
    }
}
