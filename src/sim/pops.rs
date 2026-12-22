//! Tires that pop: over-pressure (pumped up hard and run hot) or worn through to the
//! cords and on; and how a car rolls on a flat (`TireParams::flat`): lower on that corner,
//! gripping between a tire and a bare rim, rolling heavily, pulling to its side.

use super::handling::cornering_heat_with;
use super::{STEP, step_car};
use crate::car::{Car, CarSetup};
use crate::catalogue::tire;
use crate::maths;
use crate::physics::tire::BURST;
use crate::terrain::Terrain;

/// The Vireo as it leaves the factory on `compound` set to `pressure` (bar cold) all round.
fn hatch(compound: usize, pressure: f32) -> CarSetup {
    let factory = CarSetup::factory_in(&crate::catalogue::with_every_variant(), 0, 0);
    let mut build = factory.build.clone().on_compound(compound);
    build.pressure = [pressure; 2];
    CarSetup::new(build, factory.engine.parts, factory.engine.build)
}

/// `setup` round a 40 m circle at `share` of its grip for up to `seconds` (until a tire
/// pops): the highest hot pressure (bar) any tire had before, and when (s) the first
/// popped, if one did.
fn hard_cornering(setup: CarSetup, share: f32, seconds: f32) -> (f32, Option<f32>, Car) {
    let (mut highest, mut popped) = (0.0_f32, None);
    let car = cornering_heat_with(
        setup,
        40.0,
        share,
        seconds,
        |_| {},
        |t, car| {
            for (corner, axle) in car.corners.iter().zip(&car.setup.corners) {
                if corner.tread.popped() {
                    popped = popped.or(Some(t));
                } else if popped.is_none() {
                    highest = highest.max(axle.tire.pressure(&corner.tread));
                }
            }
        },
    );
    (highest, popped, car)
}

/// Pumped up to the most the alignment shop sets (3.5 bar cold), race tires driven hard
/// for minutes get hot enough to pop; at a normal pressure they never come near, even
/// hotter than driving gets them.
#[test]
fn over_pressure_pops_a_normal_pressure_never() {
    let (highest, popped, car) = hard_cornering(hatch(tire("race"), 3.5), 0.8, 400.0);
    println!("3.5 bar: {highest:.2} bar, popped at {popped:?} s");
    let at = popped.expect("pumped up hard and run hot, a tire pops");
    assert!(at > 60.0, "not at once: {at} s");
    assert!(highest > BURST - 0.05, "{highest}");
    assert!(car.corners.iter().any(|c| c.tread.popped()));
    crate::snapshot::assert_drives_on(&car, &Terrain::flat());
    for compound in [tire("street"), tire("race")] {
        let (highest, popped, _) = hard_cornering(hatch(compound, 2.5), 0.8, 300.0);
        println!("2.5 bar: {highest:.2} bar");
        assert!(popped.is_none() && highest < BURST - 0.8, "{highest}");
    }
    // Cooked far past anything driving does, a normal pressure stays under.
    let setup = hatch(tire("street"), 2.5);
    let cooked = |carcass| crate::physics::tire::Tread {
        carcass,
        ..Default::default()
    };
    assert!(!setup.front.tire.bursts(&cooked(200.0)));
    // A bare rim has nothing to pop.
    let rim = setup.build.wheels[0].rim.params(&setup.front.tire.compound);
    assert!(!rim.bursts(&cooked(1000.0)));
}

/// Worn through, a tire slides on its cords a while and then pops.
#[test]
fn worn_through_pops() {
    let (mut worn, mut popped) = (None, None);
    let start = |car: &mut Car| {
        for corner in &mut car.corners {
            corner.tread.set_wear(0.97);
        }
    };
    // Driven hard round the circle from nearly worn through.
    let car = cornering_heat_with(
        hatch(tire("street"), 2.2),
        40.0,
        0.85,
        300.0,
        start,
        |t, car| {
            for corner in &car.corners {
                if corner.tread.wear.iter().any(|&w| w >= 1.0) {
                    worn = worn.or(Some(t));
                }
                if corner.tread.popped() {
                    popped = popped.or(Some(t));
                }
            }
        },
    );
    println!("worn through at {worn:?} s, popped at {popped:?} s");
    let (worn, popped) = (worn.expect("worn through"), popped.expect("popped"));
    assert!(
        popped > worn + 3.0 && popped < worn + 120.0,
        "{worn} {popped}"
    );
    assert!(car.corners.iter().any(|c| c.tread.popped()));
}

/// `car` with the tires at `corners` popped.
fn flat_at(car: &mut Car, corners: &[usize]) {
    for &i in corners {
        car.corners[i].tread.cords = 1.0;
    }
}

/// The hatch pulling away floored for 3 s on its tires, on flat front tires and on bare
/// front rims: the speed it makes (m/s) and the most its front left tire grips (force over
/// load).
#[test]
fn a_flat_grips_between_a_tire_and_a_rim() {
    let launch = |setup: CarSetup, flat: bool| {
        let terrain = Terrain::flat();
        let mut car = Car::standing(setup, &terrain);
        if flat {
            flat_at(&mut car, &[0, 1]);
        }
        car.drivetrain.automatic = true;
        car.drivetrain.shift_to(&car.setup.engine, 1);
        car.controls.throttle = 1.0;
        let mut grip: f32 = 0.0;
        for _ in 0..(3.0 / STEP) as usize {
            step_car(&mut car, &terrain, STEP);
            if let Some(c) = car.corners[0].contact {
                grip = grip.max(maths::hypot(c.tire.fx, c.tire.fy) / c.load);
            }
        }
        (car.forward_speed(), grip)
    };
    let stock = CarSetup::named("vireo.1-6");
    let mut rims = stock.clone();
    for i in 0..2 {
        let rim = rims.build.wheels[0].rim;
        rims.corners[i].tire = rim.params(&rims.front.tire.compound);
    }
    let (tire, tire_grip) = launch(stock.clone(), false);
    let (flat, flat_grip) = launch(stock.clone(), true);
    let (rim, rim_grip) = launch(rims, false);
    println!(
        "3 s: {tire:.1} m/s on tires (grip {tire_grip:.2}), {flat:.1} on flats \
         ({flat_grip:.2}), {rim:.1} on rims ({rim_grip:.2})"
    );
    assert!(rim < flat && flat < tire, "{rim} {flat} {tire}");
    assert!(rim_grip < flat_grip && flat_grip < 0.7 * tire_grip);
    // It sits lower on its flats.
    let terrain = Terrain::flat();
    let settled = |flats: &[usize]| {
        let mut car = Car::standing(stock.clone(), &terrain);
        flat_at(&mut car, flats);
        for _ in 0..(2.0 / STEP) as usize {
            step_car(&mut car, &terrain, STEP);
        }
        car.body.position.y
    };
    let dropped = settled(&[]) - settled(&[0, 1]);
    println!("down {:.0} mm on its front flats", dropped * 1000.0);
    assert!(dropped > 0.02 && dropped < 0.08, "{dropped}");
}

/// Rolling in neutral from 20 m/s for 10 s on flat ground: the speed (m/s) left and
/// how far (m) it went to the left of where it pointed at the start, with the tires at
/// `flats` popped.
fn coast(flats: &[usize]) -> (f32, f32) {
    let terrain = Terrain::flat();
    let mut car = Car::standing(hatch(tire("street"), 2.2), &terrain);
    flat_at(&mut car, flats);
    car.drivetrain.gear = 0;
    car.rolling(20.0);
    let start = car.body.position;
    let left = car.body.rotation * bevy::math::Vec3::NEG_X;
    for _ in 0..(10.0 / STEP) as usize {
        step_car(&mut car, &terrain, STEP);
    }
    crate::snapshot::assert_drives_on(&car, &terrain);
    (car.forward_speed(), (car.body.position - start).dot(left))
}

/// A flat's rolling resistance slows a coasting car much faster, and a car with one pulls
/// to that side.
#[test]
fn a_flat_drags_and_pulls_to_its_side() {
    let (tires, straight) = coast(&[]);
    let (flats, _) = coast(&[0, 1, 2, 3]);
    let (_, left) = coast(&[0]);
    let (_, right) = coast(&[1]);
    println!(
        "10 s from 20 m/s: {tires:.1} m/s on tires, {flats:.1} on four flats; to the left \
         {straight:.1} m on tires, {left:.1} on a front left flat, {right:.1} on a front \
         right one"
    );
    assert!(20.0 - flats > 3.0 * (20.0 - tires), "{flats} {tires}");
    assert!(
        left > straight + 1.0 && right < straight - 1.0,
        "{left} {right}"
    );
}
