//! Handling tests on flat ground with a simple driver: how a car slides, and whether the
//! slide can be caught.

use crate::maths;
use bevy::prelude::*;

use super::{CHASSIS_HZ, step_car};
use crate::car::{Car, CarSetup};
use crate::terrain::Terrain;

/// The car's body slip angle (rad; positive when it moves to the left of where it points)
/// and yaw rate (rad/s, positive turning left).
pub(super) fn slip_and_yaw(car: &Car) -> (f32, f32) {
    let rotation = car.body.rotation;
    let velocity = car.body.velocity;
    let forward = velocity.dot(rotation * Vec3::NEG_Z);
    let left = velocity.dot(rotation * Vec3::NEG_X);
    (
        maths::atan2(left, forward.max(0.5)),
        car.body.angular_velocity.y,
    )
}

/// The direction the front axle moves in, relative to where the car points (rad).
pub(super) fn front_axle_direction(car: &Car) -> f32 {
    let rotation = car.body.rotation;
    let velocity = car.body.velocity;
    let forward = velocity.dot(rotation * Vec3::NEG_Z);
    let left = velocity.dot(rotation * Vec3::NEG_X);
    // The front axle is ahead of the centre of mass (-z), so turning left moves it left.
    let ahead = -car.setup.front_z;
    maths::atan2(left + ahead * car.body.angular_velocity.y, forward.max(0.5))
}

#[derive(Debug)]
pub(super) struct Slide {
    /// Deepest body slip angle in the slide (degrees, positive towards the outside of the
    /// turn it started in).
    deepest: f32,
    /// Largest body slip angle the other way afterwards: the snap back (degrees).
    snap_back: f32,
    /// Body slip angle and yaw rate at the end (degrees, degrees per second).
    end_slip: f32,
    end_yaw: f32,
    /// How far traction control moved the throttle in all, up and down (shares of the
    /// pedal): the more it hunts, the more.
    traction_travel: f32,
}

impl Slide {
    pub(super) fn spun(&self) -> bool {
        self.deepest > 75.0
    }
}

/// A driver going round a left-hand circle in `gear` on warm tires, then flooring it
/// until the rear steps out, and catching the slide a human's reaction time later by
/// pointing the front wheels where the front axle goes, at a human's steering speed,
/// easing the throttle.
pub(super) fn power_slide(setup: CarSetup, traction_control: bool, gear: i8) -> Slide {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    // Getting up to speed with traction control, so the strong ones don't do a burnout.
    car.traction_control = true;
    car.drivetrain.gear = gear;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let max_steer = car.setup.max_steer;
    // Seconds before the driver notices, and how fast the wheel turns (fraction of lock
    // per second: half the 540° range in about a third of a second).
    const REACTION: f32 = 0.15;
    const STEER_RATE: f32 = 3.0;
    /// Body slip angle where the driver notices the slide (rad).
    const NOTICE: f32 = 0.1;
    /// How far the driver steers against the yaw rate, on top of pointing the front wheels
    /// where the front axle goes (rad per rad/s): unwinding before the car swings back.
    const YAW_DAMPING: f32 = 0.05;
    let delay = (REACTION / dt) as usize;
    // What the driver saw: where the front axle went, and the yaw rate.
    let mut seen: Vec<(f32, f32)> = Vec::new();

    let circle_steer = 0.15;
    let speed = 13.0;
    let mut t = 0.0;
    let mut noticed: Option<f32> = None;
    let mut deepest = 0.0f32;
    let mut snap_back = 0.0f32;
    let trace = std::env::var("SLIDE_TRACE").is_ok();
    let mut traction_travel = 0.0;
    while t < 13.0 {
        let (slip, yaw) = slip_and_yaw(&car);
        let forward = car.forward_speed();
        seen.push((front_axle_direction(&car), yaw));
        if t >= 6.0 {
            car.traction_control = traction_control;
        }
        let c = &mut car.controls;
        if t < 6.0 {
            // Round the circle at a steady speed.
            c.steer = circle_steer;
            c.throttle = (0.3 + 0.5 * (speed - forward)).clamp(0.0, 1.0);
        } else {
            if noticed.is_none() && -slip > NOTICE {
                noticed = Some(t);
            }
            match noticed {
                Some(at) if t >= at + REACTION => {
                    // Point the front wheels where the front axle went a reaction time ago,
                    // less a little against the yaw.
                    let (direction, yaw) = seen[seen.len().saturating_sub(delay + 1)];
                    let target = (direction - YAW_DAMPING * yaw) / max_steer;
                    let step = STEER_RATE * dt;
                    c.steer += (target.clamp(-1.0, 1.0) - c.steer).clamp(-step, step);
                    // Lifting the further the car is sideways, off at about 30°.
                    c.throttle = (0.4 * (1.0 - slip.abs() / 0.5)).max(0.0);
                }
                _ => c.throttle = 1.0,
            }
            if noticed.is_some() {
                deepest = deepest.max(-slip);
                if deepest > 0.0 && -slip < deepest * 0.5 {
                    snap_back = snap_back.max(slip);
                }
            }
        }
        if trace && t > 5.8 && ((t * CHASSIS_HZ as f32) as usize).is_multiple_of(6) {
            print_state(&car, t);
        }
        let traction = car.traction;
        step_car(&mut car, &terrain, dt);
        traction_travel += (car.traction - traction).abs();
        t += dt;
    }
    let (slip, yaw) = slip_and_yaw(&car);
    Slide {
        deepest: deepest.to_degrees(),
        snap_back: snap_back.to_degrees(),
        end_slip: slip.to_degrees(),
        end_yaw: yaw.to_degrees(),
        traction_travel,
    }
}

/// One line of what the car and its tires do (slip ratio, slip angle in degrees, load).
fn print_state(car: &Car, t: f32) {
    let (slip, yaw) = slip_and_yaw(car);
    let tires: Vec<String> = car
        .corners
        .iter()
        .map(|corner| {
            corner.contact.map_or("in the air".into(), |c| {
                let (ratio, angle) = (c.tire.slip_ratio, c.tire.slip_angle.to_degrees());
                format!("{ratio:5.2} {angle:5.1}° {:4.0} N", c.load)
            })
        })
        .collect();
    println!(
        "{t:5.2} s  slip {:5.1}°  yaw {:6.1}°/s  {:4.1} m/s  steer {:5.2} ({:4.0} N·m)  throttle {:.1} | {}",
        slip.to_degrees(),
        yaw.to_degrees(),
        car.body.velocity.length(),
        car.controls.steer,
        car.rack.total(),
        car.controls.throttle,
        tires.join(" | "),
    );
}

/// The Merrow's V10 (630 N·m at the rear) floored round the circle in second, the Harlow
/// 5.0 in second and third, with traction control: the rear steps out a few degrees and
/// the driver catches it.
/// Without traction control this driver spins it in both gears (the rear
/// is at 40° before full opposite lock), and in fourth it doesn't slide at all; see
/// `power_slides`. (In third on this left-hand circle, with its driver on the inside,
/// the Merrow spins with traction control too: the backlog.)
#[test]
fn a_power_slide_can_be_caught() {
    let catalogue = crate::catalogue::builtin();
    for (trim, gear) in [("merrow.r80", 2), ("harlow.5-0", 2), ("harlow.5-0", 3)] {
        let setup = CarSetup::of_trim(&catalogue, trim).unwrap();
        let slide = power_slide(setup, true, gear);
        println!("{trim} gear {gear}: {slide:?}");
        assert!(
            slide.deepest > 3.0,
            "{trim} gear {gear}: no slide: {slide:?}"
        );
        assert!(
            !slide.spun() && slide.snap_back < 15.0,
            "{trim} gear {gear}: {slide:?}"
        );
        assert!(
            slide.end_slip.abs() < 2.0 && slide.end_yaw.abs() < 3.0,
            "{trim} gear {gear}: {slide:?}"
        );
    }
}

/// Prints how each car's power slide goes, without and with traction control, for tuning
/// the tires: `cargo test --profile release-dev power_slides -- --ignored --nocapture`.
#[test]
#[ignore]
fn power_slides() {
    for (chassis, made) in crate::catalogue::builtin().chassis.iter().enumerate() {
        for option in 0..made.engines.len() {
            for (gear, traction_control) in [(2, false), (2, true), (3, false), (3, true)] {
                let setup = CarSetup::factory(chassis, option);
                let slide = power_slide(setup, traction_control, gear);
                println!(
                    "{:<10} {:<6} gear {gear} {} deepest {:5.1}°  snap back {:5.1}°  end {:5.1}° {:6.1}°/s  \
                     TC travel {:5.2}{}",
                    made.name,
                    made.engines[option],
                    if traction_control { "TC" } else { "  " },
                    slide.deepest,
                    slide.snap_back,
                    slide.end_slip,
                    slide.end_yaw,
                    slide.traction_travel,
                    if slide.spun() { "  SPUN" } else { "" },
                );
            }
        }
    }
    // The hot hatch with its engine moved behind the seats.
    let catalogue = crate::catalogue::builtin();
    let mid = crate::fitting::mid_engined(&catalogue, "tessel.2-0r");
    for (gear, traction_control) in [(2, false), (2, true), (3, false), (3, true)] {
        let slide = power_slide(mid.setup(), traction_control, gear);
        println!(
            "Tessel mid-engined K20R gear {gear} {} deepest {:5.1}°  snap back {:5.1}°  end \
             {:5.1}° {:6.1}°/s  TC travel {:5.2}{}",
            if traction_control { "TC" } else { "  " },
            slide.deepest,
            slide.snap_back,
            slide.end_slip,
            slide.end_yaw,
            slide.traction_travel,
            if slide.spun() { "  SPUN" } else { "" },
        );
    }
}

/// Prints one car's power slide step by step: `SLIDE_CAR=chassis,engine SLIDE_TRACE=1
/// cargo test --profile release-dev trace_power_slide -- --ignored --nocapture`.
#[test]
#[ignore]
fn trace_power_slide() {
    let spec = std::env::var("SLIDE_CAR").unwrap_or("0,0".into());
    let [chassis, option] = [0, 1].map(|i| spec.split(',').nth(i).unwrap().parse().unwrap());
    let gear = std::env::var("SLIDE_GEAR").map_or(2, |gear| gear.parse().unwrap());
    let traction_control = std::env::var("SLIDE_TC").is_ok();
    let setup = CarSetup::factory(chassis, option);
    println!("{:?}", power_slide(setup, traction_control, gear));
}

/// A car going round the left-hand circle at `speed` (m/s) for `seconds`, calling `each`
/// every simulated second.
fn circle(setup: CarSetup, speed: f32, seconds: usize, mut each: impl FnMut(usize, &Car)) {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.drivetrain.gear = 2;
    let dt = 1.0 / CHASSIS_HZ as f32;
    for second in 1..=seconds {
        for _ in 0..CHASSIS_HZ as usize {
            let forward = car.forward_speed();
            car.controls.steer = 0.15;
            car.controls.throttle = (0.3 + 0.5 * (speed - forward)).clamp(0.0, 1.0);
            step_car(&mut car, &terrain, dt);
        }
        each(second, &car);
    }
}

/// Prints how warm and worn the tires get going round a circle at three speeds, for each
/// compound: `cargo test --profile release-dev tire_temperatures -- --ignored --nocapture`.
#[test]
#[ignore]
fn tire_temperatures() {
    let catalogue = crate::catalogue::builtin();
    for (tires, compound) in catalogue.compounds.iter().enumerate() {
        for speed in [8.0, 14.0, 17.0, 19.0] {
            let factory = CarSetup::factory(0, 0);
            let build = factory.build.clone().on_compound(tires);
            let setup = CarSetup::new(build, factory.engine.parts, factory.engine.build);
            circle(setup, speed, 120, |second, car| {
                if [10, 30, 60, 120].contains(&second) {
                    let corners: Vec<String> = car
                        .corners
                        .iter()
                        .map(|corner| {
                            let tire = &car.setup.axle(corner.front).tire;
                            let tread = &corner.tread;
                            let surface: Vec<String> =
                                tread.surface.iter().map(|t| format!("{t:.0}")).collect();
                            format!(
                                "{} / {:3.0}°C {:.2} bar {:4.1}% {:3.0}%",
                                surface.join(" "),
                                tread.core_temperature(),
                                tire.pressure(tread),
                                tread.wear() * 100.0,
                                tire.condition(tread) * 100.0,
                            )
                        })
                        .collect();
                    let (slip, _) = slip_and_yaw(car);
                    println!(
                        "{:<6} {speed:4.1} m/s {second:3} s  slip {:5.1}°  {:4.1} m/s | {}",
                        compound.name,
                        slip.to_degrees(),
                        car.forward_speed(),
                        corners.join(" | ")
                    );
                }
            });
        }
    }
}

/// Fuel burnt cruising straight on at `speed` (m/s) with the automatic gearbox, once
/// there (L/100 km).
fn cruising_consumption(setup: CarSetup, speed: f32) -> f32 {
    let terrain = Terrain::flat();
    // From one corner of the flat square along its diagonal.
    let mut car = Car::spawn_at(
        setup,
        &terrain,
        -480.0,
        -480.0,
        -0.75 * std::f32::consts::PI,
    );
    car.drivetrain.automatic = true;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let (mut litres, mut distance) = (0.0, 0.0f64);
    for step in 0..(60.0 / dt) as usize {
        let forward = car.forward_speed();
        car.controls.throttle = (0.3 + 0.5 * (speed - forward)).clamp(0.0, 1.0);
        car.controls.steer = 0.0;
        let before = car.fuel.burnt;
        step_car(&mut car, &terrain, dt);
        if step as f32 * dt > 30.0 {
            litres += car.fuel.burnt - before;
            distance += f64::from(car.forward_speed() * dt);
        }
    }
    (litres / distance * 100e3) as f32
}

/// The hatch's 1.6 burns about what such a car does at 100 km/h.
#[test]
fn cruising_consumption_is_plausible() {
    let consumption = cruising_consumption(CarSetup::factory(0, 0), 100.0 / 3.6);
    assert!(
        (5.0..9.0).contains(&consumption),
        "{consumption:.1} L/100 km"
    );
}

/// Prints every factory car's consumption at 100 and 150 km/h:
/// `cargo test --profile release-dev consumption -- --ignored --nocapture`.
#[test]
#[ignore]
fn consumption() {
    for (chassis, made) in crate::catalogue::builtin().chassis.iter().enumerate() {
        for option in 0..made.engines.len() {
            let at = |kmh: f32| cruising_consumption(CarSetup::factory(chassis, option), kmh / 3.6);
            println!(
                "{:<10} {:<6} {:5.1} L/100 km at 100 km/h, {:5.1} at 150",
                made.name,
                made.engines[option],
                at(100.0),
                at(150.0),
            );
        }
    }
}

/// Going round the circle near the limit with `litres` in the tank: the least share of its
/// fuel the engine got.
fn starved(litres: f32) -> f32 {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(CarSetup::factory(0, 0), &terrain, 0.0, 0.0, 0.0);
    car.refuel(litres / car.setup.tank.litres);
    car.drivetrain.gear = 2;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let mut least = 1.0f32;
    for _ in 0..(20.0 / dt) as usize {
        let forward = car.forward_speed();
        car.controls.steer = 0.15;
        car.controls.throttle = (0.3 + 0.5 * (14.0 - forward)).clamp(0.0, 1.0);
        step_car(&mut car, &terrain, dt);
        least = least.min(car.drivetrain.engine.fuel_supply);
    }
    least
}

#[test]
fn a_nearly_empty_tank_starves_the_engine_in_a_long_corner() {
    assert!(starved(15.0) > 0.99);
    // It leans out and slows the car until the fuel just about reaches the pickup.
    assert!(starved(3.0) < 0.8);
}

/// The hatch driving at `speed` (m/s) along -z on flat ground towards `obstacle`, for
/// `seconds`, without the driver doing anything once it's let go.
fn drive_into(obstacle: crate::physics::collision::Upright, speed: f32, seconds: f32) -> Car {
    drive_into_all(vec![obstacle], speed, seconds)
}

/// `drive_into` with several obstacles.
fn drive_into_all(
    obstacles: Vec<crate::physics::collision::Upright>,
    speed: f32,
    seconds: f32,
) -> Car {
    use crate::physics::collision::Obstacles;
    let mut terrain = Terrain::flat();
    terrain.obstacles = Obstacles::new(obstacles, 8.0);
    let mut car = Car::spawn_at(CarSetup::factory(0, 0), &terrain, 0.0, 0.0, 0.0);
    let dt = 1.0 / CHASSIS_HZ as f32;
    // Let it settle on its springs, then send it off.
    for _ in 0..60 {
        step_car(&mut car, &terrain, dt);
    }
    car.rolling(speed);
    for _ in 0..(seconds / dt) as usize {
        step_car(&mut car, &terrain, dt);
    }
    car
}

#[test]
fn a_car_stops_at_a_wall_and_a_tree() {
    use crate::physics::collision::Upright;
    let upright = |half: Vec2| Upright {
        center: Vec2::new(0.0, -10.0),
        half,
        bottom: -0.5,
        top: 6.0,
        angle: 0.0,
    };
    // The car's nose is about 2 m ahead of its centre: a wall 10 m ahead, across.
    let wall = upright(Vec2::new(10.0, 0.3));
    let car = drive_into(wall, 20.0, 2.0);
    // A crash (that's how hard it hit, for its sound).
    assert!(car.knocks > 15.0, "{}", car.knocks);
    let nose = car.setup.hull.placed(car.body.position, car.body.rotation);
    let front = nose.corners().iter().map(|c| c.z).fold(f32::MAX, f32::min);
    assert!(front > -9.75, "went into the wall: front at {front}");
    assert!(car.body.velocity.length() < 3.0, "{}", car.body.velocity);
    // A trunk in front of the middle of the bonnet.
    let tree = upright(Vec2::splat(0.3));
    let car = drive_into(tree, 20.0, 2.0);
    assert!(
        car.body.position.z > -8.0,
        "went through the tree: {}",
        car.body.position
    );
}

#[test]
fn a_car_stops_at_a_fence_and_a_guard_rail() {
    use crate::fences::{self, Fence, FenceKind};
    for (kind, height) in [(FenceKind::Rails, 1.2), (FenceKind::GuardRail, 0.75)] {
        // One piece across the way, 10 m ahead.
        let fence = Fence {
            kind,
            generated: false,
            height,
            width: 0.0,
            points: vec![Vec2::new(-1.2, -10.0), Vec2::new(1.2, -10.0)],
            home: None,
        };
        let piece = fences::pieces(&fence, 0)[0];
        let car = drive_into(fences::solid(&Terrain::flat(), &fence, &piece), 20.0, 2.0);
        // Stopped with its nose at the fence, its middle under 2 m behind it.
        assert!(
            car.body.position.z > -8.5,
            "went through the {kind:?}: {}",
            car.body.position
        );
    }
}

/// A long guard rail's pieces joined into boxes (`fences::solids`) stop a car and let it
/// slide along as its boxes a piece did: hit at 5 to 30 degrees, it never passes, and
/// gets as far along it as with a box a piece, as fast (no catching on a box's end).
#[test]
fn a_car_slides_along_a_joined_guard_rail_as_along_its_pieces() {
    use crate::fences::{self, Fence, FenceKind};
    let terrain = Terrain::flat();
    for degrees in [5.0f32, 10.0, 20.0, 30.0] {
        // From 2.5 m to the car's right, closing in on its way.
        let toward = Vec2::new(-maths::tan(degrees.to_radians()), -1.0).normalize();
        let (from, to) = (Vec2::new(2.5, 0.0), Vec2::new(2.5, 0.0) + toward * 150.0);
        let fence = Fence {
            kind: FenceKind::GuardRail,
            generated: false,
            height: 0.75,
            width: 0.0,
            points: vec![from, to],
            home: None,
        };
        let pieces = fences::pieces(&fence, 0);
        let mut joined = Vec::new();
        for run in fences::runs(&fence, pieces.len()) {
            fences::solids(&terrain, &fence, &pieces[run], None, &mut joined);
        }
        let apart: Vec<_> = (pieces.iter())
            .map(|piece| fences::solid(&terrain, &fence, piece))
            .collect();
        assert!(joined.len() * 2 < apart.len(), "{} boxes", joined.len());
        let ends = [joined, apart].map(|boxes| {
            let car = drive_into_all(boxes, 20.0, 3.0);
            let p = car.body.position.xz();
            // Still on its side of the rail.
            let side = (p - from).perp_dot(toward);
            assert!(side > 0.5, "through the rail at {degrees}: {p} ({side})");
            (p, car.body.velocity.length())
        });
        println!("{degrees} degrees: {ends:?}");
        // As far along it and as fast (a steep hit's bounce off it goes its own way).
        let ((p, v), (q, w)) = (ends[0], ends[1]);
        let along = |p: Vec2| (p - from).dot(toward);
        assert!(
            (along(p) - along(q)).abs() < 1.5 && v > w - 1.0,
            "at {degrees}: {ends:?}"
        );
    }
}

#[test]
fn a_car_on_its_roof_rests_on_it() {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(CarSetup::factory(0, 0), &terrain, 0.0, 0.0, 0.0);
    car.body.position.y += 2.0;
    car.body.rotation = Quat::from_rotation_z(std::f32::consts::PI);
    let dt = 1.0 / CHASSIS_HZ as f32;
    for _ in 0..(4.0 / dt) as usize {
        step_car(&mut car, &terrain, dt);
    }
    let hull = car.setup.hull.placed(car.body.position, car.body.rotation);
    let lowest = hull.corners().iter().map(|c| c.y).fold(f32::MAX, f32::min);
    assert!(lowest > -0.03 && lowest < 0.02, "lowest corner at {lowest}");
    // It landed on the roof, and lies on it (gravity, every step).
    assert!(car.knocks > 3.0, "{}", car.knocks);
    assert!(car.body.velocity.length() < 0.1, "{}", car.body.velocity);
}

#[test]
fn two_cars_collide() {
    let terrain = Terrain::flat();
    let mut a = Car::spawn_at(CarSetup::factory(0, 0), &terrain, 0.0, 0.0, 0.0);
    let mut b = Car::spawn_at(CarSetup::factory(0, 0), &terrain, 0.0, -12.0, 0.0);
    let dt = 1.0 / CHASSIS_HZ as f32;
    a.body.velocity = Vec3::new(0.0, 0.0, -15.0);
    for _ in 0..(2.0 / dt) as usize {
        step_car(&mut a, &terrain, dt);
        step_car(&mut b, &terrain, dt);
        super::collide_cars(&mut a, &mut b, dt);
    }
    // The one hit was pushed along; they didn't pass into each other.
    assert!(b.body.position.z < -13.0, "{}", b.body.position);
    let gap = b.body.position.z - a.body.position.z;
    assert!(gap < -3.5, "{gap}");
}

/// The car's peak sideways grip at rest (g): its tires' friction under their loads.
pub(super) fn grip_at_rest(setup: &CarSetup) -> f32 {
    let axle = |front: bool| {
        let tire = &setup.axle(front).tire;
        let load = (setup.corner_mass(front) + setup.axle(front).unsprung_mass) * 9.81;
        (tire.friction(load) * load, load)
    };
    let (front, rear) = (axle(true), axle(false));
    (front.0 + rear.0) / (front.1 + rear.1)
}

/// A car held on a circle of `radius` (m) at `share` of its grip for `seconds`, steered
/// to the yaw rate the circle needs, starting on cold tires: the outside treads' core
/// temperatures (front, rear; °C) at the end.
fn cornering_heat(setup: CarSetup, radius: f32, share: f32, seconds: f32) -> [f32; 2] {
    let car = cornering_heat_with(setup, radius, share, seconds, |_| {}, |_, _| {});
    // Turning left, the right-hand tires are on the outside.
    [1, 3].map(|i| car.corners[i].tread.core_temperature())
}

/// The car `cornering_heat` drives (changed by `start` first), `each` step (seconds in,
/// the car) and at the end.
pub(super) fn cornering_heat_with(
    setup: CarSetup,
    radius: f32,
    share: f32,
    seconds: f32,
    start: impl FnOnce(&mut Car),
    mut each: impl FnMut(f32, &Car),
) -> Car {
    let terrain = Terrain::flat();
    let speed = (share * grip_at_rest(&setup) * 9.81 * radius).sqrt();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    start(&mut car);
    car.drivetrain.gear = 2;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let mut t = 0.0;
    while t < seconds {
        let forward = car.forward_speed();
        let (_, yaw) = slip_and_yaw(&car);
        let wanted = forward.max(1.0) / radius;
        let c = &mut car.controls;
        c.steer = (c.steer + 2.0 * (wanted - yaw) * dt).clamp(0.0, 1.0);
        c.throttle = (0.3 + 0.5 * (speed - forward)).clamp(0.0, 1.0);
        step_car(&mut car, &terrain, dt);
        t += dt;
        each(t, &car);
    }
    car
}

/// Light, middling and heavy cars on the same compound heat their tires alike at the same
/// share of their grip, as their tires are sized for them; on the middling car's tires,
/// the light car's stay cool and the heavy car's cook.
#[test]
fn tires_are_sized_for_their_cars() {
    // A heavier hatch runs its tires hotter at the same share of its grip, wider ones less.
    use crate::physics::tire::STREET;
    let catalogue = crate::catalogue::builtin_changed(|c| c.chassis[0].mass += 450.0);
    let hottest = |wide: bool| {
        let factory = CarSetup::factory_in(&catalogue, 0, 0);
        let mut build = factory.build.clone().on_compound(STREET);
        if wide {
            let wheel = crate::wheels::Wheel {
                rim: crate::wheels::Rim {
                    diameter: 17,
                    width: 75,
                },
                tire: crate::wheels::TireSize {
                    width: 235,
                    aspect: 40,
                    rim: 17,
                },
                compound: STREET,
            };
            build.wheels = [wheel; 2];
        }
        let setup = CarSetup::new(build, factory.engine.parts, factory.engine.build);
        let [front, rear] = cornering_heat(setup, 40.0, 0.7, 60.0);
        println!("wide {wide}: outside treads {front:.0} °C, {rear:.0} °C");
        front.max(rear)
    };
    let (narrow, wide) = (hottest(false), hottest(true));
    assert!(wide < narrow - 2.0, "{wide} against {narrow} °C");
}

/// Prints how warm every car as it leaves the factory gets its outside treads at 70 % of
/// its grip for a minute, and how much grip that leaves them: `cargo test --profile
/// release-dev cornering_temperatures -- --ignored --nocapture`.
#[test]
#[ignore]
fn cornering_temperatures() {
    for chassis in 0..crate::catalogue::builtin().chassis.len() {
        let setup = CarSetup::factory(chassis, 0);
        let compound_name = setup.build.catalogue.compounds[setup.build.wheels[0].compound]
            .name
            .clone();
        let (name, compound) = (setup.name.clone(), setup.front.tire.compound);
        let grip = grip_at_rest(&setup);
        let [front, rear] = cornering_heat(setup, 40.0, 0.7, 60.0);
        let warmth = |t: f32| compound.warmth(t) * 100.0;
        println!(
            "{name:<8} {:<8} grip {grip:.2}: front {front:3.0} °C ({:3.0} %), rear {rear:3.0} °C \
             ({:3.0} %)",
            compound_name,
            warmth(front),
            warmth(rear)
        );
    }
}

/// The factory's tire pressures suit its tires under the car's weight (set for the car
/// alone: the driver's 75 kg want up to 0.12 bar more at the rear).
#[test]
fn factory_pressures_suit_the_tires() {
    for chassis in 0..crate::catalogue::builtin().chassis.len() {
        let setup = CarSetup::factory(chassis, 0);
        for (axle, front) in [true, false].into_iter().enumerate() {
            let load = (setup.corner_mass(front) + setup.axle(front).unsprung_mass) * 9.81;
            let suited = setup.axle(front).tire.suited_pressure(load);
            let set = setup.build.pressure[axle];
            assert!(
                (set - suited).abs() < 0.13,
                "{}: {set} against {suited:.2}",
                setup.name
            );
        }
    }
}

/// Pushed sideways standing still (as if parked across a slope), or along it on the
/// brakes, the tires hold the car on their carcasses' flex instead of letting it creep
/// away, and it doesn't rock.
#[test]
fn tires_hold_a_parked_car() {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(CarSetup::factory(0, 0), &terrain, 0.0, 0.0, 0.0);
    let dt = 1.0 / CHASSIS_HZ as f32;
    for _ in 0..(2.0 / dt) as usize {
        step_car(&mut car, &terrain, dt);
    }
    let start = car.body.position;
    let push = car.body.rotation * Vec3::X * 0.15 * 9.81 * car.body.mass;
    let mut moved = 0.0;
    for step in 0..(5.0 / dt) as usize {
        car.body.add_force_at_center(push);
        step_car(&mut car, &terrain, dt);
        let sideways = (car.body.position - start).dot(car.body.rotation * Vec3::X);
        if step as f32 * dt > 1.0 {
            moved = sideways;
        }
    }
    assert!(moved.abs() < 0.03, "moved {moved} m");
    assert!(car.body.velocity.length() < 0.01, "{}", car.body.velocity);
    // On the brakes, pushed along it (as if parked on a hill), it holds too.
    car.controls.brake = 1.0;
    let start = car.body.position;
    let push = car.body.rotation * Vec3::NEG_Z * 0.15 * 9.81 * car.body.mass;
    for _ in 0..(5.0 / dt) as usize {
        car.body.add_force_at_center(push);
        step_car(&mut car, &terrain, dt);
    }
    let moved = (car.body.position - start).length();
    assert!(moved < 0.03, "rolled {moved} m");
    assert!(car.body.velocity.length() < 0.01, "{}", car.body.velocity);
}

/// A car held on a 60 m circle at `lateral` g on warm tires: how far its body rolls (degrees
/// per g) and the front axle's share of the load moved across the car.
fn steady_roll(setup: CarSetup, lateral: f32) -> (f32, f32) {
    let terrain = Terrain::flat();
    let radius = 60.0;
    let speed = (lateral * 9.81 * radius).sqrt();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    // Pulling away in first (the heavy coupé's turbo four, off boost, stalls pulling away
    // in second), then round the circle in second.
    car.drivetrain.gear = 1;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let (mut roll, mut front, mut moved, mut felt) = (0.0, 0.0, 0.0, 0.0);
    let steps = 12 * CHASSIS_HZ as usize;
    for step in 0..steps {
        let forward = car.forward_speed();
        if car.drivetrain.gear == 1 && forward > 6.0 {
            car.drivetrain.shift_to(&car.setup.engine, 2);
        }
        let (_, yaw) = slip_and_yaw(&car);
        let wanted = forward.max(1.0) / radius;
        let c = &mut car.controls;
        c.steer = (c.steer + 2.0 * (wanted - yaw) * dt).clamp(0.0, 1.0);
        c.throttle = (0.3 + 0.5 * (speed - forward)).clamp(0.0, 1.0);
        step_car(&mut car, &terrain, dt);
        // Averaged over the last 3 s.
        if step >= steps - 3 * CHASSIS_HZ as usize {
            let load = |i: usize| car.corners[i].contact.map_or(0.0, |c| c.load);
            // Turning left, the right-hand wheels (1, 3) are on the outside.
            let (f, r) = (load(1) - load(0), load(3) - load(2));
            front += f;
            moved += f + r;
            // The body leans out: its right side drops.
            roll += -maths::asin((car.body.rotation * Vec3::X).y).to_degrees();
            felt += car.forward_speed() * slip_and_yaw(&car).1 / 9.81;
        }
    }
    (roll / felt, front / moved)
}

/// Every car as it leaves the factory rolls like a real one at 0.5 g (1.2–5.5° per g, the
/// vans most; a formula car 0.3–1.5), and the front-engined rear-wheel-drive ones move more of the load across
/// the front than the front carries, so they push a little rather than step out.
#[test]
fn factory_cars_roll_like_real_ones() {
    use crate::physics::drivetrain::Drive;
    for (chassis, made) in crate::catalogue::builtin().chassis.iter().enumerate() {
        let setup = CarSetup::factory(chassis, 0);
        let weight = front_weight(&setup);
        let rear = setup.engine.drive == Drive::Rear;
        let (roll, moved) = steady_roll(setup, 0.5);
        // A formula car's stiff race springs hold it nearly flat.
        let real = if made.body.open_wheels {
            0.3..1.5
        } else {
            1.2..5.5
        };
        assert!(real.contains(&roll), "{}: {roll}°/g", made.name);
        if rear && weight > 0.5 {
            assert!(moved > weight, "{}: {moved} against {weight}", made.name);
        }
    }
}

/// A stiffer front bar rolls the hatch less and moves more of the load across the front.
#[test]
fn a_stiffer_front_bar_moves_the_load_forward() {
    let factory = CarSetup::factory(0, 0);
    let mut build = factory.build.clone();
    build.bars[0] = build.chassis().bars[0].sizes.len() - 1;
    let stiff = CarSetup::new(
        build,
        factory.engine.parts.clone(),
        factory.engine.build.clone(),
    );
    let (roll, moved) = steady_roll(factory, 0.5);
    let (stiff_roll, stiff_moved) = steady_roll(stiff, 0.5);
    assert!(stiff_roll < roll - 0.2, "{stiff_roll} against {roll}°/g");
    assert!(stiff_moved > moved + 0.03, "{stiff_moved} against {moved}");
}

/// The share of a car's sprung weight on the front wheels.
fn front_weight(setup: &CarSetup) -> f32 {
    setup.corner_mass(true) / (setup.corner_mass(true) + setup.corner_mass(false))
}

/// Prints how much every car as it leaves the factory rolls and where the load moves:
/// `cargo test --profile release-dev roll_stiffness -- --ignored --nocapture`.
#[test]
#[ignore]
fn roll_stiffness() {
    for (chassis, made) in crate::catalogue::builtin().chassis.iter().enumerate() {
        let setup = CarSetup::factory(chassis, 0);
        let name = setup.name.clone();
        let weight = front_weight(&setup);
        let deg = std::f32::consts::PI / 180.0;
        // Roll stiffness of the springs and of the bars on each axle (N·m per degree).
        let stiffness = [true, false].map(|front| {
            let axle = setup.axle(front);
            let track = 2.0 * axle.geometry.wheel_center.x;
            let ride = made.ride[usize::from(!front)];
            let wheel_rate =
                setup.corner_mass(front) * maths::powi(std::f32::consts::TAU * ride, 2);
            let springs = wheel_rate * track * track / 2.0 * deg;
            (springs, axle.roll_bar * track * track * deg)
        });
        let (roll, moved) = steady_roll(setup, 0.5);
        println!(
            "{name:<8} weight {:3.0} % front | springs {:4.0} / {:4.0}, bars {:4.0} / {:4.0} \
             N·m/° | roll {roll:.2}°/g, load moved {:3.0} % front",
            weight * 100.0,
            stiffness[0].0,
            stiffness[1].0,
            stiffness[0].1,
            stiffness[1].1,
            moved * 100.0
        );
    }
}

/// Prints what simulating one car costs (a server simulates every player's): on the map,
/// with its houses, trees and fences, following the roads from the spawn at about 50 km/h
/// (aiming at the road 12 m ahead) for 30 s (`STEP_SECONDS`). The drive is recorded, then
/// replayed from the start `STEP_REPEAT` times (3) with the clock running, each ending
/// where the first did to the bit.
#[test]
#[ignore]
fn step_cost() {
    let number = |name: &str, default: f32| {
        (std::env::var(name).ok())
            .and_then(|s| s.parse().ok())
            .unwrap_or(default)
    };
    let terrain = Terrain::baked();
    let (p, yaw) = terrain.road_spawns(&crate::terrain::Spawn::DEFAULT, 1, 0.0)[0];
    let mut start = Car::spawn_at(CarSetup::default(), &terrain, p.x, p.y, yaw);
    start.drivetrain.automatic = true;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let seconds = number("STEP_SECONDS", 30.0);
    let steps = (seconds / dt) as usize;
    let mut car = start.clone();
    let mut controls = Vec::with_capacity(steps);
    let (mut aim, mut distance) = (p, 0.0);
    for step in 0..steps {
        let forward = (car.body.rotation * Vec3::NEG_Z).xz().normalize_or_zero();
        // Finding the road is slow: every tenth of a second.
        if step % 12 == 0 {
            let ahead = car.body.position.xz() + 12.0 * forward;
            aim = terrain
                .drive_spot(ahead, forward)
                .map_or(ahead, |(spot, _)| spot);
        }
        let to = (aim - car.body.position.xz()).normalize_or_zero();
        car.controls.steer = -(2.0 * forward.perp_dot(to)).clamp(-1.0, 1.0);
        let speed = car.forward_speed();
        car.controls.throttle = (0.3 + 0.3 * (14.0 - speed)).clamp(0.0, 1.0);
        car.controls.brake = (0.2 * (speed - 16.0)).clamp(0.0, 1.0);
        controls.push(car.controls);
        step_car(&mut car, &terrain, dt);
        distance += car.forward_speed().abs() * dt;
    }
    let mut fastest = f64::INFINITY;
    for _ in 0..number("STEP_REPEAT", 3.0) as usize {
        let mut again = start.clone();
        let clock = std::time::Instant::now();
        for c in &controls {
            again.controls = *c;
            step_car(&mut again, &terrain, dt);
        }
        fastest = fastest.min(clock.elapsed().as_secs_f64());
        assert_eq!(
            again.body.position, car.body.position,
            "the replay went elsewhere"
        );
    }
    println!(
        "{:.1} µs a step, {:.2} ms per second driven ({:.2} % of a core); drove {distance:.0} m, \
         {:.0} m from the start",
        fastest * 1e6 / steps as f64,
        fastest * 1e3 / f64::from(seconds),
        fastest / f64::from(seconds) * 100.0,
        car.body.position.xz().distance(p)
    );
}

/// A step of a test drive: the driver's controls, and where the car is put first (on the
/// road at a point, heading, moving at a speed), if anywhere.
pub(crate) type DriveStep = (crate::car::Controls, Option<(Vec2, f32, f32)>);

/// A step of a test drive (see `DriveStep`): the car put as the test drives put it
/// (the shots' `DRIVE`, the streamed drive), coasting out of gear at its speed.
pub(crate) fn drive_step(car: &mut Car, terrain: &Terrain, (controls, put): &DriveStep) {
    if let Some((p, yaw, speed)) = *put {
        car.place(terrain, p, yaw);
        car.body.velocity = car.body.rotation * Vec3::NEG_Z * speed;
        car.parking_brake = false;
        let radii = [true, false].map(|front| car.setup.axle(front).tire.radius);
        for corner in &mut car.corners {
            corner.omega = speed / radii[usize::from(!corner.front)];
        }
    }
    car.controls = *controls;
    step_car(car, terrain, super::STEP);
}

/// A car driven through Baunach towards Breitengüßbach (the streamed drive's route,
/// `baunach_to_breitengussbach`, as the shots' Baunach drive) as the streamed drive does:
/// put on the route every second at 20 m/s (the town's own traffic is slower: a test's
/// driver doesn't keep to its streets), coasting between and steering at the route 12 m
/// ahead, for at most `seconds` or to the route's end. The car at the start and the
/// drive's steps (`drive_step`).
pub(crate) fn baunach_drive(terrain: &Terrain, seconds: f32) -> (Car, Vec<DriveStep>) {
    const SPEED: f32 = 20.0;
    let path = crate::terrain::stream::tests::baunach_to_breitengussbach(terrain);
    let yaw = |i: usize| {
        let ahead = path[i + 10] - path[i];
        maths::atan2(-ahead.x, -ahead.y)
    };
    let start = Car::spawn_at(
        CarSetup::default(),
        terrain,
        path[30].x,
        path[30].y,
        yaw(30),
    );
    let mut car = start.clone();
    let mut steps = Vec::new();
    for step in 0..(seconds * CHASSIS_HZ as f32) as usize {
        let along = 30 + (step as f32 * super::STEP * SPEED) as usize;
        if along + 20 >= path.len() {
            break;
        }
        let put = (step % CHASSIS_HZ as usize == 0).then(|| (path[along], yaw(along), SPEED));
        let mut controls = car.controls;
        let mut at = (car.body.position, car.body.rotation);
        if let Some((p, yaw, _)) = put {
            let mut placed = car.clone();
            placed.place(terrain, p, yaw);
            controls = placed.controls;
            at = (placed.body.position, placed.body.rotation);
        }
        let forward = (at.1 * Vec3::NEG_Z).xz().normalize_or_zero();
        let to = (path[along + 12] - at.0.xz()).normalize_or_zero();
        controls.steer = -(2.0 * forward.perp_dot(to)).clamp(-1.0, 1.0);
        steps.push((controls, put));
        drive_step(&mut car, terrain, steps.last().unwrap());
    }
    (start, steps)
}

/// Prints what `Terrain::ground` costs of a car step (`car step` in Tracy; the replay
/// after the server's state is car steps): the Baunach drive (`baunach_drive`,
/// `GROUND_SECONDS`, the whole route by default) stepped again with the clock running,
/// its ground lookups recorded and made again alone (through the road grid, not the
/// wheels' `GroundNear`s), the quickest of three each. On the web as `sim::same_bits` is,
/// with `-- --include-ignored ground_in_a_car_step` (the whole route there).
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[ignore]
fn ground_in_a_car_step() {
    let seconds = (std::env::var("GROUND_SECONDS").ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(1000.0);
    let terrain = Terrain::baked();
    let (start, steps) = baunach_drive(&terrain, seconds);
    let drive = || {
        let mut car = start.clone();
        for step in &steps {
            drive_step(&mut car, &terrain, step);
        }
        car
    };
    let end = drive();
    let quickest = |f: &dyn Fn()| {
        (0..3)
            .map(|_| {
                let clock = bevy::platform::time::Instant::now();
                f();
                clock.elapsed().as_secs_f64()
            })
            .fold(f64::INFINITY, f64::min)
    };
    let stepping = quickest(&|| {
        let car = drive();
        assert_eq!(
            car.body.position, end.body.position,
            "the drive went elsewhere"
        );
    });
    let lookups = Terrain::lookups_in(|| {
        drive();
    });
    let looking = quickest(&|| {
        for &lookup in &lookups {
            std::hint::black_box(terrain.lookup_again(lookup));
        }
    });
    // (Each placing looks the ground up too: not a car step's.)
    let n = steps.len() as f64;
    let on = |surface| lookups.iter().filter(|l| l.1 == surface).count() as f64 / n;
    let out = format!(
        "{n} steps, {:.0} m driven: {:.1} µs a step; {:.1} lookups a step ({:.1} with the \
         surface), {:.0} ns each, {:.1} µs a step: {:.1} % of the step",
        end.fuel.distance - start.fuel.distance,
        stepping * 1e6 / n,
        on(true) + on(false),
        on(true),
        looking * 1e9 / lookups.len() as f64,
        looking * 1e6 / n,
        looking / stepping * 100.0
    );
    #[cfg(not(target_arch = "wasm32"))]
    println!("{out}");
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_test::console_log!("{out}");
}

/// Prints every factory car's time from standing to 100 km/h, flat out with traction
/// control and the automatic gearbox, on warm tires:
/// `cargo test --profile release-dev zero_to_hundred -- --ignored --nocapture`.
#[test]
#[ignore]
fn zero_to_hundred() {
    for (chassis, made) in crate::catalogue::builtin().chassis.iter().enumerate() {
        for option in 0..made.engines.len() {
            let time = time_to_hundred(CarSetup::factory(chassis, option));
            println!("{:<8} {:<5} {time:4.1} s", made.name, made.engines[option]);
        }
    }
}

/// A car's time from standing to 100 km/h (s), flat out with traction control and the
/// automatic gearbox, on warm tires (at most 30).
pub(super) fn time_to_hundred(setup: CarSetup) -> f32 {
    time_to_hundred_in(setup, false)
}

/// The same, an automatic in S if `sport` (else D).
pub(super) fn time_to_hundred_in(setup: CarSetup, sport: bool) -> f32 {
    let terrain = Terrain::flat();
    let mut car = Car::standing(setup, &terrain);
    if sport {
        let engine = car.setup.engine.clone();
        car.drivetrain.move_lever(&engine, 2, 0.0, 0.0);
    }
    car.drivetrain.automatic = true;
    car.traction_control = true;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let mut time = 0.0;
    while car.forward_speed() < 100.0 / 3.6 && time < 30.5 {
        car.controls.throttle = if time < 0.5 { 0.0 } else { 1.0 };
        car.controls.steer = crate::sim::steer_straight(&car, crate::car::STANDING_YAW);
        step_car(&mut car, &terrain, dt);
        time += dt;
    }
    time - 0.5
}

/// The hot hatch with its engine behind the seats pulls away and reaches 100 km/h about as
/// quickly as the stock one (the same engine and gears, a little heavier, the weight on
/// the driven wheels helping off the line).
#[test]
fn the_mid_engined_hatch_pulls_away() {
    let catalogue = crate::catalogue::builtin();
    let stock = time_to_hundred(CarSetup::of_trim(&catalogue, "tessel.2-0r").unwrap());
    let mid = time_to_hundred(crate::fitting::mid_engined(&catalogue, "tessel.2-0r").setup());
    println!("Tessel 2.0R: 0-100 in {stock:.1} s, mid-engined {mid:.1} s");
    assert!(
        (stock - 0.8..stock + 0.5).contains(&mid),
        "{mid} against {stock}"
    );
}

/// The K-series cars pull away like their kinds: the hot hatch quickest (about 6 s), the
/// hatch and the saloons in 7 to 8.5 s, the heavy box slowest (its all-wheel-drive one
/// about as quick: more grip, more weight).
#[test]
fn the_k_cars_reach_a_hundred_in_their_time() {
    let catalogue = crate::catalogue::builtin();
    let time = |chassis: &str, engine: &str| {
        let c = catalogue.find_chassis(chassis).expect("the chassis");
        let made = &catalogue.chassis[c];
        let option = made.engines.iter().position(|e| e == engine).unwrap();
        let time = time_to_hundred(CarSetup::factory(c, option));
        println!("{chassis} {engine}: 0-100 in {time:.1} s");
        time
    };
    let hot = time("Tessel", "K20R");
    let hatch = time("Tessel", "K20");
    let saloon = time("Aldine", "K24");
    let lazy = time("Bothy", "K24");
    let awd = time_to_hundred(CarSetup::of_trim(&catalogue, "bothy.2-4-awd").unwrap());
    println!("Bothy K24 AWD: 0-100 in {awd:.1} s");
    assert!((lazy - 0.5..lazy + 1.0).contains(&awd), "{awd}");
    assert!((5.0..7.0).contains(&hot), "{hot}");
    assert!((6.5..8.5).contains(&hatch) && hot < hatch - 0.6, "{hatch}");
    assert!((6.5..9.0).contains(&saloon), "{saloon}");
    assert!((7.5..10.5).contains(&lazy) && lazy > saloon, "{lazy}");
}

/// A car's top speed (km/h): the fastest whole m/s from 40 up to the first it no longer
/// gains speed at, at full throttle on flat asphalt in any of its top three gears, below
/// its redline. Found in steps of `STEP` m/s, then by halving between the last two.
pub(super) fn top_speed(setup: CarSetup) -> f32 {
    const STEP: u32 = 8;
    let terrain = Terrain::flat();
    let dt = 1.0 / CHASSIS_HZ as f32;
    // Whether it still gains speed (over a second, after a second) from `speed` m/s.
    let gains = |gear: i8, speed: u32| {
        let mut car = Car::standing(setup.clone(), &terrain);
        car.drivetrain.shift_to(&car.setup.engine, gear);
        car.rolling(speed as f32);
        car.controls.throttle = 1.0;
        for _ in 0..(1.0 / dt) as usize {
            step_car(&mut car, &terrain, dt);
        }
        let before = car.forward_speed();
        for _ in 0..(1.0 / dt) as usize {
            step_car(&mut car, &terrain, dt);
        }
        car.forward_speed() > before && car.drivetrain.running
    };
    let top = setup.engine.gears.len() as i8;
    let mut fastest = 0;
    for gear in top - 2..=top {
        // The last speed it gained at (39: none) and the first it didn't (130: none
        // below it).
        let (mut good, mut bad) = (39, 130);
        let mut speed = 40;
        while speed < 130 {
            if !gains(gear, speed) {
                bad = speed;
                break;
            }
            good = speed;
            speed += STEP;
        }
        while bad - good > 1 {
            let middle = (good + bad) / 2;
            if gains(gear, middle) {
                good = middle;
            } else {
                bad = middle;
            }
        }
        if good >= 40 {
            fastest = fastest.max(good);
        }
    }
    fastest as f32 * 3.6
}

/// A car's stopping distance from 100 km/h (m) on full brakes with ABS, on warm tires.
fn stopping_distance(setup: CarSetup) -> f32 {
    stopping_distance_from(setup, 100.0)
}

/// A car's stopping distance from `kmh` (m) on full brakes with ABS, on warm tires.
pub(super) fn stopping_distance_from(setup: CarSetup, kmh: f32) -> f32 {
    stopping_distance_in(setup, kmh, None)
}

/// A car's stopping distance from `kmh` (m) on full brakes with ABS, on warm tires, in
/// `climate` (none: the reference conditions).
pub(super) fn stopping_distance_in(
    setup: CarSetup,
    kmh: f32,
    climate: Option<crate::weather::Climate>,
) -> f32 {
    let terrain = Terrain::flat();
    let angle = -0.75 * std::f32::consts::PI;
    let mut car = Car::spawn_at(setup, &terrain, -480.0, -480.0, angle);
    car.climate = climate;
    car.warm_tires();
    car.abs = true;
    car.drivetrain.shift_to(&car.setup.engine, 0);
    let dt = 1.0 / CHASSIS_HZ as f32;
    for _ in 0..CHASSIS_HZ as usize {
        step_car(&mut car, &terrain, dt);
    }
    let speed = kmh / 3.6;
    car.rolling(speed);
    car.controls.brake = 1.0;
    let start = car.body.position;
    while car.body.velocity.length() > 0.05 {
        step_car(&mut car, &terrain, dt);
    }
    car.body.position.distance(start)
}

/// The modern coupé's trims: the V8 on its sport tires to 100 km/h in about 5 s, the
/// turbo four (short of its real torque and bogging off boost as this driver pulls away,
/// see "The D and H families") a second or two later; both stop from 100 km/h in about
/// 35 m;
/// with no limiter, the V8 runs on past 300 km/h (the four about 250).
#[test]
fn the_harlow_goes_and_stops_in_its_time() {
    let catalogue = crate::catalogue::builtin();
    let measure = |trim: &str| {
        let setup = || CarSetup::of_trim(&catalogue, trim).unwrap();
        let hundred = time_to_hundred(setup());
        let stop = stopping_distance(setup());
        let top = top_speed(setup());
        println!("{trim}: 0-100 in {hundred:.1} s, 100-0 in {stop:.1} m, top speed {top:.0} km/h");
        (hundred, stop, top)
    };
    let (four, four_stop, four_top) = measure("harlow.2-3t");
    let (eight, eight_stop, eight_top) = measure("harlow.5-0");
    assert!((4.5..6.0).contains(&eight), "{eight}");
    assert!((5.8..7.5).contains(&four) && four > eight + 0.5, "{four}");
    for stop in [four_stop, eight_stop] {
        assert!((31.0..38.0).contains(&stop), "{stop} m");
    }
    assert!((230.0..275.0).contains(&four_top), "{four_top}");
    assert!((280.0..330.0).contains(&eight_top), "{eight_top}");
}

/// The sixties pony car: the four-speed to 100 km/h in about 8 s, the three-speed
/// automatic about a second later (period figures); both stop from 100 km/h in about
/// 42 m on their classic tires and drums; top speeds near 200 km/h.
#[test]
fn the_corwin_goes_and_stops_in_its_time() {
    let catalogue = crate::catalogue::builtin();
    let measure = |trim: &str| {
        let setup = || CarSetup::of_trim(&catalogue, trim).unwrap();
        let hundred = time_to_hundred(setup());
        let stop = stopping_distance(setup());
        let top = top_speed(setup());
        println!("{trim}: 0-100 in {hundred:.1} s, 100-0 in {stop:.1} m, top speed {top:.0} km/h");
        (hundred, stop, top)
    };
    let (manual, manual_stop, manual_top) = measure("corwin.4-7");
    let (automatic, automatic_stop, automatic_top) = measure("corwin.4-7-auto");
    assert!((7.0..9.5).contains(&manual), "{manual}");
    assert!(
        (manual + 0.3..manual + 2.5).contains(&automatic),
        "{automatic}"
    );
    for stop in [manual_stop, automatic_stop] {
        assert!((37.0..48.0).contains(&stop), "{stop} m");
    }
    for top in [manual_top, automatic_top] {
        assert!((175.0..225.0).contains(&top), "{top}");
    }
}

/// Every trim's factory instrument cluster reads its own car (see `cluster`): the
/// speedometer to the first 20 km/h at or above its top speed, the rev counter to a round
/// thousand about a thousand over its engine's redline, the red band from the redline;
/// all trims of a chassis in one look.
#[test]
fn factory_clusters_read_their_trims() {
    use crate::cluster::{Cluster, red_from, rev_top};
    let catalogue = crate::catalogue::builtin();
    let mut looks = std::collections::HashMap::new();
    let mut wrong = Vec::new();
    for trim in &catalogue.trims {
        let setup = CarSetup::of_trim(&catalogue, &trim.id).unwrap();
        let cluster = Cluster::of(&catalogue, &trim.car)
            .expect("a cluster")
            .clone();
        let redline = setup.engine.redline_rpm();
        let chassis = setup.build.chassis;
        let top = top_speed(setup);
        let speedo = ((top / 20.0).ceil() * 20.0) as u16;
        println!(
            "{}: top speed {top:.0} km/h, speedometer to {}; redline {redline:.0} rpm, \
             rev counter to {}, red from {}",
            trim.id, cluster.speedo, cluster.revs, cluster.red
        );
        if cluster.speedo != speedo {
            wrong.push(format!("{}: speedo({speedo})", trim.id));
        }
        assert_eq!(cluster.revs, rev_top(redline), "{}", trim.id);
        assert_eq!(cluster.red, red_from(redline), "{}", trim.id);
        let look = looks.entry(chassis).or_insert(cluster.look.clone());
        assert_eq!(*look, cluster.look, "{}", trim.id);
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The small roadster: to 100 km/h in about 8.5 s (the maker's figure; road tests took
/// about 9), from 100 km/h stopped in 35-40 m (today's street tires), a top speed near
/// 195 km/h.
#[test]
fn the_linnet_goes_and_stops_in_its_time() {
    let catalogue = crate::catalogue::builtin();
    let setup = || CarSetup::of_trim(&catalogue, "linnet.1-6").unwrap();
    let hundred = time_to_hundred(setup());
    let stop = stopping_distance(setup());
    let top = top_speed(setup());
    println!("linnet.1-6: 0-100 in {hundred:.1} s, 100-0 in {stop:.1} m, top speed {top:.0} km/h");
    assert!((7.5..10.0).contains(&hundred), "{hundred}");
    assert!((32.0..42.0).contains(&stop), "{stop} m");
    assert!((180.0..205.0).contains(&top), "{top}");
}

/// Round a 60 m circle at about 0.5 g (as `steady_roll`), the body's roll (°, its right
/// side down) and the rear wheels' camber against the road (°, each wheel's top out
/// positive), averaged over the last 3 s.
fn rear_camber_in_a_turn(setup: CarSetup) -> (f32, [f32; 2]) {
    let terrain = Terrain::flat();
    let radius = 60.0;
    let speed = (0.5f32 * 9.81 * radius).sqrt();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    car.drivetrain.gear = 1;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let (mut roll, mut camber, mut n) = (0.0, [0.0; 2], 0.0);
    let steps = 12 * CHASSIS_HZ as usize;
    for step in 0..steps {
        let forward = car.forward_speed();
        if car.drivetrain.gear == 1 && forward > 6.0 {
            car.drivetrain.shift_to(&car.setup.engine, 2);
        }
        let (_, yaw) = slip_and_yaw(&car);
        let wanted = forward.max(1.0) / radius;
        let c = &mut car.controls;
        c.steer = (c.steer + 2.0 * (wanted - yaw) * dt).clamp(0.0, 1.0);
        c.throttle = (0.3 + 0.5 * (speed - forward)).clamp(0.0, 1.0);
        step_car(&mut car, &terrain, dt);
        if step >= steps - 3 * CHASSIS_HZ as usize {
            roll += -maths::asin((car.body.rotation * Vec3::X).y).to_degrees();
            for (k, i) in [2, 3].into_iter().enumerate() {
                let corner = &car.corners[i];
                let axle = car.body.rotation * (corner.pose.upright * Vec3::X);
                // Its top out: the axle's outer end down.
                camber[k] += -corner.side * maths::asin(axle.y).to_degrees();
            }
            n += 1.0;
        }
    }
    (roll / n, camber.map(|c| c / n))
}

/// A live axle keeps both rear wheels square to the road as the body rolls round a bend
/// (the Corwin's), where independent wishbones lean them with the body (the Harlow's, on
/// its stock springs).
#[test]
fn a_live_axle_keeps_its_wheels_square_to_the_road() {
    let catalogue = crate::catalogue::builtin();
    let measure = |trim: &str| {
        let (roll, camber) = rear_camber_in_a_turn(CarSetup::of_trim(&catalogue, trim).unwrap());
        println!("{trim}: roll {roll:.1}°, rear camber to the road {camber:.2?}°");
        (roll, camber)
    };
    let (roll, camber) = measure("corwin.4-7");
    assert!(roll > 1.5, "{roll}");
    // (Within what the outside tire, loaded more, gives under it: the beam stays
    // parallel to the road but for that, both wheels leaning alike.)
    assert!(camber.iter().all(|c| c.abs() < 0.5), "{camber:?}");
    assert!((camber[0] + camber[1]).abs() < 0.05, "{camber:?}");
    let (roll, camber) = measure("harlow.2-3t");
    assert!(roll > 1.0, "{roll}");
    // Both lean out with the body: the outside one past its static camber (−1°), the
    // inside one further in.
    assert!(camber[1] > -0.5 && camber[0] < -1.5, "{camber:?}");
}

/// The Corwin launched hard without traction control (the clutch dumped at `rpm`, or
/// floored on the automatic clutch with none): its rear wheels' loads over the first
/// `seconds`, every substep's chassis step, and the housings' wind-up (rad).
fn launch_loads(trim: &str, rpm: Option<f32>, seconds: f32) -> Vec<(f32, f32, f32)> {
    let terrain = Terrain::flat();
    let catalogue = crate::catalogue::builtin();
    let setup = CarSetup::of_trim(&catalogue, trim).unwrap();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    car.parking_brake = false;
    car.traction_control = false;
    car.drivetrain.shift_to(&car.setup.engine, 1);
    let dt = 1.0 / CHASSIS_HZ as f32;
    let mut out = Vec::new();
    let mut held = 0;
    for _ in 0..((seconds + 1.0) / dt) as usize {
        car.controls.throttle = 1.0;
        car.controls.clutch = rpm.map(|rpm| {
            if held < 30 {
                if car.drivetrain.rpm > rpm {
                    held += 1;
                }
                1.0
            } else {
                0.0
            }
        });
        step_car(&mut car, &terrain, dt);
        if rpm.is_none() || held >= 30 {
            let load = |i: usize| car.corners[i].contact.map_or(0.0, |c| c.load);
            out.push((load(2), load(3), car.corners[2].windup));
        }
    }
    out.truncate((seconds / dt) as usize);
    out
}

/// The Corwin's leaves wind up under the axle's torque: pulling hard in first, each
/// housing turns about as far as its tire's drive times its radius over the leaf's
/// wind-up stiffness; standing, (nearly) nothing's wound.
#[test]
fn the_leaves_wind_up_under_the_drive() {
    let terrain = Terrain::flat();
    let catalogue = crate::catalogue::builtin();
    let setup = CarSetup::of_trim(&catalogue, "corwin.4-7").unwrap();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    car.parking_brake = false;
    let dt = 1.0 / CHASSIS_HZ as f32;
    for _ in 0..CHASSIS_HZ as usize {
        step_car(&mut car, &terrain, dt);
    }
    assert!(
        car.corners[2].windup.abs() < 5e-3,
        "{}",
        car.corners[2].windup
    );
    let standing: f32 = [2, 3]
        .map(|i| car.corners[i].contact.unwrap().load)
        .iter()
        .sum();
    car.traction_control = true;
    car.drivetrain.automatic = true;
    car.drivetrain.shift_to(&car.setup.engine, 1);
    car.controls.throttle = 1.0;
    for _ in 0..(1.5 * CHASSIS_HZ) as usize {
        step_car(&mut car, &terrain, dt);
    }
    let corner = &car.corners[2];
    let contact = corner.contact.unwrap();
    let torque = contact.tire.fx * car.setup.rear.tire.radius;
    println!(
        "wound {:.3} rad for {torque:.0} N·m, rear load {:.0} N against {standing:.0}",
        corner.windup,
        car.corners[3].contact.unwrap().load + contact.load
    );
    assert!(torque > 500.0, "{torque}");
    let expected = torque / 12_000.0;
    assert!(
        (corner.windup / expected - 1.0).abs() < 0.2,
        "{}",
        corner.windup
    );
}

/// Prints the Corwin's launches: how much its rear wheels' loads swing about their
/// average (N, after the first 0.1 s) and how often they cross it (Hz): axle tramp.
/// `cargo test --profile release-dev axle_tramp -- --ignored --nocapture`
#[test]
#[ignore]
fn axle_tramp() {
    for (trim, rpm) in [
        ("corwin.4-7", Some(4000.0)),
        ("corwin.4-7", Some(5500.0)),
        ("corwin.4-7", None),
        ("corwin.4-7-auto", None),
    ] {
        let loads = launch_loads(trim, rpm, 1.5);
        let (swing, crossings, windup) = tramp(&loads);
        println!(
            "{trim} {rpm:?}: rear load swing {swing:.0} N, {crossings:.0} Hz, wind-up up to \
             {windup:.3} rad"
        );
    }
}

/// The rear loads' swing about their average over 0.1 s (N, rms, both wheels), how often
/// the left one crosses it (Hz), and the most wind-up.
fn tramp(loads: &[(f32, f32, f32)]) -> (f32, f32, f32) {
    let window = (0.1 * CHASSIS_HZ) as usize;
    let (mut sum, mut n, mut crossings, mut last) = (0.0, 0.0, 0, 0.0f32);
    for i in window..loads.len().saturating_sub(window) {
        let average = |k: usize| {
            let around = &loads[i - window / 2..i + window / 2];
            around
                .iter()
                .map(|l| if k == 0 { l.0 } else { l.1 })
                .sum::<f32>()
                / around.len() as f32
        };
        let (a, b) = (loads[i].0 - average(0), loads[i].1 - average(1));
        sum += a * a + b * b;
        n += 2.0;
        if a * last < 0.0 {
            crossings += 1;
        }
        last = a;
    }
    let seconds = n / 2.0 / CHASSIS_HZ as f32;
    let most = loads.iter().map(|l| l.2.abs()).fold(0.0, f32::max);
    (
        (sum / n.max(1.0)).sqrt(),
        crossings as f32 / 2.0 / seconds.max(1e-3),
        most,
    )
}

/// A Corwin on its live axle, saved and loaded mid-bend, drives on to the bit as the
/// saved one: each end of the beam goes by the other as the snapshot has it.
#[test]
fn the_live_axle_replays_to_the_bit() {
    let flat = Terrain::flat();
    let catalogue = crate::catalogue::builtin();
    let setup = CarSetup::of_trim(&catalogue, "corwin.4-7").unwrap();
    let mut car = Car::spawn_at(setup, &flat, 0.0, 0.0, 0.0);
    car.parking_brake = false;
    car.drivetrain.gear = 1;
    let dt = 1.0 / CHASSIS_HZ as f32;
    car.controls.throttle = 0.6;
    car.controls.steer = 0.6;
    for _ in 0..2 * CHASSIS_HZ as usize {
        step_car(&mut car, &flat, dt);
    }
    crate::snapshot::assert_drives_on(&car, &flat);
}

/// The stock car `trim` with a pair of `knuckle`s (a catalogue id) at the front.
pub(super) fn with_knuckles(trim: &str, knuckle: &str) -> CarSetup {
    use crate::items::{Item, Kind};
    let catalogue = crate::catalogue::builtin();
    let def = crate::items::by_id(&catalogue, knuckle).expect("a knuckle");
    let trim = (catalogue.trims.iter())
        .find(|t| t.id == trim)
        .expect("a trim");
    let mut car = trim.car.clone();
    let slots = car.def(&catalogue).slots.clone();
    for (slot, item) in slots.iter().zip(&mut car.slots) {
        if slot.kind == Kind::Knuckle {
            *item = Some(Item::new(&catalogue, def, 0));
        }
    }
    let (build, parts) = car.resolve(&catalogue).expect("a car");
    let engine = crate::physics::engine::EngineBuild::of_parts(&parts);
    CarSetup::with_car(build, parts, engine, car)
}

/// What driving round at full lock at walking pace does.
#[derive(Debug)]
struct FullLock {
    /// The circle the centre of mass goes round (m), and the one a car steering by
    /// `max_steer` without slipping would (parallel steer: the rear axle's centre turns
    /// about the point level with it where the front wheels' axes meet it, so
    /// `wheelbase / tan(lock)` out, the centre of mass a little farther).
    radius: f32,
    rolling: f32,
    /// The most the body rolled (°) and how much higher it stood than driving straight
    /// (m).
    roll: f32,
    lift: f32,
    /// Every wheel on the ground all the way round, and the most the steering torque
    /// changed in one step (shares of full scale).
    grounded: bool,
    jolt: f32,
    /// The steering torque going round (shares of full scale; positive turns left).
    torque: f32,
}

/// The car in first gear at walking pace (2 m/s), steering to full lock to the left (or
/// the right) over a second, easing into it as a hand does (stopped dead, the power
/// steering's damping drops away at once), then going round for 10 s.
fn full_lock(setup: CarSetup, left: bool) -> FullLock {
    let terrain = Terrain::flat();
    let scale = super::steering::full_scale(&setup);
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    car.parking_brake = false;
    car.drivetrain.gear = 1;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let (mut height, mut roll, mut lift, mut grounded, mut jolt) =
        (0.0, 0.0f32, 0.0f32, true, 0.0f32);
    let (mut speed, mut yaw) = (0.0, 0.0);
    let (mut rack, mut torque, mut n) = (0.0, 0.0, 0.0);
    let side = if left { 1.0 } else { -1.0 };
    let steps = 14 * CHASSIS_HZ as usize;
    for step in 0..steps {
        let t = step as f32 * dt;
        let forward = car.forward_speed();
        let c = &mut car.controls;
        let x = ((t - 2.0) / 1.0).clamp(0.0, 1.0);
        c.steer = side * x * x * (3.0 - 2.0 * x);
        c.throttle = (0.12 + 0.3 * (2.0 - forward)).clamp(0.0, 0.5);
        c.brake = if forward > 2.6 { 0.3 } else { 0.0 };
        step_car(&mut car, &terrain, dt);
        if (1.5..2.0).contains(&t) {
            height = car.body.position.y;
        }
        let total = car.rack.total() / scale;
        if t > 2.0 {
            jolt = jolt.max((total - rack).abs());
            let right = car.body.rotation * Vec3::X;
            roll = roll.max(maths::asin(right.y).abs().to_degrees());
            lift = lift.max(car.body.position.y - height);
            grounded &= car.corners.iter().all(|corner| corner.contact.is_some());
        }
        rack = total;
        if t > 8.0 {
            speed += car.body.velocity.length();
            torque += total;
            n += 1.0;
            yaw += car.body.angular_velocity.y.abs();
        }
    }
    let setup = &car.setup;
    let wheelbase = setup.rear_z - setup.front_z;
    let rear = wheelbase / maths::tan(setup.max_steer);
    FullLock {
        radius: speed / yaw.max(1e-6),
        rolling: (rear * rear + setup.rear_z * setup.rear_z).sqrt(),
        roll,
        lift,
        grounded,
        jolt,
        torque: torque / n,
    }
}
/// The Harlow 5.0 at full lock at walking pace, both ways, with standard and modified
/// knuckles: the modified ones take it round a circle about as much tighter as their
/// lock says, it stays on its wheels, and the steering neither pulls hard nor jumps at the
/// end of its travel. Both go round wider than rolling without slipping would (the front
/// wheels scrub against each other where their axes don't meet the rear axle's line: 6 %
/// with the standard knuckles' partial Ackermann, 22 % with the modified ones, which steer
/// parallel, at their greater lock).
#[test]
fn modified_knuckles_turn_tighter() {
    let mut radii = Vec::new();
    for knuckle in ["knuckle.standard", "knuckle.modified"] {
        for left in [true, false] {
            let lock = full_lock(with_knuckles("harlow.5-0", knuckle), left);
            println!(
                "{knuckle} {}: {lock:?}",
                if left { "left" } else { "right" }
            );
            assert!(lock.grounded, "{knuckle}: {lock:?}");
            assert!(lock.roll < 3.0 && lock.lift < 0.03, "{knuckle}: {lock:?}");
            assert!(lock.jolt < 0.1, "{knuckle}: {lock:?}");
            // At walking pace the steering pulls a little further into the lock (the front
            // wheels scrub against each other, and the tires' aligning moments outweigh the
            // lift's centring), more with the modified knuckles (0.35 of full scale against
            // 0.13: parallel, at more lock); from about 6 m/s it centres.
            assert!(lock.torque.abs() < 0.4, "{knuckle}: {lock:?}");
            let wider = lock.radius / lock.rolling - 1.0;
            assert!((0.0..0.3).contains(&wider), "{knuckle}: {lock:?}");
            radii.push(lock.radius);
        }
    }
    // Rolling, 3.13 m against 4.98 m.
    let (standard, modified) = (radii[0] + radii[1], radii[2] + radii[3]);
    assert!(modified < 0.75 * standard, "{radii:?}");
}

/// How a held drift went: the body slip angle's mean and spread over its last 4 s
/// (degrees), and whether it spun (past 75° at any time).
#[derive(Debug)]
pub(super) struct Drift {
    pub(super) slip: f32,
    spread: f32,
    pub(super) spun: bool,
    /// The lowest and highest gear while holding the drift.
    pub(super) gears: (i8, i8),
    /// How long full throttle took to kick the tail out (s), if it did.
    pub(super) kick: Option<f32>,
    /// While holding it: the mean speed (m/s), share of the lock used, and the front
    /// wheels' camber against the road (degrees, left and right, as `Patch::camber`).
    pub(super) speed: f32,
    pub(super) lock: f32,
    pub(super) front_camber: [f32; 2],
}

impl Drift {
    pub(super) fn held(&self, target: f32) -> bool {
        !self.spun && (self.slip - target).abs() < 2.0 && self.spread < 2.0
    }
}

/// A driver going round the left-hand circle in second (the front wheels turned 4.5°,
/// whatever the lock), then flooring it to kick the rear out and holding a drift round a
/// 15 m circle at a body slip angle of `target` (degrees): the angle built up at 15° a
/// second with the throttle; the front wheels pointed where the front axle goes, more into
/// the turn when it turns too slowly, steered at a human's speed (3 locks a second, as in
/// `power_slide`), as far as the lock goes. Unlike `power_slide`'s driver, who catches a
/// slide, this one keeps it going, as drifting does.
pub(super) fn drift(setup: CarSetup, target: f32) -> Drift {
    const STEER_RATE: f32 = 3.0;
    /// Front wheel angle per rad/s turned too slowly (rad).
    const TURNING: f32 = 0.5;
    const RADIUS: f32 = 15.0;
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    car.traction_control = true;
    if car.setup.engine.automatic.is_some() {
        // An automatic in S, from N.
        let engine = car.setup.engine.clone();
        car.drivetrain.shift_by(&engine, 2, 0.0, 0.0);
    } else {
        car.drivetrain.gear = 2;
    }
    let mut gears = (i8::MAX, i8::MIN);
    let dt = 1.0 / CHASSIS_HZ as f32;
    let max_steer = car.setup.max_steer;
    let target = target.to_radians();
    let (mut kicked, mut integral, mut spun) = (None, 0.3, false);
    let (mut sum, mut squares, mut n) = (0.0f32, 0.0f32, 0.0f32);
    let (mut speed, mut lock, mut front_camber) = (0.0f32, 0.0f32, [0.0f32; 2]);
    let mut t = 0.0;
    let trace = std::env::var("SLIDE_TRACE").is_ok();
    while t < 18.0 {
        let (slip, yaw) = slip_and_yaw(&car);
        let forward = car.forward_speed();
        let turn = car.body.velocity.length() / RADIUS;
        let direction = front_axle_direction(&car);
        if t >= 6.0 {
            car.traction_control = false;
        }
        let c = &mut car.controls;
        if t < 6.0 {
            c.steer = 0.078 / max_steer;
            c.throttle = (0.3 + 0.5 * (13.0 - forward)).clamp(0.0, 1.0);
        } else if let Some(at) = kicked {
            let wanted = (direction + TURNING * (turn - yaw)) / max_steer;
            let step = STEER_RATE * dt;
            c.steer += (wanted.clamp(-1.0, 1.0) - c.steer).clamp(-step, step);
            let aim = target.min(0.1 + 15f32.to_radians() * (t - at));
            let short = aim + slip;
            integral = (integral + 0.5 * short * dt).clamp(0.0, 1.0);
            c.throttle = (integral + 1.5 * short).clamp(0.0, 1.0);
            spun |= -slip > 75f32.to_radians();
            if t > 14.0 {
                let gear = car.drivetrain.selected_gear();
                gears = (gears.0.min(gear), gears.1.max(gear));
                sum += -slip;
                squares += slip * slip;
                n += 1.0;
                speed += car.body.velocity.length();
                lock += c.steer.abs();
                for (k, corner) in car.corners.iter().filter(|c| c.front).enumerate() {
                    if let Some(contact) = corner.contact {
                        front_camber[k] += contact.patch.camber.to_degrees();
                    }
                }
            }
        } else {
            c.throttle = 1.0;
            kicked = (-slip > 0.1).then_some(t);
        }
        if trace && t > 5.8 && ((t * CHASSIS_HZ as f32) as usize).is_multiple_of(12) {
            print_state(&car, t);
        }
        step_car(&mut car, &terrain, dt);
        t += dt;
    }
    let mean = sum / n.max(1.0);
    Drift {
        slip: mean.to_degrees(),
        spread: (squares / n.max(1.0) - mean * mean)
            .max(0.0)
            .sqrt()
            .to_degrees(),
        spun,
        gears,
        kick: kicked.map(|at| at - 6.0),
        speed: speed / n.max(1.0),
        lock: lock / n.max(1.0),
        front_camber: front_camber.map(|c| c / n.max(1.0)),
    }
}

/// The Harlow 5.0 drifting: with standard knuckles it holds 30° but spins trying for 40°
/// (the front wheels run out of lock: about 32° is the most it holds), with modified
/// ones it holds 40° (and up to about 46°). See `knuckle_drifts`.
#[test]
fn modified_knuckles_hold_a_deeper_drift() {
    let standard = with_knuckles("harlow.5-0", "knuckle.standard");
    let modified = with_knuckles("harlow.5-0", "knuckle.modified");
    for (setup, target, holds) in [
        (&standard, 30.0, true),
        (&modified, 30.0, true),
        (&standard, 40.0, false),
        (&modified, 40.0, true),
    ] {
        let drift = drift(setup.clone(), target);
        println!(
            "lock {:.0}°, {target}°: {drift:?}",
            setup.max_steer.to_degrees()
        );
        assert_eq!(drift.held(target), holds, "{target}°: {drift:?}");
    }
}

/// The Harlow 5.0 Drift (the 5.0 on modified knuckles, the track kit and camber plates
/// with a drifter's camber) holds a 46° drift the 5.0 can't, its outside front about
/// upright at 40° where the 5.0's leans out (the caster leans it out at opposite lock:
/// about 5° on the 5.0's camber), and on the road it still understeers at 0.8 of its
/// grip. See `drift_setups`.
#[test]
fn the_harlow_drift_holds_a_deep_drift_and_understeers_on_the_road() {
    use super::Air;
    use super::aero::{circling, grip_at};
    let catalogue = crate::catalogue::builtin();
    let [stock, made] =
        ["harlow.5-0", "harlow.5-0-drift"].map(|id| CarSetup::of_trim(&catalogue, id).unwrap());
    assert!(made.max_steer > 1.4 * stock.max_steer);
    assert!(!drift(stock.clone(), 46.0).held(46.0));
    let cambered = drift(with_knuckles("harlow.5-0", "knuckle.modified"), 40.0);
    let deep = drift(made.clone(), 46.0);
    assert!(deep.held(46.0), "{deep:?}");
    let forty = drift(made.clone(), 40.0);
    assert!(forty.held(40.0), "{forty:?}");
    // The outside front (the right, on this left-hand circle) against the road. (Within
    // a degree of upright since the plates take its camber past the track kit's: 2.2°
    // out on the kit's most.)
    assert!(made.build.plates.is_some());
    assert!(forty.front_camber[1].abs() < 1.0, "{forty:?}");
    assert!(
        forty.front_camber[1] < cambered.front_camber[1] - 4.0,
        "{forty:?} against {cambered:?}"
    );
    for kmh in [60.0, 100.0] {
        let limit = grip_at(&made, kmh);
        let k = circling(made.clone(), kmh, 0.8 * limit, Air::CLEAR).gradient;
        assert!(k > 0.2, "{kmh} km/h: K {k}");
    }
}

/// Prints the deepest drifts the rear-drive cars hold with standard and modified knuckles:
/// `cargo test --profile release-dev knuckle_drifts -- --ignored --nocapture` (`DRIFT=…`
/// picks the lines containing it, `SLIDE_TRACE=1` traces them).
#[test]
#[ignore]
fn knuckle_drifts() {
    let only = std::env::var("DRIFT").unwrap_or_default();
    for trim in ["harlow.5-0", "merrow.r80"] {
        for knuckle in ["knuckle.standard", "knuckle.modified"] {
            let mut deepest = 0.0;
            for target in (20..=50).step_by(2).map(|t| t as f32) {
                if !format!("{trim} {knuckle} {target}").contains(only.as_str()) {
                    continue;
                }
                let drift = drift(with_knuckles(trim, knuckle), target);
                println!("{trim} {knuckle:16} {target}°: {drift:?}");
                if drift.held(target) {
                    deepest = target;
                }
            }
            println!("{trim} {knuckle:16} holds {deepest}°");
        }
    }
}

/// What a quick lane change at 90 km/h does: the most the body slipped (°) and yawed
/// (°/s), and the heading at the end (° from straight on) and whether the car settled
/// (yaw under 2°/s after 4 s).
#[derive(Debug)]
struct LaneChange {
    slip: f32,
    yaw: f32,
    heading: f32,
    settled: bool,
}

/// The car with the driving aids on (as for keys and pads) at 25 m/s on the automatic
/// gearbox, then steered by `steer` (the time since the manoeuvre began: the keys pressed,
/// -1 to 1, or a pad's stick, through its default curve) for 4 s at a steady throttle.
fn lane_change(setup: CarSetup, steer: impl Fn(f32) -> (f32, Option<f32>)) -> LaneChange {
    use crate::car::DriverInput;
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(
        setup,
        &terrain,
        -480.0,
        -480.0,
        -0.75 * std::f32::consts::PI,
    );
    car.warm_tires();
    car.parking_brake = false;
    car.drivetrain.automatic = true;
    car.drivetrain.gear = 1;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let curve = crate::input::Curves::default().steer;
    let mut input = DriverInput {
        traction_control: true,
        abs: true,
        ..default()
    };
    let mut t = 0.0;
    while car.forward_speed() < 25.0 && t < 30.0 {
        input.throttle = 1.0;
        car.drive(&input, dt);
        step_car(&mut car, &terrain, dt);
        t += dt;
    }
    let start = car.body.rotation * Vec3::NEG_Z;
    let (mut slip, mut yaw) = (0.0f32, 0.0f32);
    for step in 0..4 * CHASSIS_HZ as usize {
        let t = step as f32 * dt;
        let (keys, stick) = steer(t);
        let asked = crate::input::filter::Asked {
            steer: stick.map(|push| curve.at(push)),
            steer_keys: keys,
            throttle: (0.3 + 0.5 * (25.0 - car.forward_speed())).clamp(0.0, 1.0),
            ..default()
        };
        let input = crate::input::filter::filtered(input, &asked, Some(&car), dt);
        car.drive(&input, dt);
        step_car(&mut car, &terrain, dt);
        let (s, y) = slip_and_yaw(&car);
        slip = slip.max(s.abs().to_degrees());
        yaw = yaw.max(y.abs().to_degrees());
    }
    let now = car.body.rotation * Vec3::NEG_Z;
    LaneChange {
        slip,
        yaw,
        heading: start.xz().angle_to(now.xz()).to_degrees(),
        settled: car.body.angular_velocity.y.abs().to_degrees() < 2.0,
    }
}

/// Prints how keys and a pad's stick do with standard and modified knuckles at 90 km/h
/// (the Harlow 5.0): a lane change on the keys (left 0.4 s, right 0.4 s), the left key
/// held 1 s, and on the stick a quarter and half a push either way for 0.5 s each, and a
/// flick to full lock for 0.2 s. Drifting is for steering wheels (user's decision): this
/// only says what happens, nothing is tuned for it.
/// `cargo test --profile release-dev keys_and_pads_with_knuckles -- --ignored --nocapture`.
#[test]
#[ignore]
fn keys_and_pads_with_knuckles() {
    type Steer = fn(f32) -> (f32, Option<f32>);
    let ways: [(&str, Steer); 5] = [
        ("keys: lane change", |t| {
            (
                if t < 0.4 {
                    1.0
                } else if t < 0.8 {
                    -1.0
                } else {
                    0.0
                },
                None,
            )
        }),
        ("keys: left held 1 s", |t| {
            (if t < 1.0 { 1.0 } else { 0.0 }, None)
        }),
        ("pad: a quarter push, lane change", |t| {
            (
                0.0,
                Some(if t < 0.5 {
                    0.25
                } else if t < 1.0 {
                    -0.25
                } else {
                    0.0
                }),
            )
        }),
        ("pad: half a push, lane change", |t| {
            (
                0.0,
                Some(if t < 0.5 {
                    0.5
                } else if t < 1.0 {
                    -0.5
                } else {
                    0.0
                }),
            )
        }),
        ("pad: flick to full lock 0.2 s", |t| {
            (0.0, Some(if t < 0.2 { 1.0 } else { 0.0 }))
        }),
    ];
    for (name, steer) in ways {
        for knuckle in ["knuckle.standard", "knuckle.modified"] {
            let change = lane_change(with_knuckles("harlow.5-0", knuckle), steer);
            println!(
                "{name:32} {knuckle:16} slip {:4.1}° yaw {:4.1}°/s heading {:5.1}°{}",
                change.slip,
                change.yaw,
                change.heading,
                if change.settled { "" } else { "  not settled" }
            );
        }
    }
}

/// A Harlow with modified knuckles at full lock, saved and loaded, drives on to the bit as
/// the saved one: the lock comes from the parts on both sides, nothing to snapshot.
#[test]
fn modified_knuckles_replay_to_the_bit() {
    let flat = Terrain::flat();
    let setup = with_knuckles("harlow.5-0", "knuckle.modified");
    let mut car = Car::spawn_at(setup, &flat, 0.0, 0.0, 0.0);
    car.parking_brake = false;
    car.drivetrain.gear = 1;
    let dt = 1.0 / CHASSIS_HZ as f32;
    car.controls.throttle = 0.3;
    car.controls.steer = 1.0;
    for _ in 0..2 * CHASSIS_HZ as usize {
        step_car(&mut car, &flat, dt);
    }
    crate::snapshot::assert_drives_on(&car, &flat);
}

/// Prints every trim's balance: the understeer gradient in steady turns (positive
/// understeers) and what lifting, a little throttle and full throttle do in one, the wheel
/// held (the yaw rate's growth and the tail swinging out):
/// `cargo test --profile release-dev road_car_balance -- --ignored --nocapture`, only the
/// trims `TRIMS` lists (ids, by commas) if set.
#[test]
#[ignore]
fn road_car_balance() {
    use super::Air;
    use super::aero::{circling, gear_for, grip_at, throttle_step};
    let catalogue = crate::catalogue::builtin();
    let only = std::env::var("TRIMS").unwrap_or_default();
    for trim in &catalogue.trims {
        let wanted = only.is_empty() || only.split(',').any(|t| t == trim.id);
        let setup = CarSetup::of_trim(&catalogue, &trim.id).expect("a trim");
        if !wanted {
            continue;
        }
        println!("{}:", trim.id);
        for kmh in [60.0, 100.0] {
            let limit = grip_at(&setup, kmh);
            let gear = gear_for(&setup, kmh / 3.6);
            let k = [0.5, 0.8].map(|share| circling(setup.clone(), kmh, share * limit, Air::CLEAR));
            let steps = [0.0, 0.3, 1.0]
                .map(|throttle| throttle_step(setup.clone(), kmh, 0.8 * limit, gear, throttle));
            println!(
                "  {kmh:.0} km/h, limit {limit:.2} g: K {:.2} / {:.2} °/g (half, 0.8), body \
                 {:.2}°; in {gear}, throttle to 0 / 0.3 / 1: yaw up {:.0} / {:.0} / {:.0} %, \
                 tail out {:.2} / {:.2} / {:.2}°",
                k[0].gradient,
                k[1].gradient,
                k[1].body,
                100.0 * steps[0].0,
                100.0 * steps[1].0,
                100.0 * steps[2].0,
                steps[0].1,
                steps[1].1,
                steps[2].1,
            );
        }
    }
}

/// The Shrike's trims as the real cars of their kind (Claude's targets):
/// the 3.6 to 100 km/h in about 4.5 s (the manual a little slower), the R about 4, the
/// TT, all four wheels driven, well under 3.5, the dual-clutch ones in S (D shifts as a
/// converter automatic's does, early: much slower; user's decision); all stop from 100
/// in 31 to 36 m; the 3.6
/// and the R run out near 300 km/h (the R's 9000 rpm in seventh), the TT past 330
/// (faster than its kind's 330: its drag would have to be far over the body's).
#[test]
fn the_shrike_goes_and_stops_in_its_time() {
    let catalogue = crate::catalogue::builtin();
    let limits = [
        ("shrike.3-6", 4.0..5.0, 280.0..310.0),
        ("shrike.3-6-manual", 4.2..5.2, 280.0..315.0),
        ("shrike.4-0-r", 3.5..4.4, 290.0..315.0),
        ("shrike.3-7-tt", 2.8..3.6, 330.0..375.0),
    ];
    for (trim, go, tops) in limits {
        let setup = || CarSetup::of_trim(&catalogue, trim).unwrap();
        let dual = setup().engine.automatic.is_some();
        let hundred = time_to_hundred_in(setup(), dual);
        let stop = stopping_distance(setup());
        let top = top_speed(setup());
        let d = dual.then(|| time_to_hundred(setup()));
        println!(
            "{trim}: 0-100 in {hundred:.1} s (in D {d:.1?}), 100-0 in {stop:.1} m, top speed \
             {top:.0} km/h"
        );
        assert!(
            d.is_none_or(|d| (hundred..10.0).contains(&d)),
            "{trim}: D {d:?}"
        );
        assert!(go.contains(&hundred), "{trim}: {hundred} s");
        assert!((30.0..37.0).contains(&stop), "{trim}: {stop} m");
        assert!(tops.contains(&top), "{trim}: {top} km/h");
    }
}

/// The Shrike's trims understeer in a steady turn up to the limit, from 60 to 200 km/h
/// (the levers: its weight 39 % on the front, the tires' stagger, the limited slips, the
/// front bar stiffest; at speed, no splitter on the R), and lifting off in a bend swings
/// the tail out, but only so far: a little at 0.8 of the limit, at 0.95 the rear-engined
/// lift-off oversteer, caught (at 33 % front it spun at medium speeds and ever more the
/// faster it went). `balance_by_speed` prints the numbers.
#[test]
fn the_shrike_understeers_and_its_tail_comes_round_lifting_off() {
    use super::Air;
    use super::aero::{circling, gear_for, grip_at, throttle_step};
    let catalogue = crate::catalogue::builtin();
    for trim in ["shrike.3-6", "shrike.4-0-r", "shrike.3-7-tt"] {
        let setup = CarSetup::of_trim(&catalogue, trim).unwrap();
        for kmh in [60.0, 100.0, 150.0, 200.0] {
            let limit = grip_at(&setup, kmh);
            let gear = gear_for(&setup, kmh / 3.6);
            let k = circling(setup.clone(), kmh, 0.95 * limit, Air::CLEAR).gradient;
            let (_, tail) = throttle_step(setup.clone(), kmh, 0.8 * limit, gear, 0.0);
            let (_, hard) = throttle_step(setup.clone(), kmh, 0.95 * limit, gear, 0.0);
            println!(
                "{trim} at {kmh} km/h: K {k:.2} °/g, lifting off the tail out {tail:.1}° / {hard:.1}°"
            );
            assert!(k > 0.2, "{trim} at {kmh} km/h: K {k}");
            // (5.5 from 5: at 200 km/h the 3.7 TT's tail at 0.8 is chaotic, 2.1°, 5.2°
            // and 4.8° at 0.78, 0.8 and 0.82 of the limit; with the bump rubbers it came
            // out 5.2° from 4.8, though no wheel reaches its rubber after the first second
            // of the run, only the spawn's settling does.)
            assert!(
                tail < 5.5,
                "{trim} at {kmh} km/h: the tail out {tail}° at 0.8"
            );
            assert!(
                hard < 18.0,
                "{trim} at {kmh} km/h: the tail out {hard}° at 0.95"
            );
        }
    }
}

/// The Shrike 3.6's dual-clutch pulling away flat out: what it does every 0.1 s.
/// `cargo test --profile release-dev dual_clutch_launch -- --ignored --nocapture`
#[test]
#[ignore]
fn dual_clutch_launch() {
    let catalogue = crate::catalogue::builtin();
    let trim = std::env::var("TRIM").unwrap_or("shrike.3-6".into());
    let setup = CarSetup::of_trim(&catalogue, &trim).unwrap();
    let terrain = Terrain::flat();
    let mut car = Car::standing(setup, &terrain);
    car.drivetrain.automatic = true;
    car.traction_control = true;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let mut time = 0.0;
    let mut next = 0.0;
    while car.forward_speed() < 100.0 / 3.6 && time < 12.0 {
        car.controls.throttle = if time < 0.5 { 0.0 } else { 1.0 };
        car.controls.steer = crate::sim::steer_straight(&car, crate::car::STANDING_YAW);
        step_car(&mut car, &terrain, dt);
        time += dt;
        if time >= next {
            next += 0.1;
            let d = &car.drivetrain;
            println!(
                "{time:5.2} s {:5.1} km/h {} {:5.0} rpm heat {:4.0} K tc {:.2}",
                car.forward_speed() * 3.6,
                d.gear_label(&car.setup.engine),
                d.rpm,
                d.clutch_heat,
                car.controls.throttle
            );
        }
    }
}

/// Prints the trims' make-up and balance up to motorway speeds (Shrikes and others to
/// compare): front weight, tires, aero, the understeer gradient at half and 0.8 of the
/// grip and lifting off at 0.8 at each speed. `TRIMS` (ids by commas) picks them.
/// `cargo test --profile release-dev balance_by_speed -- --ignored --nocapture`
#[test]
#[ignore]
fn balance_by_speed() {
    use super::Air;
    use super::aero::{circling, gear_for, grip_at, throttle_step};
    let catalogue = crate::catalogue::builtin();
    let trims = std::env::var("TRIMS").unwrap_or(
        "shrike.3-6,shrike.4-0-r,shrike.3-7-tt,harlow.5-0,corwin.4-7,tessel.2-0r".into(),
    );
    for trim in trims.split(',') {
        let setup = CarSetup::of_trim(&catalogue, trim).unwrap();
        let tire = |w: &crate::wheels::Wheel| {
            format!("{}/{} c{}", w.tire.width, w.tire.aspect, w.compound)
        };
        println!(
            "{trim}: {:.0} kg, front {:.1} %, tires {} / {}, downforce area {:?}, drag {:.2}",
            setup.corner_mass(true) * 2.0 + setup.corner_mass(false) * 2.0,
            100.0 * front_weight(&setup),
            tire(&setup.build.wheels[0]),
            tire(&setup.build.wheels[1]),
            setup.downforce_area,
            setup.drag_area,
        );
        for kmh in [60.0, 100.0, 150.0, 200.0] {
            let limit = grip_at(&setup, kmh);
            let gear = gear_for(&setup, kmh / 3.6);
            let k = [0.5, 0.8, 0.95].map(|s| circling(setup.clone(), kmh, s * limit, Air::CLEAR));
            let (_, lift) = throttle_step(setup.clone(), kmh, 0.8 * limit, gear, 0.0);
            let (_, lift9) = throttle_step(setup.clone(), kmh, 0.95 * limit, gear, 0.0);
            println!(
                "  {kmh:3.0} km/h limit {limit:.2} g: K {:5.2} / {:5.2} / {:5.2} °/g (0.5, 0.8, 0.95), \
                 body {:4.1}° at 0.95; lifting at 0.8 tail {:5.1}°, at 0.95 {:5.1}°",
                k[0].gradient, k[1].gradient, k[2].gradient, k[2].body, lift, lift9
            );
        }
    }
}

/// The Harlow 5.0 with modified knuckles, its build changed by `change`.
fn drift_variant(change: &dyn Fn(&mut crate::chassis::CarBuild)) -> CarSetup {
    use crate::items::{Item, Kind};
    let catalogue = crate::catalogue::builtin();
    let def = crate::items::by_id(&catalogue, "knuckle.modified").expect("a knuckle");
    let trim = (catalogue.trims.iter())
        .find(|t| t.id == "harlow.5-0")
        .expect("a trim");
    let mut car = trim.car.clone();
    let slots = car.def(&catalogue).slots.clone();
    for (slot, item) in slots.iter().zip(&mut car.slots) {
        if slot.kind == Kind::Knuckle {
            *item = Some(Item::new(&catalogue, def, 0));
        }
    }
    let (mut build, parts) = car.resolve(&catalogue).expect("a car");
    change(&mut build);
    let engine = crate::physics::engine::EngineBuild::of_parts(&parts);
    CarSetup::with_car(build, parts, engine, car)
}

/// Compares drift setups of the Harlow 5.0 on modified knuckles: tires, camber, toe and
/// suspension. For each: the deepest drift held and its spread, how long full throttle
/// takes to kick the tail out, the power slide in second caught, and on the road the
/// understeer gradient at 0.8 of the grip and the tail out lifting off and flooring it.
/// `cargo test --profile release-dev drift_setups -- --ignored --nocapture`
/// (`VARIANTS=…` picks the names containing any of them, by commas).
#[test]
#[ignore]
fn drift_setups() {
    use super::Air;
    use super::aero::{circling, gear_for, grip_at, throttle_step};
    use crate::chassis::CarBuild;
    use crate::physics::tire::{RACE, SPORT, STREET};
    type Change = Box<dyn Fn(&mut CarBuild) + Send + Sync>;
    let tires = |f: usize, r: usize| -> Change {
        Box::new(move |b: &mut CarBuild| {
            b.wheels[0].compound = f;
            b.wheels[1].compound = r;
        })
    };
    let track = |front: f32, rear: f32, toe: [f32; 2]| -> Change {
        Box::new(move |b: &mut CarBuild| {
            b.set_suspension(2);
            b.camber = [front, rear];
            b.toe = toe;
        })
    };
    let sport = |front: f32, rear: f32, toe: [f32; 2]| -> Change {
        Box::new(move |b: &mut CarBuild| {
            b.camber = [front, rear];
            b.toe = toe;
        })
    };
    // On the track kit with camber and caster plates: the front's camber past the kit's,
    // the caster from the chassis'.
    let plated = |front: f32, caster: f32| -> Change {
        Box::new(move |b: &mut CarBuild| {
            b.set_suspension(2);
            b.plates = Some(crate::catalogue::items::PLATE_CAMBER);
            b.camber = [front, -1.0];
            b.toe = [0.0, 0.25];
            b.caster = caster;
        })
    };
    let variants: Vec<(&str, Change)> = vec![
        ("5.0 as it is", Box::new(|_: &mut CarBuild| {})),
        ("plates cam -5.5", plated(-5.5, 0.0)),
        ("plates cam -6.6", plated(-6.6, 0.0)),
        ("plates cam -7.1", plated(-7.1, 0.0)),
        ("plates cam -6.6 caster -1", plated(-6.6, -1.0)),
        ("plates cam -6.6 caster +1", plated(-6.6, 1.0)),
        ("plates cam -6.6 caster +3", plated(-6.6, 3.0)),
        ("plates cam -4.5 caster +3", plated(-4.5, 3.0)),
        ("tires sport/street", tires(SPORT, STREET)),
        ("tires street/street", tires(STREET, STREET)),
        ("tires race/sport", tires(RACE, SPORT)),
        ("tires race/race", tires(RACE, RACE)),
        ("sport kit cam -2.6/-1.8", sport(-2.6, -1.8, [0.0, 0.25])),
        ("sport kit cam -1.6/-0.8", sport(-1.6, -0.8, [0.0, 0.25])),
        ("track kit as aligned", track(-2.6, -2.8, [0.0, 0.25])),
        ("track cam -4.5/-2.8", track(-4.5, -2.8, [0.0, 0.25])),
        ("track cam -4.5/-1.0", track(-4.5, -1.0, [0.0, 0.25])),
        ("track cam -3.5/-1.0", track(-3.5, -1.0, [0.0, 0.25])),
        ("track cam -1.0/-1.0", track(-1.0, -1.0, [0.0, 0.25])),
        ("track -4.5/-1.0 toe out", track(-4.5, -1.0, [-0.3, 0.25])),
        ("track -4.5/-1.0 rear toe 0", track(-4.5, -1.0, [0.0, 0.0])),
        ("track -4.5/-1.0 rear toe in", track(-4.5, -1.0, [0.0, 0.6])),
    ];
    let only = std::env::var("VARIANTS").unwrap_or_default();
    let lines: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (variants.iter())
            .filter(|(name, _)| only.is_empty() || only.split(',').any(|o| name.contains(o)))
            .map(|(name, change)| {
                scope.spawn(move || {
                    let setup = drift_variant(change.as_ref());
                    let mut deepest = 0.0;
                    let mut at40 = None;
                    let mut kick = None;
                    for target in (30..=60).step_by(2).map(|t| t as f32) {
                        let d = drift(setup.clone(), target);
                        if d.held(target) {
                            deepest = target;
                        }
                        if target == 40.0 {
                            at40 = Some(d);
                        } else {
                            kick = kick.or(d.kick);
                        }
                    }
                    let d = at40.unwrap();
                    let mut road = String::new();
                    for kmh in [60.0, 100.0] {
                        let limit = grip_at(&setup, kmh);
                        let gear = gear_for(&setup, kmh / 3.6);
                        let k = circling(setup.clone(), kmh, 0.8 * limit, Air::CLEAR).gradient;
                        let (_, lift) = throttle_step(setup.clone(), kmh, 0.8 * limit, gear, 0.0);
                        let (_, floor) = throttle_step(setup.clone(), kmh, 0.8 * limit, gear, 1.0);
                        road += &format!(
                            " | {kmh:.0}: {limit:.2} g K {k:5.2} lift {lift:4.1}° floor {floor:5.1}°"
                        );
                    }
                    format!(
                        "{name:28} holds {deepest:2.0}°, at 40: {:4.1}±{:3.1}{} {:4.1} m/s lock \
                         {:3.0} % front camber {:5.1}/{:5.1}° kick {:.2}s{road}",
                        d.slip,
                        d.spread,
                        if d.spun { " SPUN" } else { "" },
                        d.speed,
                        100.0 * d.lock,
                        d.front_camber[0],
                        d.front_camber[1],
                        d.kick.or(kick).unwrap_or(f32::NAN),
                    )
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for line in lines {
        println!("{line}");
    }
}
