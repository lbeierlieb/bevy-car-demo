//! Cars with a supercharger fitted at a shop, driven through the gears by hand: more
//! torque than the stock clutch passes makes the clutch slip, and the car pulls on with
//! what the clutch passes (with a clutch pedal bound, and with the automatic clutch).

use bevy::prelude::default;

use super::{CHASSIS_HZ, step_car};
use crate::car::{Car, CarSetup, DriverInput};
use crate::catalogue::Shared;
use crate::terrain::Terrain;

const DT: f32 = 1.0 / CHASSIS_HZ as f32;

/// The catalogue's superchargers (the Roots blower is the one through the bonnet): the H
/// family's Roots blower (on the Harlow's V8) and the centrifugal one, for any engine.
const ROOTS: &str = "h.roots-blower";
const CENTRIFUGAL: &str = "turbocharger.centrifugal-supercharger";

/// The Roots blower made for `trim`'s engine family: `<f>.roots-blower`.
fn roots_of(catalogue: &Shared, trim: &str) -> String {
    let setup = CarSetup::of_trim(catalogue, trim).unwrap();
    let family = &catalogue.families[setup.engine.parts.family].name;
    let prefix = family.chars().next().unwrap_or('x').to_ascii_lowercase();
    format!("{prefix}.roots-blower")
}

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
    let mut car = Car::standing(setup, &terrain);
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
            steer: Some(crate::sim::steer_straight(&car, crate::car::STANDING_YAW)),
            throttle,
            clutch: pedal.then_some(0.0),
            traction_control: true,
            abs: true,
            ..DriverInput::for_car(&car)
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
            input = input.shifting(1);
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
        let mut car = Car::spawn_at(setup, &terrain, -480.0, -480.0, 0.0);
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
            traction_control: true,
            abs: true,
            ..default()
        }
        .shifting(if i >= 370 { 2 } else { 0 });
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
/// factory turbo taken off; a factory supercharger replaced), through the gears with a clutch pedal and with the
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
        // (The Roots blower only where the chassis has a bonnet with a cut-out for it.)
        let chassis = trim.split('.').next().unwrap_or_default();
        let cut_out = crate::items::by_id(&catalogue, &format!("{chassis}.bonnet.cut-out"));
        let roots = roots_of(&catalogue, trim);
        for charger in [None, Some(roots.as_str()), Some(CENTRIFUGAL)] {
            if charger == Some(roots.as_str()) && cut_out.is_none() {
                continue;
            }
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
                    charger.map_or("stock", |c| if c == roots {
                        "Roots"
                    } else {
                        "centrifugal"
                    }),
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

/// The Skerry's K20R with the centrifugal kit and the large intercooler, on 440 cc/min
/// injectors, at its own compression and lower: boost, torque, power, knock and the knock
/// control's retard flat out across the revs, and the wear after 20 s at 85 % and 100 %
/// of the redline. For choosing the factory supercharged version's compression.
#[test]
#[ignore]
fn a_supercharged_k20r_by_compression() {
    use crate::catalogue::{INJECTORS, INTERCOOLER, SUPERCHARGER, injectors_part};
    use crate::physics::engine::parts::Parts;
    use crate::physics::engine::{AMBIENT_PRESSURE, Engine, EngineBuild};
    let catalogue = crate::catalogue::builtin();
    let mut parts = Parts::factory_in(&catalogue, "K20R").expect("the K20R");
    let slot = &catalogue.slots[SUPERCHARGER];
    let charger = (slot.parts.iter())
        .position(|part| part.name == "Centrifugal supercharger")
        .expect("the centrifugal supercharger");
    parts.chosen[SUPERCHARGER] = charger;
    parts.chosen[INTERCOOLER] = crate::catalogue::LARGE_INTERCOOLER;
    parts.chosen[INJECTORS] = injectors_part("440 cc/min");
    let model = parts.ecu_model();
    for compression in [11.5, 10.5, 10.0] {
        let mut hardware = parts.hardware();
        hardware.compression_ratio = compression;
        let redline = hardware.redline();
        let build = EngineBuild::new(hardware, model);
        let run = |rpm: f32, seconds: f32| {
            let mut engine = Engine::default();
            engine.airspeed = 40.0;
            for _ in 0..(seconds / DT) as usize {
                engine.step(&build, 1.0, rpm, true, DT);
            }
            engine
        };
        println!("{compression:.1}:1, redline {redline:.0} rpm");
        let mut peak = (0.0, 0.0f32);
        for rpm in (3000..=8500).step_by(500).map(|rpm| rpm as f32) {
            let engine = run(rpm, 3.0);
            let torque = engine.torque(&build, rpm);
            let cycle = engine.cycle(&build, rpm);
            if torque > peak.1 {
                peak = (rpm, torque);
            }
            println!(
                "  {rpm:5.0} rpm: {:.2} bar, {:3.0} °C, {torque:3.0} N·m, {:3.0} kW, knock \
                 {:.1}°, retard {:.1}°, λ {:.2}",
                (engine.boost_pressure - AMBIENT_PRESSURE) / 1e5,
                engine.charge_temperature - 273.15,
                torque * rpm * std::f32::consts::TAU / 60.0 / 1e3,
                cycle.knock,
                engine.actuators.retard,
                cycle.lambda,
            );
        }
        println!("  peak {:.0} N·m at {:.0} rpm", peak.1, peak.0);
        for share in [0.85, 1.0] {
            let engine = run(share * redline, 20.0);
            let wear = engine.damage.worst(4);
            println!("  20 s at {:.0} rpm: wear {wear:.4}", share * redline);
        }
    }
}
