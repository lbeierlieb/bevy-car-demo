//! Printers for comparing the corners' substep rate (`SUBSTEPS`): the suspension and the
//! tires standing, dropped, over kerbs and rough roads, on locked and ABS brakes, in a
//! burnout and creeping at full lock. Run the same at each rate and compare:
//! `cargo test --profile release-dev rates:: -- --ignored --nocapture --test-threads 1`.

use bevy::prelude::*;

use super::kerbs::drive_at_kerb_in;
use super::{CHASSIS_HZ, SUBSTEPS, steer_straight, step_car};
use crate::car::{Car, CarSetup, Controls};
use crate::terrain::Terrain;

const DT: f32 = 1.0 / CHASSIS_HZ as f32;

fn sq(x: f32) -> f32 {
    x * x
}

/// The cars compared: a small hatch, the V8 coupé, the live axle, the track kit at its
/// stiffest clicks (the Harlow 5.0 Drift), the formula car.
fn cars() -> Vec<(&'static str, CarSetup)> {
    let catalogue = crate::catalogue::builtin();
    let trim = |id| CarSetup::of_trim(&catalogue, id).unwrap();
    let mut stiff = trim("harlow.5-0-drift");
    stiff.build.dampers = [Some([6.0, 6.0]); 2];
    let stiff = CarSetup::with_car(
        stiff.build.clone(),
        stiff.engine.parts.clone(),
        stiff.engine.build.clone(),
        stiff.car.clone(),
    );
    vec![
        ("vireo.1-6", trim("vireo.1-6")),
        ("harlow.5-0", trim("harlow.5-0")),
        ("corwin.4-7", trim("corwin.4-7")),
        ("drift+6clicks", stiff),
        ("skerry.2-0", trim("skerry.2-0")),
    ]
}

fn settle(car: &mut Car, terrain: &Terrain, seconds: f32) {
    for _ in 0..(seconds / DT) as usize {
        step_car(car, terrain, DT);
    }
}

fn header(what: &str) {
    println!(
        "== {what} (corners at {:.0} Hz)",
        CHASSIS_HZ * SUBSTEPS as f64
    );
}

/// Standing a minute on flat ground (parking brake off, neutral), and on a 20 % slope on
/// the handbrake nose up, nose down and across: how far it crept, the fastest the body
/// moved, the vertical acceleration's RMS (jitter) and the fastest wheel spin.
#[test]
#[ignore]
fn standing_still() {
    header("standing still, 60 s");
    let flat = Terrain::flat();
    let slope = Terrain::tilted(0.2);
    for (name, setup) in cars() {
        // (terrain, yaw: nose +x is -π/2)
        let cases = [
            ("flat", &flat, 0.0),
            ("slope up", &slope, -std::f32::consts::FRAC_PI_2),
            ("slope down", &slope, std::f32::consts::FRAC_PI_2),
            ("slope across", &slope, 0.0),
        ];
        for (case, terrain, yaw) in cases {
            let mut car = Car::spawn_at(setup.clone(), terrain, 0.0, 0.0, yaw);
            car.parking_brake = false;
            car.drivetrain.shift_to(&car.setup.engine, 0);
            if case != "flat" {
                car.controls.handbrake = 1.0;
            }
            settle(&mut car, terrain, 3.0);
            let start = car.body.position;
            let (mut fastest, mut spin, mut acc2, mut n) = (0.0f32, 0.0f32, 0.0f64, 0);
            let mut last = car.body.velocity;
            for _ in 0..(60.0 / DT) as usize {
                step_car(&mut car, terrain, DT);
                let v = car.body.velocity;
                fastest = fastest.max(v.length());
                acc2 += f64::from(((v - last) / DT).length_squared());
                n += 1;
                last = v;
                for c in &car.corners {
                    spin = spin.max(c.omega.abs());
                }
            }
            println!(
                "{name:14} {case:12}: crept {:7.3} mm, fastest {:.2e} m/s, jitter {:.2e} m/s² RMS, \
                 wheel spin {:.2e} rad/s",
                1000.0 * (car.body.position - start).length(),
                fastest,
                (acc2 / n as f64).sqrt(),
                spin
            );
        }
    }
}

/// Settled, then lifted `drop` m and let fall: the body's height against its rest (the
/// deepest below it: overshoot; the next highest over it), when it stays within 1 mm,
/// how many times it crosses the rest height, the most a tire carries, how many steps a
/// wheel is off the ground after first touching (settling: within 1 mm of where it ends), and the wheels' travel's chatter (the
/// RMS of its second difference in the first half second after touching, mm).
#[test]
#[ignore]
fn dropped() {
    header("dropped");
    let terrain = Terrain::flat();
    for (name, setup) in cars() {
        for drop in [0.05, 0.15] {
            let mut car = Car::spawn_at(setup.clone(), &terrain, 0.0, 0.0, 0.0);
            car.parking_brake = true;
            settle(&mut car, &terrain, 4.0);
            let rest = car.body.position.y;
            car.body.position.y += drop;
            car.body.velocity = Vec3::ZERO;
            let (mut deepest, mut rebound, mut settled, mut crossings) = (0.0f32, 0.0f32, 0.0, 0);
            let (mut load, mut off, mut touched) = (0.0f32, 0, None::<usize>);
            let mut travels: Vec<[f32; 4]> = Vec::new();
            let mut above = true;
            let mut heights = Vec::new();
            let mut down = false;
            for step in 0..(4.0 / DT) as usize {
                step_car(&mut car, &terrain, DT);
                let y = car.body.position.y - rest;
                let contact = car.corners.iter().any(|c| c.contact.is_some());
                if touched.is_none() && contact {
                    touched = Some(step);
                }
                if let Some(at) = touched {
                    deepest = deepest.min(y);
                    if y < 0.0 {
                        down = true;
                    }
                    if down {
                        rebound = rebound.max(y);
                    }
                    off += car.corners.iter().filter(|c| c.contact.is_none()).count();
                    if (y > 0.0) != above {
                        crossings += 1;
                        above = y > 0.0;
                    }
                    heights.push((step, y));
                    if step < at + (0.5 / DT) as usize {
                        travels.push(car.corners.each_ref().map(|c| c.travel));
                    }
                }
                for c in &car.corners {
                    load = load.max(c.contact.map_or(0.0, |c| c.load));
                }
            }
            let last = heights.last().map_or(0.0, |h| h.1);
            for &(step, y) in &heights {
                if (y - last).abs() > 0.001 {
                    settled = (step + 1) as f32 * DT;
                }
            }
            let mut chatter = 0.0;
            for w in travels.windows(3) {
                for k in 0..4 {
                    let d2 = w[2][k] - 2.0 * w[1][k] + w[0][k];
                    chatter += d2 * d2;
                }
            }
            let chatter = (chatter / (4.0 * travels.len().max(1) as f32)).sqrt();
            println!(
                "{name:14} from {:3.0} mm: overshoot {:6.1} mm, rebound {:5.1} mm, settled {:.2} s, \
                 crossings {crossings:2}, most load {load:6.0} N, wheel-steps off {off:3}, \
                 travel chatter {:.3} mm",
                drop * 1000.0,
                -deepest * 1000.0,
                rebound * 1000.0,
                settled,
                chatter * 1000.0,
            );
        }
    }
}

/// The kerb (`kerbs::drive_at_kerb_in`) for the cars here, as `kerb_hits` prints it.
#[test]
#[ignore]
fn kerbs() {
    header("kerbs");
    for (name, setup) in cars() {
        for (kmh, angle) in [(30.0, 20.0), (50.0, 45.0)] {
            let run = drive_at_kerb_in(
                setup.clone(),
                2.0,
                f32::to_radians(angle),
                kmh / 3.6,
                3,
                2.5,
            );
            println!("{name:14} at {kmh} km/h, {angle}°: {run:?}");
        }
    }
}

/// Straight along a rough road (ISO 8608's class C and D) at 100 km/h for 4 s, held
/// straight: the share of wheel-steps off the ground, the most a tire carried, the loads'
/// spread (their RMS about each wheel's mean, as a share of it), the furthest travel and
/// the body's vertical acceleration's RMS.
#[test]
#[ignore]
fn rough_roads() {
    header("rough roads at 100 km/h");
    for roughness in [256.0, 1024.0] {
        let terrain = Terrain::flat_road(roughness);
        for (name, setup) in cars() {
            let mut car = Car::spawn_at(setup, &terrain, 0.0, 420.0, 0.0);
            car.parking_brake = false;
            car.warm_tires();
            let gear = super::aero::gear_for(&car.setup, 100.0 / 3.6);
            car.drivetrain.shift_to(&car.setup.engine, gear);
            settle(&mut car, &terrain, 0.5);
            let speed = 100.0 / 3.6;
            car.rolling(speed);
            let (mut off, mut n, mut most, mut travel) = (0usize, 0usize, 0.0f32, 0.0f32);
            let mut loads: [Vec<f32>; 4] = Default::default();
            let (mut acc2, mut last) = (0.0f32, car.body.velocity.y);
            for _ in 0..(4.0 / DT) as usize {
                let ahead = car.forward_speed();
                car.controls = Controls {
                    throttle: (0.3 + (speed - ahead) * 0.5).clamp(0.0, 1.0),
                    steer: steer_straight(&car, 0.0),
                    ..default()
                };
                step_car(&mut car, &terrain, DT);
                for (k, c) in car.corners.iter().enumerate() {
                    n += 1;
                    let load = c.contact.map_or(0.0, |c| c.load);
                    if c.contact.is_none() {
                        off += 1;
                    }
                    most = most.max(load);
                    loads[k].push(load);
                    travel = travel.max(c.travel.abs());
                }
                let v = car.body.velocity.y;
                acc2 += sq((v - last) / DT);
                last = v;
            }
            let spread = loads
                .iter()
                .map(|l| {
                    let mean = l.iter().sum::<f32>() / l.len() as f32;
                    (l.iter().map(|x| sq(x - mean)).sum::<f32>() / l.len() as f32).sqrt() / mean
                })
                .sum::<f32>()
                / 4.0;
            println!(
                "{name:14} class {roughness:4.0}: off {:5.2} %, most load {most:6.0} N, load spread \
                 {:5.1} %, travel {:4.0} mm, body {:.2} m/s² RMS, ended at {:.1} km/h",
                100.0 * off as f32 / n as f32,
                100.0 * spread,
                1000.0 * travel,
                (acc2 / (4.0 / DT)).sqrt(),
                car.forward_speed() * 3.6
            );
        }
    }
}

/// Full brakes without ABS from walking pace and from 30 km/h (wheels locked), and with
/// ABS from 100 km/h: the distance and time to stop, how often a wheel's brake torque
/// turned (ABS hunting: reversals of its change a second), the slip's RMS while braking
/// above `ABS_SPEED`, then two seconds stood on the brakes: the fastest the body moved
/// and pitched.
#[test]
#[ignore]
fn braking() {
    header("braking");
    let terrain = Terrain::flat();
    for (name, setup) in cars() {
        for (kmh, abs) in [(5.0, false), (30.0, false), (100.0, true)] {
            let mut car = Car::standing(setup.clone(), &terrain);
            car.abs = abs;
            car.drivetrain.shift_to(&car.setup.engine, 0);
            settle(&mut car, &terrain, 1.0);
            car.rolling(kmh / 3.6);
            car.controls.brake = 1.0;
            let start = car.body.position;
            let (mut t, mut turns, mut slip2, mut slips) = (0.0, 0, 0.0f32, 0);
            let mut last = car.corners.each_ref().map(|c| (c.brake_torque, 0.0f32));
            while car.body.velocity.length() > 0.02 && t < 20.0 {
                step_car(&mut car, &terrain, DT);
                t += DT;
                for (k, c) in car.corners.iter().enumerate() {
                    let d = c.brake_torque - last[k].0;
                    if d * last[k].1 < 0.0 {
                        turns += 1;
                    }
                    last[k] = (c.brake_torque, if d != 0.0 { d } else { last[k].1 });
                    if car.body.velocity.length() > 3.0 {
                        slip2 += c.slips[0] * c.slips[0];
                        slips += 1;
                    }
                }
            }
            let distance = car.body.position.distance(start);
            let (mut fastest, mut pitch) = (0.0f32, 0.0f32);
            for _ in 0..(2.0 / DT) as usize {
                step_car(&mut car, &terrain, DT);
                fastest = fastest.max(car.body.velocity.length());
                pitch = pitch.max(car.body.angular_velocity.length());
            }
            println!(
                "{name:14} from {kmh:3.0} km/h {}: {distance:6.2} m in {t:5.2} s, brake turns {:5.1}/s \
                 per wheel, slip ratio {:.3} RMS; stood: {:.1e} m/s, {:.1e} rad/s",
                if abs { "ABS   " } else { "locked" },
                turns as f32 / t.max(DT) / 4.0,
                (slip2 / slips.max(1) as f32).sqrt(),
                fastest,
                pitch
            );
        }
    }
}

/// A burnout: a rear-drive V8 standing on 0.6 of the brakes, floored in first with no
/// traction control for 3 s; then a launch the same without the brakes. The driven
/// wheels' rims' fastest, how far it went, the rear loads' spread and the hottest rib.
#[test]
#[ignore]
fn burnout() {
    header("burnout");
    let terrain = Terrain::flat();
    let catalogue = crate::catalogue::builtin();
    for trim in ["harlow.5-0", "corwin.4-7"] {
        for brake in [0.6, 0.0] {
            let setup = CarSetup::of_trim(&catalogue, trim).unwrap();
            let mut car = Car::standing(setup, &terrain);
            car.traction_control = false;
            car.drivetrain.shift_to(&car.setup.engine, 1);
            settle(&mut car, &terrain, 1.0);
            let start = car.body.position;
            let (mut rim, mut loads) = (0.0f32, Vec::new());
            for _ in 0..(3.0 / DT) as usize {
                car.controls = Controls {
                    throttle: 1.0,
                    brake,
                    steer: steer_straight(&car, crate::car::STANDING_YAW),
                    ..default()
                };
                step_car(&mut car, &terrain, DT);
                for c in &car.corners[2..] {
                    rim = rim.max(c.omega.abs() * car.setup.corners[2].tire.radius);
                    loads.push(c.contact.map_or(0.0, |c| c.load));
                }
            }
            let mean = loads.iter().sum::<f32>() / loads.len() as f32;
            let spread =
                (loads.iter().map(|x| sq(x - mean)).sum::<f32>() / loads.len() as f32).sqrt();
            let hottest = (car.corners.iter())
                .flat_map(|c| c.tread.surface)
                .fold(0.0f32, f32::max);
            println!(
                "{trim:12} brake {brake}: rims {:5.1} m/s, went {:6.2} m at {:5.1} km/h, rear load \
                 spread {:4.1} % , hottest rib {hottest:5.1} °C",
                rim,
                car.body.position.distance(start),
                car.forward_speed() * 3.6,
                100.0 * spread / mean
            );
        }
    }
}

/// Creeping at full lock at 0.3, 1 and 3 m/s (held by the throttle), and a car sliding
/// sideways at 2 m/s on locked brakes: the front left tire's side force's chatter (the RMS
/// of its change a step, N), the yaw rate's spread, and for the slide the time to stop.
#[test]
#[ignore]
fn low_speed_relaxation() {
    header("low-speed relaxation");
    let terrain = Terrain::flat();
    for (name, setup) in cars() {
        for speed in [0.3, 1.0, 3.0] {
            let mut car = Car::standing(setup.clone(), &terrain);
            car.drivetrain.shift_to(&car.setup.engine, 1);
            settle(&mut car, &terrain, 1.0);
            car.rolling(speed);
            let (mut fy, mut chatter, mut yaws) = (None::<f32>, 0.0f32, Vec::new());
            for step in 0..(8.0 / DT) as usize {
                let ahead = car.forward_speed();
                car.controls = Controls {
                    throttle: (0.1 + (speed - ahead) * 0.5).clamp(0.0, 1.0),
                    brake: ((ahead - speed) * 0.5).clamp(0.0, 1.0),
                    steer: 1.0,
                    ..default()
                };
                step_car(&mut car, &terrain, DT);
                if step as f32 * DT > 3.0 {
                    let now = car.corners[0].contact.map_or(0.0, |c| c.tire.fy);
                    if let Some(fy) = fy {
                        chatter += sq(now - fy);
                    }
                    fy = Some(now);
                    yaws.push(car.body.angular_velocity.y);
                }
            }
            let n = yaws.len() as f32;
            let mean = yaws.iter().sum::<f32>() / n;
            let spread = (yaws.iter().map(|y| sq(y - mean)).sum::<f32>() / n).sqrt();
            println!(
                "{name:14} full lock at {speed} m/s: side force chatter {:7.2} N, yaw {mean:.4} ± \
                 {spread:.5} rad/s, at {:.2} m/s",
                (chatter / n).sqrt(),
                car.forward_speed()
            );
        }
        let mut car = Car::standing(setup.clone(), &terrain);
        car.drivetrain.shift_to(&car.setup.engine, 0);
        settle(&mut car, &terrain, 1.0);
        car.body.velocity = car.body.rotation * Vec3::X * 2.0;
        car.controls.brake = 1.0;
        let (mut t, mut fy, mut chatter, mut n) = (0.0, None::<f32>, 0.0f32, 0);
        while t < 4.0 {
            step_car(&mut car, &terrain, DT);
            t += DT;
            let now = car.corners[0].contact.map_or(0.0, |c| c.tire.fy);
            if let Some(fy) = fy {
                chatter += sq(now - fy);
                n += 1;
            }
            fy = Some(now);
            if car.body.velocity.length() < 0.01 {
                break;
            }
        }
        println!(
            "{name:14} sliding sideways at 2 m/s, braked: stopped in {t:.2} s, side force chatter \
             {:7.1} N, left at {:.1e} m/s",
            (chatter / n.max(1) as f32).sqrt(),
            car.body.velocity.length()
        );
    }
}
