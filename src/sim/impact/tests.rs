//! What ordinary driving and crashes do to the car's velocity, and what the engine does.

use std::f32::consts::PI;

use super::*;
use crate::car::{Button, CarSetup, Controls, DriverInput};
use crate::physics::collision::{Obstacles, Upright};
use crate::sim::{collide_cars, push_off, steer_straight, step_car};
use crate::terrain::Terrain;

const KMH: f32 = 1.0 / 3.6;

fn settled(trim: &str, terrain: &Terrain, at: Vec2, yaw: f32) -> Car {
    let mut car = Car::spawn_at(CarSetup::named(trim), terrain, at.x, at.y, yaw);
    car.parking_brake = false;
    car.drivetrain.neutral();
    for _ in 0..60 {
        step_car(&mut car, terrain, STEP);
    }
    car
}

fn hatch(terrain: &Terrain, at: Vec2, yaw: f32) -> Car {
    settled("vireo.1-6", terrain, at, yaw)
}

/// The most a run made the car's contacts gather (m/s), and whether they switched its
/// engine off.
#[derive(Debug, Clone, Copy)]
struct Hit {
    most: f32,
    cut: bool,
}

fn hits<const N: usize>(terrain: &Terrain, cars: &mut [Car; N], seconds: f32) -> [Hit; N] {
    let mut most = [0.0f32; N];
    for _ in 0..(seconds / STEP) as usize {
        for car in cars.iter_mut() {
            step_car(car, terrain, STEP);
        }
        let mut watch = |cars: &[Car; N]| {
            for (most, car) in most.iter_mut().zip(cars) {
                *most = most.max(car.impact.gathered.length());
            }
        };
        watch(cars);
        if let [a, rest @ ..] = &mut cars[..]
            && let [b, ..] = rest
        {
            collide_cars(a, b, STEP);
        }
        watch(cars);
    }
    std::array::from_fn(|i| Hit {
        most: most[i],
        cut: cars[i].impact.cut,
    })
}

fn among(half: Vec2, center: Vec2, angle: f32) -> Terrain {
    let mut terrain = Terrain::flat();
    let upright = Upright {
        center,
        half,
        bottom: -0.5,
        top: 6.0,
        angle,
    };
    terrain.obstacles = Obstacles::new(vec![upright], 8.0);
    terrain
}

const WALL: Vec2 = Vec2::new(10.0, 0.3);
const TREE: Vec2 = Vec2::splat(0.3);

/// Head-on into something 8 m ahead.
fn into(half: Vec2, kmh: f32) -> (Car, Hit) {
    let terrain = among(half, Vec2::new(0.0, -8.0), 0.0);
    let mut car = [hatch(&terrain, Vec2::ZERO, 0.0)];
    car[0].rolling(kmh * KMH);
    let [hit] = hits(&terrain, &mut car, 4.0);
    let [car] = car;
    (car, hit)
}

/// Along a wall at `degrees` to it, held in its lane by nobody.
fn along_a_wall(kmh: f32, degrees: f32) -> Hit {
    let yaw = -degrees.to_radians();
    let terrain = among(Vec2::new(0.3, 200.0), Vec2::new(2.5, -190.0), 0.0);
    let mut car = [hatch(&terrain, Vec2::ZERO, yaw)];
    car[0].rolling(kmh * KMH);
    hits(&terrain, &mut car, 5.0)[0]
}

/// Dropped from `height` with the body turned by `rotation`, going `kmh` forwards.
fn dropped(height: f32, rotation: Quat, kmh: f32) -> Hit {
    let terrain = Terrain::flat();
    let mut car = [hatch(&terrain, Vec2::ZERO, 0.0)];
    let body = &mut car[0].body;
    body.position.y += height;
    body.rotation *= rotation;
    body.velocity = Vec3::NEG_Z * kmh * KMH;
    hits(&terrain, &mut car, 4.0)[0]
}

/// Car a at `a` km/h, 7 m behind car b (facing `yaw`) at `b` km/h.
fn two(a: f32, b: f32, yaw: f32) -> [Hit; 2] {
    let terrain = Terrain::flat();
    let mut cars = [
        hatch(&terrain, Vec2::ZERO, 0.0),
        hatch(&terrain, Vec2::new(0.0, -7.0), yaw),
    ];
    cars[0].rolling(a * KMH);
    cars[1].rolling(b * KMH);
    hits(&terrain, &mut cars, 3.0)
}

/// Over the kerb onto the sidewalk at `degrees`.
fn kerb(trim: &str, kmh: f32, degrees: f32) -> Hit {
    let terrain = Terrain::flat_road_with_sidewalk();
    let kerb = terrain.roads[1].points[0].x - terrain.roads[1].width / 2.0;
    let yaw = -degrees.to_radians();
    let mut car = [settled(trim, &terrain, Vec2::new(kerb - 2.0, 300.0), yaw)];
    car[0].rolling(kmh * KMH);
    hits(&terrain, &mut car, 2.0)[0]
}

/// Across the fields of Gerach (ditches, banks, whatever comes, houses and trees taken
/// away) for `seconds`, on the gas.
fn over_the_fields(trim: &str, kmh: f32) -> Vec<Hit> {
    let mut terrain = Terrain::baked().clone();
    terrain.obstacles = Obstacles::default();
    (0..12)
        .map(|i| {
            let at = Vec2::new(-600.0 + 90.0 * i as f32, 2300.0 + 60.0 * (i % 5) as f32);
            let yaw = 0.7 * i as f32;
            let mut car = settled(trim, &terrain, at, yaw);
            car.drivetrain.shift_to(&car.setup.engine.clone(), 3);
            car.rolling(kmh * KMH);
            let mut most = 0.0f32;
            for _ in 0..(12.0 / STEP) as usize {
                car.controls = Controls {
                    throttle: if car.forward_speed() < kmh * KMH {
                        0.7
                    } else {
                        0.0
                    },
                    steer: steer_straight(&car, yaw),
                    ..default()
                };
                step_car(&mut car, &terrain, STEP);
                most = most.max(car.impact.gathered.length());
            }
            Hit {
                most,
                cut: car.impact.cut,
            }
        })
        .collect()
}

/// Prints what each kind of knock takes off a car's velocity, to choose `LOST` by:
/// `cargo test --profile release-dev what_knocks_take -- --ignored --nocapture`.
#[test]
#[ignore]
fn what_knocks_take() {
    let show = |what: String, hit: Hit| {
        let engine = if hit.cut { "off" } else { "" };
        println!("{what:<58} {:6.2} m/s  {engine}", hit.most);
    };
    for trim in ["vireo.1-6", "corwin.4-7", "merrow.r80"] {
        for (kmh, degrees) in [(30.0, 20.0), (50.0, 45.0), (80.0, 60.0), (100.0, 90.0)] {
            show(
                format!("{trim} over a kerb at {kmh} km/h, {degrees}°"),
                kerb(trim, kmh, degrees),
            );
        }
        for kmh in [50.0, 90.0, 130.0] {
            let all = over_the_fields(trim, kmh);
            let mut most: Vec<f32> = all.iter().map(|h| h.most).collect();
            most.sort_by(|a, b| b.total_cmp(a));
            println!("{trim} over Gerach's fields at {kmh} km/h, 12 runs: {most:.1?}");
        }
    }
    for height in [0.5, 1.0, 2.0, 3.0, 5.0] {
        show(
            format!("jump, {height} m down on its wheels, 80 km/h"),
            dropped(height, Quat::IDENTITY, 80.0),
        );
    }
    for height in [1.0, 2.0, 3.0] {
        show(
            format!("{height} m down on its nose (30°), 80 km/h"),
            dropped(height, Quat::from_rotation_x(-PI / 6.0), 80.0),
        );
    }
    // (Flat on its belly: no wheels under it.)
    for height in [0.5, 1.0, 2.0, 3.0, 5.0] {
        let terrain = Terrain::flat();
        let mut car = [hatch(&terrain, Vec2::ZERO, 0.0)];
        for corner in &mut car[0].setup.corners {
            corner.contact = false;
        }
        car[0].body.position.y += height;
        car[0].body.velocity = Vec3::NEG_Z * 80.0 * KMH;
        show(
            format!("{height} m down on its belly (no wheels), 80 km/h"),
            hits(&terrain, &mut car, 3.0)[0],
        );
    }
    for degrees in [3.0, 5.0, 10.0, 15.0, 20.0, 30.0] {
        show(
            format!("along a wall at 100 km/h, {degrees}°"),
            along_a_wall(100.0, degrees),
        );
    }
    for (what, half) in [("wall", WALL), ("tree", TREE)] {
        for kmh in [10.0, 20.0, 25.0, 30.0, 40.0, 50.0, 80.0] {
            show(format!("{what} head-on at {kmh} km/h"), into(half, kmh).1);
        }
    }
    for (height, spin) in [(0.5, 3.0), (1.0, 6.0)] {
        let terrain = Terrain::flat();
        let mut car = [hatch(&terrain, Vec2::ZERO, 0.0)];
        car[0].body.position.y += height;
        car[0].body.velocity = Vec3::NEG_X * 60.0 * KMH;
        car[0].body.angular_velocity = Vec3::Z * spin;
        show(
            format!("rolling over sideways at 60 km/h, {spin} rad/s"),
            hits(&terrain, &mut car, 5.0)[0],
        );
    }
    let pair = |what: String, [a, b]: [Hit; 2]| {
        show(format!("{what}: the one behind"), a);
        show(format!("{what}: the one ahead"), b);
    };
    for more in [5.0, 10.0, 20.0, 30.0] {
        pair(
            format!("bumped at 100 km/h, {more} km/h faster"),
            two(100.0 + more, 100.0, 0.0),
        );
    }
    for kmh in [30.0, 40.0, 50.0, 60.0, 80.0, 100.0, 150.0, 200.0] {
        pair(
            format!("a standing car hit at {kmh} km/h"),
            two(kmh, 0.0, 0.0),
        );
        pair(
            format!("hit in its side at {kmh} km/h"),
            two(kmh, 0.0, PI / 2.0),
        );
    }
    for kmh in [20.0, 30.0, 40.0, 50.0, 80.0] {
        pair(format!("head-on, {kmh} km/h each"), two(kmh, kmh, PI));
    }
    pair("head-on, 80 against 20 km/h".into(), two(80.0, 20.0, PI));
}

/// Into a wall or a tree: over the limit the engine goes off as by the ignition, a little
/// slower it runs on, and the revs run down.
#[test]
fn a_hard_crash_switches_the_engine_off() {
    for half in [WALL, TREE] {
        let (car, hit) = into(half, 25.0);
        assert!(!hit.cut && car.drivetrain.running, "{hit:?}");
        let (car, hit) = into(half, 40.0);
        assert!(hit.cut && hit.most > LOST, "{hit:?}");
        assert!(!car.drivetrain.running && car.drivetrain.switched_off());
        assert!(car.drivetrain.rpm < 1.0, "{}", car.drivetrain.rpm);
    }
}

/// Kerbs, jumps on the wheels, scraping along a wall and bumps between racing cars don't.
#[test]
fn ordinary_driving_keeps_the_engine_on() {
    let hits = [
        ("kerb", kerb("vireo.1-6", 80.0, 60.0)),
        ("jump of 1 m", dropped(1.0, Quat::IDENTITY, 80.0)),
        ("jump of 2 m", dropped(2.0, Quat::IDENTITY, 80.0)),
        ("wall at 5°", along_a_wall(100.0, 5.0)),
        ("wall at 15°", along_a_wall(100.0, 15.0)),
        ("bumping", two(120.0, 100.0, 0.0)[0]),
        ("bumped", two(120.0, 100.0, 0.0)[1]),
    ];
    for (what, hit) in hits {
        assert!(!hit.cut, "{what}: {hit:?}");
    }
}

/// Lying on its roof, or pressed against a wall on the gas, never adds up to a crash.
#[test]
fn a_car_at_rest_against_something_gathers_nothing() {
    let terrain = among(WALL, Vec2::new(0.0, -3.0), 0.0);
    let mut car = hatch(&terrain, Vec2::ZERO, 0.0);
    car.drivetrain.shift_to(&car.setup.engine.clone(), 1);
    car.controls.throttle = 1.0;
    let mut most = 0.0f32;
    for _ in 0..(5.0 / STEP) as usize {
        step_car(&mut car, &terrain, STEP);
        most = most.max(car.impact.gathered.length());
    }
    assert!(most < 2.5, "pressed: {most}");
    let roof = dropped(0.3, Quat::from_rotation_z(PI), 0.0);
    assert!(!roof.cut && roof.most < 5.0, "{roof:?}");
}

/// Only the car that drives into the other loses its engine; head-on both do, each by its
/// own speed.
#[test]
fn a_rammed_car_keeps_its_engine() {
    for yaw in [0.0, PI / 2.0, PI] {
        for kmh in [60.0, 100.0, 200.0] {
            let [rammer, rammed] = two(kmh, 0.0, yaw);
            assert!(rammer.cut, "{kmh} km/h, facing {yaw}: {rammer:?}");
            assert!(!rammed.cut, "{kmh} km/h, facing {yaw}: {rammed:?}");
        }
    }
    // Driving, hit from behind by one much faster.
    let [rammer, rammed] = two(130.0, 50.0, 0.0);
    assert!(rammer.cut && !rammed.cut, "{rammer:?} {rammed:?}");
    let [a, b] = two(60.0, 60.0, PI);
    assert!(a.cut && b.cut, "{a:?} {b:?}");
    let [fast, slow] = two(80.0, 20.0, PI);
    assert!(fast.cut && !slow.cut, "{fast:?} {slow:?}");
}

/// The player's game, which pushes only its own car, makes of a crash with another car
/// what the server does, which pushes both.
#[test]
fn both_sides_of_the_wire_count_alike() {
    let terrain = Terrain::flat();
    for (a, b, yaw) in [(80.0, 0.0, 0.3), (60.0, 60.0, PI), (0.0, 80.0, PI)] {
        let mut cars = [
            hatch(&terrain, Vec2::ZERO, 0.0),
            hatch(&terrain, Vec2::new(0.4, -7.0), yaw),
        ];
        cars[0].rolling(a * KMH);
        cars[1].rolling(b * KMH);
        let mut met = 0;
        for _ in 0..(1.0 / STEP) as usize {
            for car in &mut cars {
                step_car(car, &terrain, STEP);
            }
            let mut ours = cars[0].clone();
            let other = (cars[1].body.clone(), cars[1].setup.hull);
            push_off(&mut ours, [(&other.0, &other.1)], STEP, |_, _, _, _| {});
            let [a, b] = &mut cars;
            met += usize::from(collide_cars(a, b, STEP));
            assert_eq!(ours.impact.gathered, cars[0].impact.gathered);
            assert_eq!(ours.impact.cut, cars[0].impact.cut);
        }
        assert!(met > 0);
    }
}

/// Driven again from any step of the crash, also from part way through one that takes
/// several to switch the engine off, it comes out the same bit for bit.
#[test]
fn a_crash_driven_again_comes_out_the_same() {
    let mut parts = 0;
    // Into a tree at a slant, and landings hard enough, which take several steps.
    let tree = |terrain: &Terrain| {
        let mut car = hatch(terrain, Vec2::ZERO, 0.1);
        car.rolling(45.0 * KMH);
        car
    };
    let landing = |height: f32| {
        move |terrain: &Terrain| {
            let mut car = hatch(terrain, Vec2::ZERO, 0.0);
            car.body.position.y += height;
            car.rolling(80.0 * KMH);
            car
        }
    };
    let trees = || among(TREE, Vec2::new(-0.5, -8.0), 0.0);
    type Start<'a> = &'a dyn Fn(&Terrain) -> Car;
    let runs: [(&str, Terrain, Start); 3] = [
        ("tree", trees(), &tree),
        ("5 m down", Terrain::flat(), &landing(5.0)),
        ("7 m down", Terrain::flat(), &landing(7.0)),
    ];
    for (what, terrain, start) in runs {
        let mut car = start(&terrain);
        let steps = 240;
        let mut states = Vec::new();
        let (mut part, mut before) = (0, 0.0);
        for _ in 0..steps {
            states.push(crate::snapshot::save(&car));
            let gathered = car.impact.gathered.length();
            part += usize::from(gathered > 1.0 && gathered >= before && !car.impact.cut);
            before = gathered;
            step_car(&mut car, &terrain, STEP);
        }
        println!("{what}: {part} states part way, cut {}", car.impact.cut);
        if car.impact.cut {
            parts += part;
        }
        let end = crate::snapshot::save(&car);
        for (from, state) in states.iter().enumerate() {
            let mut again = hatch(&terrain, Vec2::ZERO, 0.0);
            assert!(crate::snapshot::load(&mut again, state));
            for _ in from..steps {
                step_car(&mut again, &terrain, STEP);
            }
            assert!(crate::snapshot::save(&again) == end, "from step {from}");
        }
    }
    assert!(parts > 0, "no crash took more than a step");
}

/// An engine that isn't running isn't switched off by a crash, a car held at a start or
/// with nobody at the wheel isn't touched, and one set down elsewhere is still off by the
/// crash.
#[test]
fn what_a_crash_leaves_alone() {
    let terrain = among(WALL, Vec2::new(0.0, -8.0), 0.0);
    let crash = |change: &dyn Fn(&mut Car)| {
        let mut car = [hatch(&terrain, Vec2::ZERO, 0.0)];
        car[0].rolling(60.0 * KMH);
        change(&mut car[0]);
        hits(&terrain, &mut car, 2.0);
        let [car] = car;
        car
    };
    let stalled = crash(&|car| car.drivetrain.running = false);
    assert!(!stalled.impact.cut && !stalled.drivetrain.switched_off());
    let held = crash(&|car| car.hold = 10.0);
    assert!(!held.impact.cut && held.drivetrain.running);
    let away = crash(&|car| car.impact.away = true);
    assert!(!away.impact.cut && away.drivetrain.running);
    let mut crashed = crash(&|_| {});
    assert!(crashed.impact.cut);
    crashed.place(&terrain, Vec2::new(50.0, 50.0), 0.0);
    assert!(crashed.impact.cut && !crashed.drivetrain.running);
}

/// The ignition held before, through and after the crash doesn't crank until let go; held
/// again it starts the engine, an automatic's in P or N, and the crash is forgotten.
#[test]
fn the_ignition_starts_it_again() {
    let terrain = among(WALL, Vec2::new(0.0, -8.0), 0.0);
    for trim in ["vireo.1-6", "harlow.5-0-auto"] {
        let mut car = settled(trim, &terrain, Vec2::ZERO, 0.0);
        let automatic = car.setup.engine.automatic.is_some();
        let presses = car.drivetrain.presses_to(&car.setup.engine, 1);
        let mut input = DriverInput::for_car(&car).shifting(presses);
        input.ignition_held = true;
        car.rolling(50.0 * KMH);
        let drive = |car: &mut Car, input: &DriverInput, seconds: f32| {
            for _ in 0..(seconds / STEP) as usize {
                car.drive(input, STEP);
                step_car(car, &terrain, STEP);
            }
        };
        // (Its input's own counters: the shift counts once.)
        drive(&mut car, &input, 4.0);
        assert!(car.impact.cut && !car.drivetrain.running, "{trim}");
        assert!(!car.drivetrain.cranking(), "{trim}: cranks on");
        input.ignition_held = false;
        drive(&mut car, &input, 0.1);
        if automatic {
            // In D the starter doesn't turn it.
            input.ignition_held = true;
            drive(&mut car, &input, 2.0);
            assert!(!car.drivetrain.running && car.impact.cut);
            input = input.shifting(car.drivetrain.presses_to_start(&car.setup.engine));
        }
        input.ignition_held = true;
        let mut time = 0.0;
        while !car.drivetrain.running {
            drive(&mut car, &input, 1.5 * STEP);
            time += STEP;
            assert!(time < 5.0, "{trim} doesn't start");
        }
        println!("{trim}: running after {time:.2} s on the starter");
        input.ignition_held = false;
        drive(&mut car, &input, 1.0);
        assert!(car.drivetrain.running && !car.impact.cut, "{trim}");
        // Pressed while it runs, it's the driver's own doing.
        drive(&mut car, &input.pressing(Button::Ignition, 1), 0.1);
        assert!(!car.drivetrain.running && !car.impact.cut, "{trim}");
    }
}
