//! Intake pressure sensors and boost control: what an ECU makes of the pressure it reads, and
//! the boost it makes with a solenoid on the wastegate.

use super::{CHASSIS_HZ, step_car};
use crate::car::{Car, CarSetup};
use crate::physics::engine::ecu::{BOOST_MARGIN, Ecu, EcuModel, mismatches};
use crate::physics::engine::hardware::EngineHardware;
use crate::physics::engine::{AMBIENT_PRESSURE, Engine, EngineBuild};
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

/// With a 3 bar sensor and a boost control solenoid, `target` (Pa) asked for in every gear.
fn controlled(target: f32) -> CarSetup {
    let mut setup = harlow(EcuModel::PROGRAMMABLE, |h| {
        h.map_sensor = Some(300e3);
        h.boost_solenoid = true;
    });
    ask(&mut setup, |_| target);
    setup
}

/// Sets the ECU's boost targets (Pa) by gear.
fn ask(setup: &mut CarSetup, target: impl Fn(usize) -> f32) {
    let table = &mut setup.engine.build.ecu.boost.target;
    for i in 0..table.axis(0).len() {
        for j in 0..table.axis(1).len() {
            table.set_cell(&[i, j], target(j + 1));
        }
    }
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

fn gauge(engine: &Engine) -> f32 {
    engine.intake_pressure - AMBIENT_PRESSURE
}

/// Floored at a steady speed, boost control reaches what's asked for, overshoots little and
/// holds it without hunting.
#[test]
fn boost_control_holds_its_target() {
    let target = 145e3;
    let setup = controlled(target);
    for rpm in [3500.0, 4500.0, 5500.0] {
        let (mut most, mut reached) = (0.0f32, None);
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        floored(&setup.engine.build, rpm, 12.0, |t, engine| {
            let boost = gauge(engine);
            most = most.max(boost);
            if boost > 0.95 * target {
                reached.get_or_insert(t);
            }
            if t > 8.0 {
                (low, high) = (low.min(boost), high.max(boost));
            }
        });
        println!(
            "{rpm} rpm: target {:.2} bar, reached {reached:?} s, most {:.2}, holds {:.3} to {:.3}",
            target / 1e5,
            most / 1e5,
            low / 1e5,
            high / 1e5
        );
        assert!(reached.is_some_and(|t| t < 4.0), "{rpm} rpm: {reached:?}");
        assert!(most < target + 15e3, "{rpm} rpm: overshoots to {most}");
        assert!(high - low < 3e3, "{rpm} rpm: hunts {low} to {high}");
        assert!(
            (0.5 * (low + high) - target).abs() < 5e3,
            "{rpm} rpm: {low} to {high}"
        );
    }
}

/// What a tune asks for past what the solenoid can do, or the sensor can see, comes to no more
/// than those; asking for less than the spring makes changes nothing.
#[test]
fn boost_control_has_its_ends() {
    let most_of = |setup: &CarSetup| {
        let mut last = 0.0;
        floored(&setup.engine.build, 4500.0, 8.0, |_, engine| {
            last = gauge(engine)
        });
        last
    };
    let wild = controlled(crate::physics::engine::ecu::MOST_BOOST);
    let spring = wild.engine.build.hardware.turbo.unwrap().wastegate.spring;
    let boost = most_of(&wild);
    assert!(
        boost < 2.0 * spring + 25e3,
        "{boost} on a spring of {spring}"
    );
    let mut short = controlled(180e3);
    short.engine.build.hardware.map_sensor = Some(250e3);
    short.engine.build.ecu.sensor = 250e3;
    let boost = most_of(&short);
    let sees = 250e3 - AMBIENT_PRESSURE - BOOST_MARGIN;
    assert!((boost - sees).abs() < 5e3, "{boost}, sees {sees}");
    let bits = |setup: &CarSetup| {
        let mut all = Vec::new();
        floored(&setup.engine.build, 4500.0, 3.0, |_, engine| {
            all.push(engine.intake_pressure.to_bits())
        });
        all
    };
    let low = controlled(20e3);
    let mut none = low.clone();
    none.engine.build.hardware.boost_solenoid = false;
    assert_eq!(bits(&low), bits(&none));
}

/// Up through the gears, a target by gear is what each gear gets.
#[test]
fn boost_follows_the_gear() {
    let terrain = Terrain::flat();
    let mut setup = controlled(150e3);
    // (The spring's up to second, more from third.)
    ask(&mut setup, |gear| if gear < 3 { 0.0 } else { 150e3 });
    let mut car = Car::standing(setup, &terrain);
    car.traction_control = true;
    car.drivetrain.automatic = true;
    let mut most = [0.0f32; 8];
    for _ in 0..(25 * CHASSIS_HZ as usize) {
        car.controls.throttle = 1.0;
        car.controls.steer = super::steer_straight(&car, crate::car::STANDING_YAW);
        step_car(&mut car, &terrain, DT);
        let gear = car.drivetrain.gear.max(0) as usize;
        if car.drivetrain.engine.throttle > 0.9 {
            most[gear] = most[gear].max(gauge(&car.drivetrain.engine));
        }
    }
    println!("most by gear {most:?}");
    assert!(
        most[2] < 125e3 && most[3] > 140e3 && most[3] < 165e3,
        "{most:?}"
    );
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
    let mut setup = controlled(145e3);
    assert_eq!(said(&setup), "");
    setup.engine.build.hardware.boost_solenoid = false;
    assert!(said(&setup).contains("no boost control solenoid"));
    setup.engine.build.hardware.map_sensor = Some(250e3);
    assert!(said(&setup).contains("told of"));
    setup.engine.build.hardware.map_sensor = None;
    assert!(said(&setup).contains("guesses"));
    let mut stock = CarSetup::of_trim(&catalogue, "harlow.2-3t").unwrap();
    stock.engine.build.hardware.boost_solenoid = true;
    stock.engine.build.hardware.wideband = true;
    let said = said(&stock);
    assert!(
        said.contains("doesn't drive a boost") && said.contains("wideband"),
        "{said}"
    );
}
