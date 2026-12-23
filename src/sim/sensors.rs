//! Intake pressure sensors: what an ECU makes of the pressure it reads.

use super::{CHASSIS_HZ, step_car};
use crate::car::{Car, CarSetup};
use crate::physics::engine::ecu::{Ecu, EcuModel, mismatches};
use crate::physics::engine::hardware::EngineHardware;
use crate::physics::engine::{Engine, EngineBuild};
use crate::terrain::Terrain;

const DT: f32 = 1.0 / CHASSIS_HZ as f32;

/// The Harlow 2.3 Turbo's engine with its hardware changed, an ECU of `model` calibrated on it.
/// Its rods, head gasket and charge pipes take more boost than the factory's (whose rods break).
fn harlow(model: EcuModel, change: impl Fn(&mut EngineHardware)) -> CarSetup {
    let mut setup = CarSetup::of_trim(&crate::catalogue::builtin(), "harlow.2-3t").unwrap();
    let build = &mut setup.engine.build;
    build.hardware.bottom_end.rod_strength *= 2.0;
    build.hardware.head_gasket *= 2.0;
    build.hardware.intake.holds = [1e6; 2];
    change(&mut build.hardware);
    build.ecu = Ecu::calibrated(&build.hardware, &build.maps, 95.0, model);
    setup
}

/// The engine floored at `rpm` from idling along at part throttle, for `seconds`: each step's.
fn floored(build: &EngineBuild, rpm: f32, seconds: f32, mut each: impl FnMut(f32, &Engine)) {
    let mut engine = Engine::default();
    for _ in 0..(2 * CHASSIS_HZ as usize) {
        engine.step(build, 0.2, rpm, true, DT);
    }
    for step in 1..=(seconds * CHASSIS_HZ as f32) as usize {
        engine.step(build, 1.0, rpm, true, DT);
        each(step as f32 * DT, &engine);
    }
}

/// More boost than the intake pressure sensor reads: its reading sticks, the engine runs lean,
/// knocks and wears; the same engine with a sensor that reads it runs as it should.
#[test]
fn past_its_sensor_an_engine_runs_lean() {
    let run = |range: f32| {
        let mut setup = harlow(EcuModel::PROGRAMMABLE, |h| {
            h.map_sensor = Some(range);
            h.knock_sensor = false;
        });
        // The wastegate set to open later, the ECU as it was.
        let hardware = &mut setup.engine.build.hardware;
        hardware.turbo.as_mut().unwrap().wastegate.spring = 160e3;
        let (mut lambda, mut knock, mut reads, mut map) = (0.0f32, 0.0f32, 0.0, 0.0);
        let mut wear = [0.0; 2];
        floored(&setup.engine.build, 4500.0, 10.0, |t, engine| {
            if t > 3.0 {
                lambda = lambda.max(engine.exhaust_lambda);
                knock = knock.max(engine.knock);
            }
            (reads, map) = (engine.ecu_reads(), engine.intake_pressure);
            let worst = engine.damage.cylinders.iter().map(|c| c.piston);
            wear = [worst.fold(0.0, f32::max), engine.damage.head_gasket];
        });
        println!(
            "{:.2} bar sensor: {:.0} kPa read as {:.0}, λ {lambda:.2}, knock {knock:.1}°, \
             after 10 s flat out piston {:.2e} gasket {:.2e}",
            range / 1e5,
            map / 1e3,
            reads / 1e3,
            wear[0],
            wear[1]
        );
        (lambda, knock, wear[0], reads, map)
    };
    let right = run(400e3);
    let stuck = run(250e3);
    assert!(stuck.4 > 255e3 && stuck.3 == 250e3, "{stuck:?}");
    assert!(stuck.0 > right.0 + 0.03, "{stuck:?} {right:?}");
    // Far past it: a sensor that hardly sees boost.
    let blind = run(200e3);
    assert!(
        blind.0 > stuck.0 && blind.1 > right.1 && blind.2 > right.2,
        "{blind:?}"
    );
}

/// Told of another sensor than the one fitted, the ECU gets the mixture wrong everywhere: too
/// lean taking it for one that reads less far, too rich for one that reads further.
#[test]
fn a_sensor_the_ecu_isnt_told_of_reads_wrong() {
    let lambda = |told: f32| {
        let mut setup = harlow(EcuModel::PROGRAMMABLE, |h| h.map_sensor = Some(300e3));
        setup.engine.build.ecu.sensor = told;
        let mut last = 0.0;
        floored(&setup.engine.build, 3000.0, 6.0, |_, engine| {
            last = engine.exhaust_lambda
        });
        last
    };
    let (less, right, more) = (lambda(250e3), lambda(300e3), lambda(400e3));
    println!("told less {less:.2}, right {right:.2}, more {more:.2}");
    assert!(
        less > right + 0.05 && more < right - 0.05,
        "{less} {right} {more}"
    );
}

/// Without an intake pressure sensor the engine still starts and idles: the ECU guesses.
#[test]
fn without_a_pressure_sensor_it_still_runs() {
    let terrain = Terrain::flat();
    for trim in ["harlow.2-3t", "tessel.2-0"] {
        let mut setup = CarSetup::of_trim(&crate::catalogue::builtin(), trim).unwrap();
        setup.engine.build.hardware.map_sensor = None;
        let mut car = Car::standing(setup, &terrain);
        for _ in 0..(10 * CHASSIS_HZ as usize) {
            step_car(&mut car, &terrain, DT);
        }
        assert!(car.drivetrain.running, "{trim} idles");
        car.drivetrain.automatic = true;
        for _ in 0..(8 * CHASSIS_HZ as usize) {
            car.controls.throttle = 0.5;
            step_car(&mut car, &terrain, DT);
        }
        assert!(car.forward_speed() > 8.0, "{trim}: {}", car.forward_speed());
    }
}

/// No factory car has anything to say about its ECU and sensors; what's missing or doesn't
/// match is told.
#[test]
fn mismatches_are_told() {
    let catalogue = crate::catalogue::builtin();
    for trim in &catalogue.trims {
        let setup = CarSetup::of_trim(&catalogue, &trim.id).unwrap();
        let build = &setup.engine.build;
        let said = mismatches(&build.hardware, &build.ecu, "ECU");
        assert!(said.is_empty(), "{}: {said:?}", trim.id);
    }
    let said = |setup: &CarSetup| {
        let build = &setup.engine.build;
        mismatches(&build.hardware, &build.ecu, "ECU").join(" ")
    };
    let mut setup = harlow(EcuModel::PROGRAMMABLE, |h| h.map_sensor = Some(300e3));
    assert_eq!(said(&setup), "");
    setup.engine.build.hardware.map_sensor = Some(250e3);
    assert!(said(&setup).contains("told of"));
    setup.engine.build.hardware.map_sensor = None;
    assert!(said(&setup).contains("guesses"));
    let mut stock = CarSetup::of_trim(&catalogue, "harlow.2-3t").unwrap();
    stock.engine.build.hardware.wideband = true;
    let said = said(&stock);
    assert!(said.contains("wideband"), "{said}");
}
