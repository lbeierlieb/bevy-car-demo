//! Cars with a supercharger fitted at a shop, driven through the gears by hand: more
//! torque than the stock clutch passes makes the clutch slip, and the car pulls on with
//! what the clutch passes (with a clutch pedal bound, and with the automatic clutch).

use bevy::prelude::default;

use super::{CHASSIS_HZ, step_car};
use crate::car::{Car, CarSetup, DriverInput};
use crate::catalogue::Shared;
use crate::terrain::Terrain;

const DT: f32 = 1.0 / CHASSIS_HZ as f32;

/// The catalogue's superchargers (the Roots blower is the one through the bonnet).
const ROOTS: &str = "turbocharger.roots-blower";
const CENTRIFUGAL: &str = "turbocharger.centrifugal-supercharger";

/// `trim` with `charger` fitted at a tuning shop, nothing else changed (its own ECU and
/// tune, its own clutch).
fn blown(catalogue: &Shared, trim: &str, charger: &str) -> CarSetup {
    crate::fitting::supercharged(catalogue, trim, charger, None).setup()
}

/// What a run from standing through the gears did.
#[derive(Debug)]
struct Run {
    /// Seconds to 100, 150 and 200 km/h (infinite: not reached).
    marks: [f32; 3],
    /// km/h at the end.
    speed: f32,
    /// How often the engine's speed turned round by more than `SWING` rpm from one step
    /// to the next, in gear on the gas (the two needles of a clutch driving and braking
    /// in turn), and the largest such turn (rpm).
    swings: usize,
    largest: f32,
    /// The most the engine turned faster than the gearbox's input in gear, on the gas
    /// with the clutch up (rpm): the clutch slipping.
    slipped: f32,
    /// The most torque the engine made (N·m), and what the clutch passes.
    torque: f32,
    clutch: f32,
    /// How worn the worst engine part is at the end, and whether it still runs.
    wear: f32,
    running: bool,
}

/// A turn of the engine's speed that counts as a swing (rpm a step, both ways).
const SWING: f32 = 40.0;
/// When the driver with a clutch pedal has let it up, pulling away (s).
const LAUNCH: f32 = 2.0;

/// From standing on flat ground through the gears for `seconds` at `throttle`, traction
/// control on, shifting up by hand 400 rpm short of the redline: with a clutch `pedal`
/// (floored for each shift's 0.3 s, let up over 1.5 s pulling away at 2500 rpm) or with shift
/// presses alone (the automatic clutch).
fn through_the_gears(setup: CarSetup, pedal: bool, throttle: f32, seconds: f32) -> Run {
    let terrain = Terrain::flat();
    let angle = -0.75 * std::f32::consts::PI;
    let mut car = Car::spawn_at(0, setup, &terrain, -480.0, -480.0, angle);
    car.warm_tires();
    car.parking_brake = false;
    let engine = car.setup.engine.clone();
    let shift_at = engine.redline_rpm() - 400.0;
    let mut run = Run {
        marks: [f32::INFINITY; 3],
        speed: 0.0,
        swings: 0,
        largest: 0.0,
        slipped: 0.0,
        torque: 0.0,
        clutch: engine.clutch_torque,
        wear: 0.0,
        running: true,
    };
    // Time left in a shift, time since the last one, and the last step's rpm and change.
    let (mut shifting, mut since) = (0.0f32, 0.0f32);
    let (mut last, mut change) = (car.drivetrain.rpm, 0.0f32);
    let mut time = 0.0;
    while time < seconds {
        let gear = car.drivetrain.gear;
        let mut input = DriverInput {
            steer: Some(crate::sim::steer_straight(&car, angle)),
            throttle,
            clutch: pedal.then_some(0.0),
            traction_control: true,
            abs: true,
            ..default()
        };
        if time < 0.5 {
            // Standing in first, the clutch floored.
            input.throttle = 0.0;
            input.clutch = pedal.then_some(1.0);
        } else if time < LAUNCH && pedal {
            // The clutch let up over the launch, the revs held near 2500 rpm.
            input.clutch = Some((LAUNCH - time) / (LAUNCH - 0.5));
            if car.drivetrain.rpm > 2500.0 {
                input.throttle = throttle.min(0.1);
            }
        }
        if shifting > 0.0 {
            shifting -= DT;
            input.throttle = 0.0;
            input.clutch = pedal.then_some(1.0);
        } else if time > LAUNCH
            && since > 0.6
            && car.drivetrain.rpm > shift_at
            && gear < engine.top_gear()
        {
            input.shift = 1;
            shifting = if pedal { 0.3 } else { 0.0 };
            since = 0.0;
            if pedal {
                input.throttle = 0.0;
                input.clutch = Some(1.0);
            }
        }
        car.drive(&input, DT);
        step_car(&mut car, &terrain, DT);
        time += DT;
        since += DT;
        let d = &car.drivetrain;
        let now = d.rpm - last;
        // In gear on the gas with the clutch up, the shift well over.
        if time > LAUNCH && shifting <= 0.0 && since > 0.6 && d.gear == gear {
            if now * change < 0.0 && now.abs() > SWING && change.abs() > SWING {
                run.swings += 1;
                run.largest = run.largest.max(now.abs());
            }
            let shares = engine.drive.shares();
            let wheels: f32 = (0..4).map(|i| shares[i] * car.corners[i].omega).sum();
            run.slipped = run.slipped.max(d.rpm - engine.rpm_in(d.gear, wheels));
            run.torque = run.torque.max(d.engine.torque(&engine.build, d.rpm));
        }
        (last, change) = (d.rpm, now);
        let speed = car.forward_speed() * 3.6;
        for (mark, at) in run.marks.iter_mut().zip([100.0, 150.0, 200.0]) {
            if speed >= at && !mark.is_finite() {
                *mark = time - 0.5;
            }
        }
    }
    run.speed = car.forward_speed() * 3.6;
    run.wear = car.drivetrain.engine.damage.worst(8);
    run.running = car.drivetrain.running;
    run
}

/// The user's car: the Harlow 5.0 with the six-speed manual, the Roots blower through its
/// bonnet, the stock ECU, nothing else changed. Blown, the V8 makes more torque than its
/// clutch passes (620 N·m), so floored the clutch slips. Driven with a clutch pedal it
/// then pulls on with what the clutch passes, the engine's speed never jumping back and
/// forth, and reaches 200 km/h about as soon as the stock car; at part throttle, under
/// what the clutch holds, it's the quicker car. The same with the automatic clutch.
#[test]
fn a_supercharged_harlow_pulls_on_through_its_slipping_clutch() {
    let catalogue = crate::catalogue::builtin();
    let stock = || CarSetup::of_trim(&catalogue, "harlow.5-0").unwrap();
    for pedal in [true, false] {
        let plain = through_the_gears(stock(), pedal, 1.0, 16.0);
        let charged = through_the_gears(blown(&catalogue, "harlow.5-0", ROOTS), pedal, 1.0, 16.0);
        println!("pedal {pedal}: stock {plain:?}\n  Roots blower {charged:?}");
        assert!(plain.torque < plain.clutch);
        assert!(
            charged.torque > charged.clutch,
            "{} N·m against the clutch's {}",
            charged.torque,
            charged.clutch
        );
        assert!(charged.slipped > 50.0, "slipped {} rpm", charged.slipped);
        for run in [&plain, &charged] {
            assert!(run.swings <= 6, "the revs swung {} times", run.swings);
            assert!(run.running);
        }
        assert!(
            charged.marks[2] < plain.marks[2] + 1.0 && charged.marks[2] < 15.0,
            "200 km/h in {} s against {}",
            charged.marks[2],
            plain.marks[2]
        );
    }
    let plain = through_the_gears(stock(), true, 0.7, 16.0);
    let charged = through_the_gears(blown(&catalogue, "harlow.5-0", ROOTS), true, 0.7, 16.0);
    println!("at 70 %: stock {plain:?}\n  Roots blower {charged:?}");
    assert!(charged.swings <= 6 && charged.marks[1] < plain.marks[1]);
}

/// The game drives a supercharged car exactly as the server does: its spec, read from the
/// wire and built on the maps that come with the game (a supercharger isn't on the
/// cylinder side, so nothing is baked or sent), steps to the bit like the server's own,
/// flat out with the clutch slipping. So the game's prediction and the server's car
/// don't take turns at different engine speeds.
#[test]
fn the_game_predicts_a_supercharged_car_as_the_server_drives_it() {
    use crate::net::wire::{decode_with, encode};
    let catalogue = crate::catalogue::builtin();
    let spec = crate::fitting::supercharged(&catalogue, "harlow.5-0", ROOTS, None);
    let read: crate::spec::CarSpec =
        decode_with(&encode(&spec), Some(&catalogue)).expect("reads back");
    let maps = read
        .stock_maps()
        .expect("the H50's maps come with the game");
    let terrain = Terrain::flat();
    let spawn = |setup: CarSetup| {
        let mut car = Car::spawn_at(0, setup, &terrain, -480.0, -480.0, 0.0);
        car.parking_brake = false;
        car
    };
    let mut server = spawn(spec.setup());
    let mut game = spawn(read.setup_with(maps));
    for i in 0..(8.0 / DT) as usize {
        let input = DriverInput {
            steer: Some(0.0),
            throttle: 1.0,
            // First, then third from 3 s on: floored there, the clutch slips.
            clutch: Some(if (360..400).contains(&i) { 1.0 } else { 0.0 }),
            shift: if i == 370 { 2 } else { 0 },
            traction_control: true,
            abs: true,
            ..default()
        };
        for car in [&mut server, &mut game] {
            car.drive(&input, DT);
            step_car(car, &terrain, DT);
        }
        if i % 120 == 119 {
            assert_eq!(
                crate::snapshot::save(&server),
                crate::snapshot::save(&game),
                "after {} s",
                (i + 1) / 120
            );
        }
    }
    assert_eq!(server.drivetrain.gear, 3);
    assert!(server.forward_speed() > 20.0);
}

/// A centrifugal supercharger is geared for the engine it goes on: the 1.6, the 5-litre
/// V8 and the 8-litre V10 all get a few tenths of a bar near the redline (the same
/// gearing on every engine gave the big ones a multiple: their bigger impellers' tips
/// ran that much faster), and on their own ECUs' tunes a while flat out there wears
/// next to nothing.
#[test]
fn a_centrifugal_supercharger_suits_small_and_big_engines() {
    use crate::physics::engine::{AMBIENT_PRESSURE, Engine};
    let catalogue = crate::catalogue::builtin();
    for trim in ["vireo.1-6", "harlow.5-0", "merrow.r80"] {
        let setup = blown(&catalogue, trim, CENTRIFUGAL);
        let build = &setup.engine.build;
        let rpm = 0.85 * setup.engine.redline_rpm();
        let mut engine = Engine::default();
        engine.airspeed = 40.0;
        for _ in 0..(20.0 / DT) as usize {
            engine.step(build, 1.0, rpm, true, DT);
        }
        let boost = (engine.boost_pressure - AMBIENT_PRESSURE) / 1e5;
        let wear = engine.damage.worst(build.hardware.cylinders as usize);
        println!("{trim} at {rpm:.0} rpm: {boost:.2} bar, wear {wear:.4}");
        assert!((0.2..0.7).contains(&boost), "{trim}: {boost} bar");
        assert!(wear < 0.02, "{trim}: wear {wear}");
    }
}

/// Every manual trim, stock and with each supercharger on its own ECU and clutch (a
/// factory turbo taken off), through the gears with a clutch pedal and with the
/// automatic clutch, flat out and at 70 %.
#[test]
#[ignore]
fn supercharged_cars_through_the_gears() {
    let catalogue = crate::catalogue::builtin();
    for trim in catalogue.trims.iter().map(|trim| trim.id.as_str()) {
        let stock = CarSetup::of_trim(&catalogue, trim).unwrap();
        if stock.engine.automatic.is_some() || stock.engine.build.hardware.carburettor.is_some() {
            continue;
        }
        for charger in [None, Some(ROOTS), Some(CENTRIFUGAL)] {
            let setup = || match charger {
                Some(charger) => blown(&catalogue, trim, charger),
                None => stock.clone(),
            };
            for (pedal, throttle) in [(true, 1.0), (true, 0.7), (false, 1.0)] {
                let run = through_the_gears(setup(), pedal, throttle, 25.0);
                println!(
                    "{trim:14} {:12} {} {:3.0} %: 100 {:5.1} s, 150 {:5.1} s, 200 {:5.1} s, \
                     {:3.0} km/h after 25 s, {:3} swings (largest {:4.0} rpm), slipped \
                     {:4.0} rpm, {:3.0} N·m on a {:3.0} N·m clutch, wear {:.3}{}",
                    charger.map_or("stock", |c| &c[13..25]),
                    if pedal { "pedal" } else { "auto " },
                    throttle * 100.0,
                    run.marks[0],
                    run.marks[1],
                    run.marks[2],
                    run.speed,
                    run.swings,
                    run.largest,
                    run.slipped,
                    run.torque,
                    run.clutch,
                    run.wear,
                    if run.running { "" } else { ", wrecked" },
                );
            }
        }
    }
}
