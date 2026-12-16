//! The formula car's aerodynamics (the Skerry's; see "The cars and engines"): downforce
//! growing with the square of the speed, so it holds more in a fast bend than a slow one,
//! its wings' angle trading grip for top speed, and ride height feeding the floor.

use super::handling::{slip_and_yaw, stopping_distance_from, time_to_hundred, top_speed};
use super::slipstream::driving::behind_its_twin;
use super::{AIR_DENSITY, Air, CHASSIS_HZ, step_car, step_car_in};
use crate::car::{Car, CarSetup};
use crate::catalogue::builtin;
use crate::items::{Kind, Panel};
use crate::maths;
use crate::terrain::Terrain;

/// The formula car as it leaves the factory.
fn skerry() -> CarSetup {
    formula("skerry.2-0")
}

/// The formula car's trim `trim` as it leaves the factory.
fn formula(trim: &str) -> CarSetup {
    CarSetup::of_trim(&builtin(), trim).expect("the formula car")
}

/// The formula car with its wings at `angle` (degrees), front and rear.
fn with_wings(angle: f32) -> CarSetup {
    wings_of(skerry(), angle)
}

/// `factory` with its wings at `angle` (degrees), front and rear.
fn wings_of(factory: CarSetup, angle: f32) -> CarSetup {
    let mut car = factory.car.clone();
    let catalogue = &factory.build.catalogue;
    for panel in [Panel::FrontLip, Panel::RearSpoiler] {
        let wing = crate::items::find_mut(catalogue, &mut car, Kind::Body(panel)).expect("a wing");
        wing.knobs[0] = angle;
    }
    let (build, parts) = car.resolve(catalogue).expect("a car");
    CarSetup::with_car(build, parts, factory.engine.build.clone(), car)
}

/// The speed (km/h) at which the car's downforce at its design ride height equals its
/// weight with the driver and a full tank.
fn speed_of_its_own_weight(setup: &CarSetup) -> f32 {
    let [front, rear] = setup.downforce([0.0, 0.0]);
    let weight = setup.mass_with(setup.tank.litres) * 9.81;
    (weight / (0.5 * AIR_DENSITY * (front + rear))).sqrt() * 3.6
}

/// The lateral acceleration (g) the car turns at, going round a left-hand circle on warm
/// tires from `kmh`, the circle as tight as `asked` g would need, and its speed then
/// against `kmh` (see `circling`). Short of `asked`, it ran wide.
fn held(setup: CarSetup, kmh: f32, asked: f32, air: Air) -> (f32, f32) {
    let balance = circling(setup, kmh, asked, air);
    (balance.felt, balance.pace)
}

/// How the car balances in a steady turn (see `circling`), averaged over its last second.
#[derive(Clone, Copy, Debug)]
pub(super) struct Balance {
    /// Lateral acceleration (g), and the speed against what was asked.
    pub(super) felt: f32,
    pub(super) pace: f32,
    /// The front wheels' steering angle (degrees).
    pub(super) steer: f32,
    /// The front and the rear tires' slip angles (degrees, the same way as the turn's).
    pub(super) front: f32,
    pub(super) rear: f32,
    /// The body's slip angle at its centre of mass (degrees, positive with the tail out).
    pub(super) body: f32,
    /// The understeer gradient: the steering beyond what the circle's geometry needs, per
    /// g (degrees/g; positive understeers, below zero the car is past its critical speed
    /// and the driver holds it with opposite lock).
    pub(super) gradient: f32,
}

/// A driver going round a left-hand circle on warm tires from `kmh`, the circle as tight
/// as `asked` g would need: steering for the circle, the throttle for the speed, for four
/// seconds. All the way it meets `air`.
pub(super) fn circling(setup: CarSetup, kmh: f32, asked: f32, air: Air) -> Balance {
    let terrain = Terrain::flat();
    let speed = kmh / 3.6;
    let radius = speed * speed / (asked * 9.81);
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    car.drivetrain.automatic = true;
    car.drivetrain
        .shift_to(&car.setup.engine, gear_for(&car.setup, speed));
    car.rolling(speed);
    let wheelbase = car.setup.rear_z - car.setup.front_z;
    let dt = 1.0 / CHASSIS_HZ as f32;
    let steps = 4 * CHASSIS_HZ as usize;
    let mut sum = [0.0; 7];
    let mut count = 0.0;
    for step in 0..steps {
        let forward = car.forward_speed();
        let (_, yaw) = slip_and_yaw(&car);
        let wanted = forward.max(1.0) / radius;
        let c = &mut car.controls;
        c.steer = (c.steer + 4.0 * (wanted - yaw) * dt).clamp(-1.0, 1.0);
        c.throttle = (0.4 + 0.6 * (speed - forward)).clamp(0.0, 1.0);
        step_car_in(&mut car, &terrain, None, air, dt);
        if step >= steps - CHASSIS_HZ as usize {
            let forward = car.forward_speed();
            let (slip, yaw) = slip_and_yaw(&car);
            let felt = forward * yaw / 9.81;
            // The steering's own angle (the front wheels' differ by the Ackermann).
            let steer = (car.controls.steer * car.setup.max_steer).to_degrees();
            let axle = |i: usize| {
                (maths::atan(car.corners[i].slips[1]) + maths::atan(car.corners[i + 1].slips[1]))
                    .to_degrees()
                    / 2.0
            };
            let geometry = (wheelbase * yaw / forward.max(1.0)).to_degrees();
            let sample = [
                felt,
                forward / speed,
                steer,
                axle(0),
                axle(2),
                -slip.to_degrees(),
                (steer - geometry) / felt.max(0.05),
            ];
            for (s, v) in sum.iter_mut().zip(sample) {
                *s += v;
            }
            count += 1.0;
        }
    }
    let [felt, pace, steer, front, rear, body, gradient] = sum.map(|s| s / count);
    Balance {
        felt,
        pace,
        steer,
        front,
        rear,
        body,
        gradient,
    }
}

/// What the car does when the driver, steady round a left-hand circle at `kmh` and
/// `asked` g in `gear`, holds the wheel still and puts the throttle to `throttle` for a
/// second and a half: the most its yaw rate grows by (a share of what it was) and the
/// most the tail swings out (the body's slip angle, degrees, beyond what it was).
pub(super) fn throttle_step(
    setup: CarSetup,
    kmh: f32,
    asked: f32,
    gear: i8,
    throttle: f32,
) -> (f32, f32) {
    let terrain = Terrain::flat();
    let speed = kmh / 3.6;
    let radius = speed * speed / (asked * 9.81);
    let mut car = Car::spawn_at(setup, &terrain, 0.0, 0.0, 0.0);
    car.warm_tires();
    car.drivetrain.shift_to(&car.setup.engine, gear);
    car.rolling(speed);
    let dt = 1.0 / CHASSIS_HZ as f32;
    for _ in 0..4 * CHASSIS_HZ as usize {
        let forward = car.forward_speed();
        let (_, yaw) = slip_and_yaw(&car);
        let wanted = forward.max(1.0) / radius;
        let c = &mut car.controls;
        c.steer = (c.steer + 4.0 * (wanted - yaw) * dt).clamp(-1.0, 1.0);
        c.throttle = (0.4 + 0.6 * (speed - forward)).clamp(0.0, 1.0);
        step_car_in(&mut car, &terrain, None, Air::CLEAR, dt);
    }
    let (slip, yaw) = slip_and_yaw(&car);
    let (mut most_yaw, mut most_slip) = (yaw, -slip);
    car.controls.throttle = throttle;
    for _ in 0..(1.5 * CHASSIS_HZ as f32) as usize {
        step_car_in(&mut car, &terrain, None, Air::CLEAR, dt);
        let (s, y) = slip_and_yaw(&car);
        most_yaw = most_yaw.max(y);
        most_slip = most_slip.max(-s);
    }
    (most_yaw / yaw - 1.0, (most_slip + slip).to_degrees())
}

/// The lowest gear that turns the engine below 85 % of its redline at `speed` (m/s).
pub(super) fn gear_for(setup: &CarSetup, speed: f32) -> i8 {
    let engine = &setup.engine;
    let redline = engine.build.hardware.redline();
    let wheel = speed / setup.rear.tire.radius;
    let fits = |ratio: f32| {
        wheel * ratio * engine.final_drive * 60.0 / std::f32::consts::TAU < 0.85 * redline
    };
    let gear = engine.gears.iter().position(|&ratio| fits(ratio));
    gear.map_or(engine.gears.len(), |g| g + 1) as i8
}

/// The most lateral acceleration (g) the car holds at `kmh` (to 0.05 g).
pub(super) fn grip_at(setup: &CarSetup, kmh: f32) -> f32 {
    grip_in(setup, kmh, Air::CLEAR)
}

/// The same meeting `air` all the way.
fn grip_in(setup: &CarSetup, kmh: f32, air: Air) -> f32 {
    let (mut good, mut bad) = (0.5, 4.0);
    while bad - good > 0.05 {
        let asked = (good + bad) / 2.0;
        let (felt, pace) = held(setup.clone(), kmh, asked, air);
        if felt > 0.95 * asked && pace > 0.9 {
            good = asked;
        } else {
            bad = asked;
        }
    }
    good
}

/// Prints what the formula car's aero does: `cargo test --profile release-dev
/// formula_car_numbers -- --ignored --nocapture`.
#[test]
#[ignore]
fn formula_car_numbers() {
    for trim in ["skerry.2-0", "skerry.2-0s"] {
        println!("{trim}:");
        trim_numbers(trim);
    }
}

fn trim_numbers(trim: &str) {
    let setup = formula(trim);
    let [front, rear] = setup.downforce([0.0, 0.0]);
    println!(
        "{:.0} kg with the driver and a full tank, {:.0} % front; downforce area {front:.2} / \
         {rear:.2} m² ({:.0} % front), drag area {:.2} m²; its own weight at {:.0} km/h",
        setup.mass_with(setup.tank.litres),
        100.0 * setup.front_weight_with(setup.tank.litres),
        100.0 * front / (front + rear),
        setup.drag_area,
        speed_of_its_own_weight(&setup),
    );
    for kmh in [60.0, 100.0, 140.0, 180.0, 220.0] {
        println!("{kmh:.0} km/h: holds {:.2} g", grip_at(&setup, kmh));
    }
    println!(
        "0-100 in {:.1} s, 100-0 in {:.1} m, 200-0 in {:.1} m",
        time_to_hundred(formula(trim)),
        stopping_distance_from(formula(trim), 100.0),
        stopping_distance_from(formula(trim), 200.0),
    );
    for angle in [0.0, 6.0, 16.0] {
        let setup = wings_of(formula(trim), angle);
        println!(
            "wings at {angle:.0}°: top speed {:.0} km/h, holds {:.2} g at 180 km/h",
            top_speed(setup.clone()),
            grip_at(&setup, 180.0)
        );
    }
}

/// The supercharged 2.0S on the same body: quicker off the line and much faster on top
/// at the factory's wing angle, its top speed about where sixth runs out at the redline
/// (its peak power there; the 3.6 final drive suits it), its grip at 180 km/h a little
/// less for its 16 kg more.
#[test]
fn the_supercharged_formula_car_is_faster_on_top() {
    let (plain, blown) = (skerry(), formula("skerry.2-0s"));
    let (plain_top, blown_top) = (top_speed(plain.clone()), top_speed(blown.clone()));
    let (plain_go, blown_go) = (
        time_to_hundred(plain.clone()),
        time_to_hundred(blown.clone()),
    );
    println!(
        "2.0: 0-100 {plain_go:.1} s, {plain_top:.0} km/h; 2.0S: 0-100 {blown_go:.1} s, \
         {blown_top:.0} km/h"
    );
    assert!(blown_go < plain_go - 0.3, "{blown_go} against {plain_go} s");
    assert!((255.0..275.0).contains(&blown_top), "{blown_top} km/h");
    assert!(
        blown_top > plain_top + 20.0,
        "{blown_top} against {plain_top}"
    );
    let mass = blown.mass_with(0.0) - plain.mass_with(0.0);
    assert!((10.0..25.0).contains(&mass), "{mass} kg heavier");
    assert!(grip_at(&blown, 180.0) > grip_at(&plain, 180.0) - 0.15);
}

/// Its downforce equals its weight a little past 200 km/h: the wings and floor are the
/// size of a junior formula car's.
#[test]
fn the_formula_car_carries_its_weight_on_the_air_at_speed() {
    let setup = skerry();
    let speed = speed_of_its_own_weight(&setup);
    assert!((190.0..240.0).contains(&speed), "{speed} km/h");
    // The balance behind its weight's, but not far: it grows more stable as the air takes
    // over (see `the_formula_car_grows_more_stable_with_speed`) without pushing wide.
    let [front, rear] = setup.downforce([0.0, 0.0]);
    let balance = front / (front + rear);
    let weight = setup.front_weight_with(setup.tank.litres);
    assert!(
        (weight - 0.12..weight - 0.03).contains(&balance),
        "{balance} against {weight}"
    );
}

/// In a steady turn it understeers a little at any speed, and no less at 180 km/h than at
/// 120 as the downforce takes over: the rear tires never slip more than the fronts.
#[test]
fn the_formula_car_grows_more_stable_with_speed() {
    for trim in ["skerry.2-0", "skerry.2-0s"] {
        let setup = formula(trim);
        for asked in [0.6, 1.2] {
            let [mid, fast] = [120.0, 180.0].map(|kmh| {
                let b = circling(setup.clone(), kmh, asked, Air::CLEAR);
                println!("{trim} at {kmh} km/h, {asked} g: {b:?}");
                assert!(b.felt > 0.95 * asked, "{trim}: {b:?}");
                assert!(b.gradient > 0.03, "{trim} at {kmh} km/h oversteers: {b:?}");
                assert!(b.rear <= b.front, "{trim} at {kmh} km/h: {b:?}");
                b.gradient
            });
            assert!(
                fast > mid - 0.02,
                "{trim} at {asked} g: {mid} then {fast} °/g"
            );
        }
    }
}

/// Turning hard at speed (four fifths of what it holds), the steering held still: the
/// throttle opened in fourth, part way or all the way, or shut in fifth tightens its line
/// only a little and never swings the tail out.
#[test]
fn the_formula_car_keeps_its_line_on_and_off_the_throttle_at_speed() {
    for trim in ["skerry.2-0", "skerry.2-0s"] {
        let setup = formula(trim);
        for (kmh, gear, throttle) in [(150.0, 4, 0.6), (150.0, 4, 1.0), (180.0, 5, 0.0)] {
            let asked = 0.8 * grip_at(&setup, kmh);
            let (yaw, tail) = throttle_step(setup.clone(), kmh, asked, gear, throttle);
            println!(
                "{trim} at {kmh} km/h and {asked:.2} g in {gear}th, throttle to {throttle}: \
                 yaw up {:.0} %, tail out {tail:.2}°",
                100.0 * yaw
            );
            assert!(yaw < 0.2 && tail < 1.0, "{trim}: {yaw} up, {tail}° out");
        }
    }
}

/// It holds far more in a fast bend than in a slow one: the downforce grows with the
/// square of the speed while its weight stays the same.
#[test]
fn the_formula_car_holds_more_the_faster_it_goes() {
    let setup = skerry();
    let slow = grip_at(&setup, 60.0);
    let fast = grip_at(&setup, 180.0);
    println!("holds {slow:.2} g at 60 km/h, {fast:.2} g at 180");
    assert!((1.4..2.1).contains(&slow), "{slow} g at 60 km/h");
    assert!(fast > slow + 0.7, "{fast} g at 180 km/h");
}

/// Close behind another car its wings lose their air, the front's most: it holds less in a
/// fast bend.
#[test]
fn the_formula_car_holds_less_in_a_fast_bend_close_behind() {
    let setup = skerry();
    let kmh = 180.0;
    let air = behind_its_twin(&setup.hull, 2.0 * setup.hull.half.z, kmh / 3.6);
    let (clear, towed) = (grip_at(&setup, kmh), grip_in(&setup, kmh, air));
    println!("at {kmh} km/h holds {clear:.2} g alone, {towed:.2} g one length behind ({air:?})");
    assert!(towed < clear - 0.05, "{towed} g against {clear} g");
}

/// Its wings' angle trades grip in fast bends for top speed.
#[test]
fn the_wings_angle_trades_grip_for_top_speed() {
    let (flat, steep) = (with_wings(0.0), with_wings(16.0));
    let (flat_top, steep_top) = (top_speed(flat.clone()), top_speed(steep.clone()));
    let (flat_grip, steep_grip) = (grip_at(&flat, 180.0), grip_at(&steep, 180.0));
    println!(
        "wings flat: {flat_top:.0} km/h, {flat_grip:.2} g at 180; steep: {steep_top:.0} km/h, \
         {steep_grip:.2} g"
    );
    assert!(
        flat_top > steep_top + 20.0,
        "{flat_top} against {steep_top}"
    );
    assert!(
        steep_grip > flat_grip + 0.3,
        "{steep_grip} against {flat_grip}"
    );
}

/// Braking from 200 km/h takes well under four times the distance from 100 (as it would
/// on grip alone): the first, fast part stops harder.
#[test]
fn the_formula_car_brakes_hardest_at_speed() {
    let hundred = stopping_distance_from(skerry(), 100.0);
    let two_hundred = stopping_distance_from(skerry(), 200.0);
    println!("100-0 in {hundred:.1} m, 200-0 in {two_hundred:.1} m");
    assert!(
        two_hundred < 3.6 * hundred,
        "{two_hundred} against {hundred} m"
    );
}

/// Flat out on a smooth road the springs hold the floor off it under all that downforce,
/// lower than standing.
#[test]
fn the_floor_stays_off_the_road_at_top_speed() {
    let terrain = Terrain::flat();
    let mut car = Car::spawn_at(skerry(), &terrain, 0.0, 0.0, 0.0);
    let dt = 1.0 / CHASSIS_HZ as f32;
    for _ in 0..CHASSIS_HZ as usize {
        step_car(&mut car, &terrain, dt);
    }
    let standing = car.body.position.y;
    let top = 225.0 / 3.6;
    car.drivetrain
        .shift_to(&car.setup.engine, gear_for(&car.setup, top));
    car.rolling(top);
    car.knocks = 0.0;
    car.controls.throttle = 1.0;
    for _ in 0..3 * CHASSIS_HZ as usize {
        step_car(&mut car, &terrain, dt);
    }
    let lower = standing - car.body.position.y;
    let travel = car.corners.iter().map(|c| c.travel).fold(0.0, f32::max);
    println!("{lower:.3} m lower, wheels up {travel:.3} m");
    assert!(car.forward_speed() > 0.95 * top, "{}", car.forward_speed());
    assert!((0.005..0.05).contains(&lower), "{lower} m lower");
    assert_eq!(car.knocks, 0.0, "the floor touched");
}

/// Prints the formula car's balance in steady turns and when the throttle changes in one:
/// `cargo test --profile release-dev formula_car_balance -- --ignored --nocapture`.
#[test]
#[ignore]
fn formula_car_balance() {
    for trim in ["skerry.2-0", "skerry.2-0s"] {
        let setup = formula(trim);
        println!("{trim}:");
        for kmh in [60.0, 120.0, 180.0] {
            let limit = grip_at(&setup, kmh);
            for asked in [0.6, 1.2, 0.8 * limit] {
                let b = circling(setup.clone(), kmh, asked, Air::CLEAR);
                println!(
                    "{kmh:.0} km/h, {asked:.2} g (limit {limit:.2}): held {:.2} g, steer \
                     {:.2}°, slip front {:.2}° rear {:.2}°, body {:.2}°, K {:.2}°/g",
                    b.felt, b.steer, b.front, b.rear, b.body, b.gradient
                );
            }
        }
        for (kmh, gear) in [(120.0, 3), (150.0, 4), (180.0, 5)] {
            let limit = grip_at(&setup, kmh);
            for throttle in [1.0, 0.6, 0.0] {
                let (yaw, slip) = throttle_step(setup.clone(), kmh, 0.8 * limit, gear, throttle);
                println!(
                    "{kmh:.0} km/h in {gear}th at {:.2} g, throttle to {throttle}: yaw up {:.0} %, \
                     tail out {slip:.2}°",
                    0.8 * limit,
                    100.0 * yaw
                );
            }
        }
    }
}
