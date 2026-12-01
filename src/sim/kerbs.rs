//! Kerbs: a sidewalk 10 cm over the road's edge (`Terrain::flat_road_with_sidewalk`) is a
//! bump a car feels, not a launch, and driving along with two wheels up is fine.

use bevy::prelude::*;

use super::{CHASSIS_HZ, steer_straight, step_car};
use crate::car::{Car, CarSetup, Controls, heading};
use crate::terrain::Terrain;

/// What a run over the kerb did: the most the body went up and came down (m/s), its
/// highest vertical acceleration (m/s²), the most it rolled (rad), whether every wheel
/// were up on the sidewalk at once, and the most any wheel was off the ground at once (s).
#[derive(Debug)]
struct Run {
    rise: f32,
    fall: f32,
    jolt: f32,
    roll: f32,
    all_up: bool,
    /// The slowest it went forwards on the way (m/s): a wheel stuck at the kerb stops it.
    slowest: f32,
    airborne: f32,
}

/// A car rolling at `speed` (m/s) in `gear` on the road `off` m left of the kerb, heading `angle`
/// (rad) towards it, holding that heading and speed for `seconds`.
fn drive_at_kerb(off: f32, angle: f32, speed: f32, gear: i8, seconds: f32) -> Run {
    let terrain = Terrain::flat_road_with_sidewalk();
    let kerb = terrain.roads[1].points[0].x - terrain.roads[1].width / 2.0;
    // The road runs along -z; turned by -angle it heads towards +x.
    let yaw = -angle;
    let mut car = Car::spawn_at(0, CarSetup::default(), &terrain, kerb - off, 300.0, yaw);
    car.parking_brake = false;
    car.drivetrain.shift_to(&car.setup.engine, gear);
    let dt = 1.0 / CHASSIS_HZ as f32;
    for _ in 0..(0.5 / dt) as usize {
        step_car(&mut car, &terrain, dt);
    }
    car.body.velocity = car.body.rotation * Vec3::NEG_Z * speed;
    for corner in car.corners.iter_mut() {
        corner.omega = speed / car.setup.axle(corner.front).tire.radius;
    }
    let mut run = Run {
        rise: 0.0,
        fall: 0.0,
        jolt: 0.0,
        roll: 0.0,
        all_up: false,
        slowest: f32::MAX,
        airborne: 0.0,
    };
    let mut last = car.body.velocity.y;
    let mut off_ground = [0.0f32; 4];
    for _ in 0..(seconds / dt) as usize {
        // Hold the speed (the bot's foot) and the heading.
        let ahead = (car.body.rotation * Vec3::NEG_Z).dot(car.body.velocity);
        car.controls = Controls {
            throttle: (0.08 + (speed - ahead) * 0.8).clamp(0.0, 1.0),
            brake: ((ahead - speed) * 0.2).clamp(0.0, 1.0),
            steer: steer_straight(&car, yaw),
            ..default()
        };
        step_car(&mut car, &terrain, dt);
        let v = car.body.velocity.y;
        run.rise = run.rise.max(v);
        run.fall = run.fall.max(-v);
        run.jolt = run.jolt.max(((v - last) / dt).abs());
        last = v;
        let (_, roll, _) = car.body.rotation.to_euler(EulerRot::YXZ);
        run.roll = run.roll.max(roll.abs());
        for (k, corner) in car.corners.iter().enumerate() {
            off_ground[k] = if corner.contact.is_some() {
                0.0
            } else {
                off_ground[k] + dt
            };
            run.airborne = run.airborne.max(off_ground[k]);
        }
        // All four up on the sidewalk (and on it, not past its far edge).
        run.all_up |= car.corners.iter().all(|c| {
            c.contact
                .as_ref()
                .is_some_and(|c| c.point.x > kerb + 0.05 && c.point.x < kerb + 2.95)
        });
        let ahead = (car.body.rotation * Vec3::NEG_Z).dot(car.body.velocity);
        run.slowest = run.slowest.min(ahead);
    }
    assert_eq!(
        heading(car.body.rotation).signum(),
        yaw.signum(),
        "turned round"
    );
    run
}

/// Rolling up at walking pace at 30°: every wheel climbs it, none gets stuck.
#[test]
fn a_kerb_is_climbed_at_walking_pace() {
    let run = drive_at_kerb(1.5, 30f32.to_radians(), 1.5, 1, 6.0);
    println!("walking pace at 30°: {run:?}");
    assert!(run.all_up, "not all wheels on the sidewalk: {run:?}");
    assert!(run.rise < 0.35 && run.airborne < 0.05, "{run:?}");
    assert!(run.slowest > 0.75, "stuck at the kerb: {run:?}");
}

/// At 30 km/h at 20° it's a bump: the body goes up a little, no wheel leaves the ground
/// for long and the car doesn't roll over it.
#[test]
fn a_kerb_at_30_is_a_bump_not_a_launch() {
    let run = drive_at_kerb(2.0, 20f32.to_radians(), 30.0 / 3.6, 3, 2.5);
    println!("30 km/h at 20°: {run:?}");
    assert!(run.all_up, "not all wheels on the sidewalk: {run:?}");
    assert!(run.rise < 0.6, "launched: {run:?}");
    assert!(run.airborne < 0.1, "a wheel in the air: {run:?}");
    assert!(run.roll < 4f32.to_radians(), "rolled: {run:?}");
}

/// Two wheels on the sidewalk, two on the road, at 30 km/h along the kerb: it runs on
/// straight, leaning a little.
#[test]
fn two_wheels_up_on_a_kerb_run_straight() {
    let terrain = Terrain::flat_road_with_sidewalk();
    let kerb = terrain.roads[1].points[0].x - terrain.roads[1].width / 2.0;
    let mut car = Car::spawn_at(0, CarSetup::default(), &terrain, kerb, 300.0, 0.0);
    car.parking_brake = false;
    car.drivetrain.shift_to(&car.setup.engine, 2);
    let dt = 1.0 / CHASSIS_HZ as f32;
    for _ in 0..(0.5 / dt) as usize {
        step_car(&mut car, &terrain, dt);
    }
    let speed = 30.0 / 3.6;
    car.body.velocity = car.body.rotation * Vec3::NEG_Z * speed;
    for corner in car.corners.iter_mut() {
        corner.omega = speed / car.setup.axle(corner.front).tire.radius;
    }
    let (mut roll, start) = (0.0f32, car.body.position);
    for _ in 0..(5.0 / dt) as usize {
        car.controls = Controls {
            throttle: 0.15,
            steer: steer_straight(&car, 0.0),
            ..default()
        };
        step_car(&mut car, &terrain, dt);
        let (_, r, _) = car.body.rotation.to_euler(EulerRot::YXZ);
        roll = roll.max(r.abs());
    }
    let drift = (car.body.position.x - start.x).abs();
    println!(
        "two wheels up: rolled {:.2}°, {drift:.2} m sideways over {:.0} m",
        roll.to_degrees(),
        (car.body.position - start).length()
    );
    assert!(roll < 4f32.to_radians(), "rolled {}°", roll.to_degrees());
    assert!(drift < 1.0, "{drift} m sideways");
    assert!(car.corners.iter().all(|c| c.contact.is_some()));
}
