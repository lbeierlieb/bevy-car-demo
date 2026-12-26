//! Hard crashes: into a house, head-on, on the roof against a wall, wedged between cars.
//! A contact must never leave the bodies with more kinetic energy than before.

use std::sync::LazyLock;

use bevy::prelude::*;

use super::{STEP, collide_cars, step_car};
use crate::car::{Car, CarSetup};
use crate::physics::collision::{MAX_SPIN, Obstacles, Upright, log};
use crate::terrain::Terrain;

/// What a crash did: the most energy one `resolve` made (J, and as a share of what the
/// bodies had), the most a step made besides (J: kinetic and height, less what the
/// contacts made), and the fastest spin (rad/s) and speed (m/s) any car had.
#[derive(Clone, Copy, Debug, Default)]
struct Crash {
    gained: f32,
    share: f32,
    besides: f32,
    spin: f32,
    speed: f32,
    caps: log::Caps,
    /// The fastest spin while a car's spin was held (rad/s).
    held: f32,
}

/// A car's kinetic energy and its height's (J).
fn energy(car: &Car) -> f32 {
    car.body.kinetic_energy() + car.body.mass * 9.81 * car.body.center_of_mass().y
}

impl Crash {
    fn watch(&mut self, cars: &[&Car], before: f32) {
        let mut made = 0.0;
        for resolved in log::take() {
            let gained = resolved.after - resolved.before;
            made += gained;
            if gained > self.gained {
                self.gained = gained;
                self.share = gained / resolved.before.max(1.0);
            }
        }
        let after: f32 = cars.iter().map(|car| energy(car)).sum();
        self.besides = self.besides.max(after - before - made);
        for car in cars {
            if car.body.wreck > 0.0 {
                self.held = self.held.max(car.body.angular_velocity.length());
            }
            self.spin = self.spin.max(car.body.angular_velocity.length());
            self.speed = self.speed.max(car.body.velocity.length());
        }
    }

    fn worst(&mut self, other: Crash) {
        if other.gained > self.gained {
            (self.gained, self.share) = (other.gained, other.share);
        }
        self.besides = self.besides.max(other.besides);
        self.spin = self.spin.max(other.spin);
        self.speed = self.speed.max(other.speed);
        self.caps.energy += other.caps.energy;
        self.caps.hard_hits += other.caps.hard_hits;
        self.caps.spin += other.caps.spin;
        self.held = self.held.max(other.held);
    }
}

fn hatch(terrain: &Terrain, x: f32, z: f32, yaw: f32) -> Car {
    Car::spawn_at(CarSetup::named("vireo.1-6"), terrain, x, z, yaw)
}

fn house(x: f32, z: f32, half: Vec2, angle: f32) -> Upright {
    Upright {
        center: Vec2::new(x, z),
        half,
        bottom: -0.5,
        top: 7.0,
        angle,
    }
}

/// `car` (and `others`, hitting each other) for `seconds`, logging.
fn run(terrain: &Terrain, cars: &mut [Car], seconds: f32) -> Crash {
    let mut crash = Crash::default();
    log::start();
    for _ in 0..(seconds / STEP) as usize {
        let before: f32 = cars.iter().map(energy).sum();
        for car in cars.iter_mut() {
            step_car(car, terrain, STEP);
        }
        for i in 0..cars.len() {
            for j in i + 1..cars.len() {
                let (a, b) = cars.split_at_mut(j);
                collide_cars(&mut a[i], &mut b[0], STEP);
            }
        }
        crash.watch(&cars.iter().collect::<Vec<_>>(), before);
    }
    crash.caps = log::caps();
    crash
}

/// Into the corner of a house at 150 km/h, a little askew.
fn into_a_house(yaw: f32, x: f32) -> Crash {
    let mut terrain = Terrain::flat();
    terrain.obstacles = Obstacles::new(vec![house(x, -20.0, Vec2::new(5.0, 4.0), 0.3)], 8.0);
    let mut car = hatch(&terrain, 0.0, 0.0, yaw);
    for _ in 0..60 {
        step_car(&mut car, &terrain, STEP);
    }
    car.rolling(150.0 / 3.6);
    run(&terrain, &mut [car], 4.0)
}

/// Head-on at a combined 250 km/h, offset sideways by `offset` (m).
fn head_on(offset: f32) -> Crash {
    let terrain = Terrain::flat();
    let mut a = hatch(&terrain, 0.0, 0.0, 0.0);
    let mut b = hatch(&terrain, offset, -30.0, std::f32::consts::PI);
    for _ in 0..60 {
        step_car(&mut a, &terrain, STEP);
        step_car(&mut b, &terrain, STEP);
    }
    a.rolling(125.0 / 3.6);
    b.rolling(125.0 / 3.6);
    run(&terrain, &mut [a, b], 4.0)
}

/// Upside down, falling and spinning against a wall.
fn roof_against_a_wall(spin: Vec3) -> Crash {
    let mut terrain = Terrain::flat();
    terrain.obstacles = Obstacles::new(vec![house(0.0, -4.0, Vec2::new(8.0, 0.3), 0.0)], 8.0);
    let mut car = hatch(&terrain, 0.0, 0.0, 0.2);
    car.body.position.y += 2.5;
    car.body.rotation = Quat::from_rotation_z(std::f32::consts::PI) * car.body.rotation;
    car.body.velocity = Vec3::new(1.0, -3.0, -12.0);
    car.body.angular_velocity = spin;
    run(&terrain, &mut [car], 4.0)
}

/// A car between two others that drive into it from both sides at `speed` (m/s), or
/// put overlapping both (`speed` 0).
fn wedged(speed: f32) -> Crash {
    let terrain = Terrain::flat();
    let gap = if speed > 0.0 { 12.0 } else { 4.0 };
    let mut cars = [
        hatch(&terrain, 0.0, gap, 0.0),
        hatch(&terrain, 0.0, 0.0, 0.3),
        hatch(&terrain, 0.3, -gap, std::f32::consts::PI),
    ];
    for _ in 0..60 {
        for car in &mut cars {
            step_car(car, &terrain, STEP);
        }
    }
    cars[0].rolling(speed);
    cars[2].rolling(speed);
    run(&terrain, &mut cars, 4.0)
}

/// A tiny random number generator, so the throws are the same every run.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn signed(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }
}

/// Cars thrown at random (turned any way, fast, spinning) at the ground beside a house.
fn thrown(throws: usize) -> Crash {
    let mut terrain = Terrain::flat();
    terrain.obstacles = Obstacles::new(vec![house(0.0, -8.0, Vec2::new(6.0, 4.0), 0.2)], 8.0);
    let mut dice = Dice(7);
    let mut crash = Crash::default();
    for _ in 0..throws {
        let mut car = hatch(&terrain, dice.signed() * 6.0, 0.0, 0.0);
        car.body.position.y += 0.3 + dice.next() * 2.0;
        let axis = Vec3::new(dice.signed(), dice.signed(), dice.signed()).normalize_or(Vec3::X);
        car.body.rotation = Quat::from_axis_angle(axis, dice.next() * 6.3);
        car.body.velocity = Vec3::new(
            dice.signed() * 10.0,
            dice.signed() * 5.0,
            -40.0 * dice.next(),
        );
        car.body.angular_velocity = Vec3::new(dice.signed(), dice.signed(), dice.signed()) * 8.0;
        crash.worst(run(&terrain, &mut [car], 3.0));
    }
    crash
}

/// After a hard hit a car's spin stays held under `MAX_SPIN` (in the air too): rammed
/// into a house, a car comes off at 15.4 rad/s, thrown at random at up to 38.
#[test]
fn after_a_hard_hit_the_spin_is_held() {
    let mut worst = *THROWN;
    for (_, crash) in &*CRASHES {
        worst.worst(*crash);
    }
    assert!(worst.caps.hard_hits > 0 && worst.caps.spin > 0, "{worst:?}");
    assert!(worst.held <= MAX_SPIN + 1e-3, "{worst:?}");
    let (name, house) = &CRASHES[0];
    assert_eq!(*name, "house, straight");
    assert!(house.spin <= MAX_SPIN + 1e-3, "{house:?}");
}

/// The safety nets never act in driving: power slides caught and spun, a drift, kerbs
/// climbed and bumped over, a jump landing on its wheels, rolling over onto the roof.
#[test]
fn caps_never_act_in_driving() {
    let catalogue = crate::catalogue::builtin();
    log::start();
    let merrow = CarSetup::of_trim(&catalogue, "merrow.r80").unwrap();
    super::handling::power_slide(merrow.clone(), true, 2);
    assert!(super::handling::power_slide(merrow, false, 2).spun());
    super::handling::drift(CarSetup::of_trim(&catalogue, "harlow.5-0").unwrap(), 30.0);
    super::kerbs::drive_at_kerb(1.5, 30f32.to_radians(), 1.5, 1, 6.0);
    super::kerbs::drive_at_kerb(2.0, 20f32.to_radians(), 30.0 / 3.6, 3, 2.5);
    super::kerbs::drive_at_kerb(2.0, 45f32.to_radians(), 50.0 / 3.6, 3, 2.5);
    let terrain = Terrain::flat();
    // Off a crest 2 m up at 90 km/h, nose down a little, onto its wheels.
    let mut car = hatch(&terrain, 0.0, 0.0, 0.0);
    car.body.position.y += 2.0;
    car.body.rotation = Quat::from_rotation_x(-0.1) * car.body.rotation;
    car.rolling(25.0);
    car.body.velocity.y = -2.0;
    for _ in 0..(3.0 / STEP) as usize {
        step_car(&mut car, &terrain, STEP);
    }
    // Rolled over slowly: tipped past its side, over its roof (and on), then one dropped
    // onto its roof.
    let mut car = hatch(&terrain, 0.0, 0.0, 0.0);
    car.body.position.y += 0.6;
    car.body.rotation = Quat::from_rotation_z(2.2) * car.body.rotation;
    car.body.angular_velocity = Vec3::new(0.0, 0.0, 3.0);
    let mut lowest = 1.0f32;
    for _ in 0..(4.0 / STEP) as usize {
        step_car(&mut car, &terrain, STEP);
        lowest = lowest.min((car.body.rotation * Vec3::Y).y);
    }
    assert!(lowest < -0.9, "didn't roll over its roof: {lowest}");
    let mut car = hatch(&terrain, 0.0, 0.0, 0.0);
    car.body.position.y += 2.0;
    car.body.rotation = Quat::from_rotation_z(std::f32::consts::PI);
    for _ in 0..(4.0 / STEP) as usize {
        step_car(&mut car, &terrain, STEP);
    }
    assert_eq!(log::caps(), log::Caps::default());
}

/// A body turned as the hatch's, tumbling freely at `spin` (rad/s, body space) for 3 s:
/// its kinetic energy before and after (J).
fn free_tumble(spin: Vec3) -> (f32, f32) {
    use crate::physics::rigid_body::RigidBody;
    let terrain = Terrain::flat();
    let car = hatch(&terrain, 0.0, 0.0, 0.0);
    let mut body = RigidBody::new(Vec3::ZERO, Quat::IDENTITY, car.body.mass, car.body.inertia);
    body.angular_velocity = spin;
    let before = body.kinetic_energy();
    for _ in 0..(3.0 / STEP) as usize {
        body.integrate(STEP);
    }
    (before, body.kinetic_energy())
}

/// The crashes, by name: driven once for the tests of what they do.
static CRASHES: LazyLock<[(&str, Crash); 8]> = LazyLock::new(|| {
    [
        ("house, straight", into_a_house(0.0, 0.0)),
        ("house, askew at its corner", into_a_house(0.1, -4.0)),
        ("head-on", head_on(0.0)),
        ("head-on, offset", head_on(1.0)),
        (
            "roof against a wall",
            roof_against_a_wall(Vec3::new(0.0, 2.0, 6.0)),
        ),
        (
            "roof, tumbling",
            roof_against_a_wall(Vec3::new(8.0, 3.0, 0.0)),
        ),
        ("wedged, driven into", wedged(25.0)),
        ("wedged, overlapping", wedged(0.0)),
    ]
});

/// The worst of 200 cars thrown, the same.
static THROWN: LazyLock<Crash> = LazyLock::new(|| thrown(200));

/// No contact leaves the bodies with more energy than they had, beyond rounding: overlaps
/// aren't pushed out as speed, and the gyroscopic term adds none.
#[test]
fn hard_crashes_make_no_energy() {
    for (name, crash) in &*CRASHES {
        assert!(
            crash.gained < 1.0 && crash.share < 1e-5,
            "{name}: {crash:?}"
        );
    }
}

#[test]
fn cars_thrown_at_a_house_make_no_energy() {
    let crash = *THROWN;
    assert!(crash.gained < 2.0 && crash.share < 1e-5, "{crash:?}");
    assert!(crash.spin < 50.0 && crash.speed < 41.0, "{crash:?}");
}

/// Prints what the hard crashes do.
#[test]
#[ignore]
fn hard_crashes_report() {
    for spin in [Vec3::new(-3.5, -3.3, -28.5), Vec3::new(1.0, 6.0, 0.5)] {
        println!("tumbling freely at {spin}: {:?}", free_tumble(spin));
    }
    for (name, crash) in CRASHES.iter().chain([&("thrown", *THROWN)]) {
        println!("{name}: {crash:?}");
    }
}
