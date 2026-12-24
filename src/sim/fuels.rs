//! Petrol with ethanol in it, in cars made for it and in cars that aren't.

use super::cooling::with;
use super::{CHASSIS_HZ, step_car};
use crate::car::{Car, CarSetup};
use crate::physics::engine::ecu::EcuModel;
use crate::physics::engine::hardware::EngineHardware;
use crate::physics::engine::{AMBIENT_PRESSURE, Engine, EngineBuild, suits};
use crate::physics::fuel::{Fuel, Grade, share_label};
use crate::terrain::Terrain;

const DT: f32 = 1.0 / CHASSIS_HZ as f32;

/// Pump petrol with E85 in it up to `ethanol`.
fn mixed(ethanol: f32) -> Grade {
    Grade {
        octane: 95.0 + 9.0 * ethanol / 0.85,
        ethanol,
    }
}

/// The engine at `rpm` with the throttle at `throttle`, `seconds` after idling along.
fn run(build: &EngineBuild, rpm: f32, throttle: f32, seconds: f32) -> Engine {
    let mut engine = Engine::default();
    for step in 0..((2.0 + seconds) / DT) as usize {
        let throttle = if step < 240 { 0.1 } else { throttle };
        engine.step(build, throttle, rpm, true, DT);
    }
    engine
}

/// The engine of `trim` with `ethanol` in its fuel.
fn engine_of(trim: &str, ethanol: f32) -> EngineBuild {
    let mut build = with(trim, &[]).engine.build;
    build.fuel = mixed(ethanol);
    build
}

/// Prints cars' engines flat out over their revs on fuels with more and more ethanol, in their cars
/// (`MEASURE`: the trims with that in their id), then their 0 to 100 km/h: `cargo test --profile
/// release-dev fuel_figures -- --ignored --nocapture`.
#[test]
#[ignore]
fn fuel_figures() {
    let only = std::env::var("MEASURE").unwrap_or("pipit.1-6-r4".into());
    let catalogue = crate::catalogue::builtin();
    for trim in catalogue.trims.iter().filter(|t| t.id.contains(&only)) {
        for ethanol in [0.0, 0.4, 0.85] {
            println!("{} on {}", trim.id, share_label(ethanol));
            let build = &engine_of(&trim.id, ethanol);
            let mut rpm = 1500.0;
            let (mut power, mut torque) = ((0.0f32, 0.0), (0.0f32, 0.0));
            while rpm < build.ecu.rev_limit {
                let engine = run(build, rpm, 1.0, 10.0);
                let cycle = engine.cycle(build, rpm);
                let hardware = &build.hardware;
                let made = engine.torque(build, rpm);
                let watts = made * rpm * std::f32::consts::PI / 30.0;
                power = if watts > power.0 { (watts, rpm) } else { power };
                torque = if made > torque.0 { (made, rpm) } else { torque };
                println!(
                    "{rpm:5.0} rpm {made:4.0} N·m {:4.0} kW boost {:5.2} spark {:5.1}° (−{:.1}°, knock \
                     {:.2}°) λ {:.2} charge {:3.0} °C coolant {:3.0} egt {:4.0} | injectors {:3.0} % \
                     pump {:3.0} % direct {:3.0}/{:3.0} % | gasket {:.2} rod {:.2} turbo {:.2} duty {:.2}",
                    watts / 1e3,
                    (engine.boost_pressure - AMBIENT_PRESSURE) / 1e5,
                    engine.actuators.spark,
                    engine.actuators.retard,
                    cycle.knock,
                    cycle.lambda,
                    engine.charge_temperature - 273.15,
                    engine.thermal.coolant - 273.15,
                    cycle.collector_temperature - 273.15,
                    crate::physics::engine::hardware::duty(engine.actuators.pulse, rpm) * 100.0,
                    engine.fed(build, rpm).map_or(0.0, |feed| feed.of_limit()) * 100.0,
                    (engine.fed_directly(build, rpm)).map_or(0.0, |feed| feed.of_limit()) * 100.0,
                    (engine.fed_directly(build, rpm)).map_or(0.0, |feed| feed.of_window) * 100.0,
                    engine.peak_pressure / hardware.head_gasket,
                    hardware.rod_load(rpm, engine.peak_pressure),
                    (hardware.turbo).map_or(0.0, |turbo| engine.turbo_speed / turbo.max_speed()),
                    engine.actuators.boost_duty,
                );
                rpm += 500.0;
            }
            println!(
                "    {:.0} kW at {:.0}, {:.0} N·m at {:.0}, 0-100 {:.2} s",
                power.0 / 1e3,
                power.1,
                torque.0,
                torque.1,
                to_hundred(&with(&trim.id, &[]), mixed(ethanol))
            );
        }
    }
}

/// Seconds to 100 km/h on `fuel`, shifting by itself.
fn to_hundred(setup: &CarSetup, fuel: Grade) -> f32 {
    let terrain = Terrain::flat();
    let mut car = Car::standing(setup.clone(), &terrain);
    car.fuel = Fuel::with(0.5 * car.setup.tank.litres, fuel);
    car.traction_control = true;
    car.drivetrain.automatic = true;
    for step in 0..(40 * CHASSIS_HZ as usize) {
        car.controls.throttle = 1.0;
        car.controls.steer = super::steer_straight(&car, crate::car::STANDING_YAW);
        step_car(&mut car, &terrain, DT);
        if car.forward_speed() > 100.0 / 3.6 {
            return step as f32 * DT;
        }
    }
    f32::NAN
}

/// An engine whose ECU knows only petrol, on fuel with ethanol: at full throttle it runs lean, the
/// leaner the more is in it, and makes less; at part throttle its lambda sensor makes up for a little
/// of it, not for E85.
#[test]
fn an_ecu_that_knows_petrol_runs_lean_on_ethanol() {
    let rpm = 4000.0;
    let flat_out = |ethanol: f32| {
        let build = engine_of("vireo.1-6", ethanol);
        let engine = run(&build, rpm, 1.0, 5.0);
        (engine.cycle(&build, rpm).lambda, engine.torque(&build, rpm))
    };
    let [petrol, e40, e85] = [0.0, 0.4, 0.85].map(flat_out);
    println!("λ and torque: {petrol:?}, E40 {e40:?}, E85 {e85:?}");
    assert!((0.8..0.95).contains(&petrol.0));
    assert!((1.1..1.2).contains(&(e40.0 / petrol.0)));
    assert!((1.35..1.5).contains(&(e85.0 / petrol.0)));
    assert!(e85.1 < 0.9 * petrol.1);
    let cruising = |ethanol: f32| run(&engine_of("vireo.1-6", ethanol), 3000.0, 0.15, 20.0);
    let e30 = cruising(0.3);
    assert!((0.95..1.05).contains(&e30.exhaust_lambda), "{e30:?}");
    assert!(e30.actuators.trim > 0.08, "{}", e30.actuators.trim);
    assert!(cruising(0.85).exhaust_lambda > 1.05);
}

/// Torque comes of the air and the mixture, not of the fuel's weight: an engine fuelled right for E85
/// makes about what it makes on petrol, and burns about 1.4 times as many litres for it.
#[test]
fn the_right_mixture_of_either_makes_about_the_same() {
    let rpm = 4000.0;
    let [petrol, e85] = [0.0, 0.85].map(|ethanol| {
        let mut build = engine_of("vireo.1-6", ethanol);
        // (Fuelled for what it's on, by injectors big enough, without a pump to run out.)
        let blend = crate::physics::fuel::Blend::of(ethanol);
        let more = blend.volume() * blend.density / crate::physics::fuel::DENSITY / blend.passes;
        let injectors = build.hardware.injectors.as_mut().unwrap();
        injectors.flow *= 2.0 * more;
        build.ecu.injectors.flow *= 2.0;
        build.hardware.fuel_pump = None;
        let engine = run(&build, rpm, 1.0, 5.0);
        let cycle = engine.cycle(&build, rpm);
        let litres = cycle.fuel / blend.density;
        (cycle.lambda, engine.torque(&build, rpm), litres)
    });
    println!("λ, torque and litres a cycle: {petrol:?}, E85 {e85:?}");
    assert!((e85.0 / petrol.0 - 1.0).abs() < 0.04);
    assert!((0.99..1.08).contains(&(e85.1 / petrol.1)));
    assert!((1.33..1.5).contains(&(e85.2 / petrol.2)));
}

/// The B16T on injectors for E85, with a boost control solenoid and a flex fuel sensor, and an ECU of
/// `model` calibrated on it.
fn flexible(model: EcuModel) -> EngineBuild {
    let mut hardware = EngineHardware::turbo();
    hardware.bottom_end.rod_strength *= 1.6;
    hardware.head_gasket *= 1.2;
    hardware.map_sensor = Some(300e3);
    // (Boost enough to be held by knock on petrol.)
    hardware.turbo.as_mut().unwrap().wastegate.spring = 0.9e5;
    hardware.knock_sensor = true;
    hardware.boost_solenoid = true;
    hardware.flex_sensor = true;
    hardware.injectors.as_mut().unwrap().flow = 600.0;
    EngineBuild::new(hardware, model)
}

fn on(build: &EngineBuild, ethanol: f32) -> EngineBuild {
    EngineBuild {
        fuel: mixed(ethanol),
        ..build.clone()
    }
}

/// An ECU that reads a flex fuel sensor injects right for any mix, and asks for more boost and spark
/// the more ethanol there is; on petrol it's as if there were no sensor, to the bit.
#[test]
fn a_flex_fuel_sensor_makes_the_most_of_any_mix() {
    let build = flexible(EcuModel::PROGRAMMABLE);
    let rpm = 4500.0;
    let made = [0.0, 0.2, 0.4, 0.6, 0.85].map(|ethanol| {
        let build = on(&build, ethanol);
        let engine = run(&build, rpm, 1.0, 10.0);
        let cycle = engine.cycle(&build, rpm);
        let aims = build.ecu.maps_on(0).1.get(&[rpm, engine.actuators.reads]);
        let torque = engine.torque(&build, rpm);
        let boost = engine.boost_pressure - AMBIENT_PRESSURE;
        println!(
            "{}: {torque:.0} N·m, {:.2} bar, spark {:.1}°, λ {:.3} for {aims:.3}, knock {:.1}° and {:.1}° taken back",
            share_label(ethanol),
            boost / 1e5,
            engine.actuators.spark,
            cycle.lambda,
            engine.knock,
            engine.actuators.retard,
        );
        assert!((cycle.lambda / aims - 1.0).abs() < 0.03, "λ {}", cycle.lambda);
        assert!(engine.knock + engine.actuators.retard < 0.5);
        (torque, boost)
    });
    for pair in made.windows(2) {
        assert!(pair[1].0 > pair[0].0 && pair[1].1 > pair[0].1);
    }
    assert!(made[4].0 > 1.15 * made[0].0);
    let mut without = build.clone();
    without.hardware.flex_sensor = false;
    let [with, without] = [&build, &without].map(|build| run(build, rpm, 1.0, 5.0));
    assert_eq!(format!("{with:?}"), format!("{without:?}"));
}

/// A tune for E85 with nothing to tell the ECU of petrol in the tank: it runs rich, and with the spark E85
/// allows it knocks; one for petrol on E85 runs lean. Both are said beforehand (`suits`, `ecu::mismatches`).
#[test]
fn a_tune_for_the_other_fuel_runs_wrong() {
    let mut build = flexible(EcuModel::PROGRAMMABLE);
    build.hardware.flex_sensor = false;
    let rpm = 3500.0;
    let lean = run(&on(&build, 0.85), rpm, 1.0, 5.0);
    let petrol = run(&build, rpm, 1.0, 5.0);
    assert!(lean.exhaust_lambda > 1.3 * petrol.exhaust_lambda);
    let (bad, says) = suits::say(&build, mixed(0.85));
    assert!(bad && says.contains("lean"), "{says}");
    assert!(!suits::say(&build, mixed(0.0)).0);
    build.ecu.flex.ethanol = 0.85;
    let told = crate::physics::engine::ecu::mismatches(&build.hardware, &build.ecu, "the ECU");
    assert!(told.iter().any(|says| says.contains("E85")), "{told:?}");
    let rich = run(&build, rpm, 1.0, 5.0);
    assert!(rich.exhaust_lambda < 0.8 * petrol.exhaust_lambda);
    assert!(suits::say(&build, mixed(0.0)).0);
    assert!(!suits::say(&build, mixed(0.85)).0);
    // (A tuner's: more than the factory's, and well within what E85 takes. The far too rich mixture
    // hides less than that on petrol.)
    let spark = &mut build.ecu.spark;
    let axes = [0, 1].map(|n| spark.axis(n).to_vec());
    for (i, &r) in axes[0].iter().enumerate() {
        for (j, &map) in axes[1].iter().enumerate() {
            spark.set_cell(&[i, j], spark.get(&[r, map]) + 14.0);
        }
    }
    let [petrol, e85] = [0.0, 0.85].map(|ethanol| {
        let build = on(&build, ethanol);
        let engine = run(&build, rpm, 1.0, 5.0);
        engine.knock + engine.actuators.retard
    });
    println!("14° more: {petrol:.1}° of knock on petrol, {e85:.1}° on E85");
    assert!(petrol > 2.0 && e85 < 1.0);
}

/// An ECU that doesn't read the sensor makes nothing of it.
#[test]
fn a_flex_fuel_sensor_needs_an_ecu_that_reads_it() {
    let model = EcuModel {
        flex: false,
        ..EcuModel::PROGRAMMABLE
    };
    let build = flexible(model);
    let engine = run(&on(&build, 0.85), 3500.0, 1.0, 5.0);
    assert_eq!(engine.actuators.ethanol, 0.0);
    assert!(engine.exhaust_lambda > 1.1);
    let told = crate::physics::engine::ecu::mismatches(&build.hardware, &build.ecu, "the ECU");
    assert!(told.iter().any(|says| says.contains("flex")), "{told:?}");
}

/// What `trim` goes through in `seconds` flat out from standing on `ethanol`, shifting by itself.
#[derive(Debug, Default)]
struct Drive {
    /// The highest of each: coolant, charge (°C), exhaust metal (°C), and how far knock control took the
    /// spark back (degrees).
    coolant: f32,
    charge: f32,
    metal: f32,
    retard: f32,
    /// How far the boost swings in the last ten seconds, in top gear (bar).
    swings: f32,
    /// What it did to the clutch, the turbo and the worst cylinder.
    clutch: f32,
    turbo: f32,
    cylinder: f32,
    top_speed: f32,
}

fn flat_out(trim: &str, ethanol: f32, seconds: f32) -> Drive {
    let terrain = Terrain::flat();
    let mut car = Car::standing(with(trim, &[]), &terrain);
    car.fuel = Fuel::with(car.setup.tank.litres, mixed(ethanol));
    car.traction_control = true;
    car.drivetrain.automatic = true;
    let mut went = Drive::default();
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    let steps = (seconds * CHASSIS_HZ as f32) as usize;
    for step in 0..steps {
        car.controls.throttle = 1.0;
        car.controls.steer = super::steer_straight(&car, crate::car::STANDING_YAW);
        step_car(&mut car, &terrain, DT);
        let engine = &car.drivetrain.engine;
        went.coolant = went.coolant.max(engine.thermal.coolant - 273.15);
        went.charge = went.charge.max(engine.charge_temperature - 273.15);
        went.metal = went.metal.max(engine.exhaust_metal - 273.15);
        went.retard = went.retard.max(engine.actuators.retard);
        went.top_speed = went.top_speed.max(car.forward_speed() * 3.6);
        if steps - step < 10 * CHASSIS_HZ as usize {
            low = low.min(engine.boost_pressure);
            high = high.max(engine.boost_pressure);
        }
    }
    let damage = &car.drivetrain.engine.damage;
    went.swings = (high - low) / 1e5;
    went.clutch = car.drivetrain.clutch_wear;
    went.turbo = damage.turbo;
    went.cylinder = (damage.cylinders.iter()).fold(0.0, |worst, c| worst.max(c.piston).max(c.rod));
    went
}

/// Litres in 100 km at a steady 100 km/h.
fn cruising(trim: &str, ethanol: f32) -> f32 {
    let terrain = Terrain::flat();
    let mut car = Car::standing(with(trim, &[]), &terrain);
    car.fuel = Fuel::with(car.setup.tank.litres, mixed(ethanol));
    car.drivetrain.automatic = true;
    let mut from = (0.0, 0.0);
    for step in 0..(90 * CHASSIS_HZ as usize) {
        if step == 40 * CHASSIS_HZ as usize {
            from = (car.fuel.burnt, car.fuel.distance);
        }
        let off = 100.0 / 3.6 - car.forward_speed();
        car.controls.throttle = (0.3 * off + 0.15).clamp(0.0, 1.0);
        car.controls.steer = super::steer_straight(&car, crate::car::STANDING_YAW);
        step_car(&mut car, &terrain, DT);
    }
    ((car.fuel.burnt - from.0) / (car.fuel.distance - from.1) * 1e5) as f32
}

/// Prints what cars go through on petrol, E40 and E85 (`MEASURE` as in `fuel_figures`).
#[test]
#[ignore]
fn fuel_drives() {
    let only = std::env::var("MEASURE").unwrap_or("vireo.1-6-tx".into());
    let catalogue = crate::catalogue::builtin();
    for trim in catalogue.trims.iter().filter(|t| t.id.contains(&only)) {
        for ethanol in [0.0, 0.4, 0.85] {
            let litres = cruising(&trim.id, ethanol);
            println!(
                "{} on {}: {litres:.1} l/100 km at 100 km/h, {:.0} km a tank, {:.1?}",
                trim.id,
                share_label(ethanol),
                with(&trim.id, &[]).tank.litres / litres * 100.0,
                flat_out(&trim.id, ethanol, 180.0)
            );
        }
    }
}

/// The factory's flex fuel car is a good car on either fuel and on what's between: E85 makes it clearly
/// stronger, with more boost and spark, and nothing knocks, hunts, overheats, slips or wears.
#[test]
fn the_flex_fuel_vireo_drives_well_on_any_mix() {
    let trim = "vireo.1-6-tx";
    let made = [0.0, 0.4, 0.85].map(|ethanol| {
        let build = engine_of(trim, ethanol);
        let at = |rpm: f32| {
            let engine = run(&build, rpm, 1.0, 10.0);
            let cycle = engine.cycle(&build, rpm);
            assert!(engine.knock + engine.actuators.retard < 0.5, "{rpm} rpm");
            assert!((0.7..0.92).contains(&cycle.lambda), "λ {}", cycle.lambda);
            let short = engine.fed(&build, rpm).map_or(0.0, |feed| feed.of_limit());
            assert!(short < 0.9, "{short} of its pump at {rpm} rpm");
            let duty = crate::physics::engine::hardware::duty(engine.actuators.pulse, rpm);
            assert!(duty < 0.9, "{duty} of its injectors at {rpm} rpm");
            (engine.torque(&build, rpm), engine.actuators.spark)
        };
        let went = flat_out(trim, ethanol, 120.0);
        println!(
            "{}: {:.1?} {:.1?} {went:.1?}",
            share_label(ethanol),
            at(3500.0),
            at(5500.0)
        );
        assert!(went.coolant < 112.0 && went.swings < 0.05);
        assert!(went.turbo == 0.0 && went.cylinder == 0.0 && went.clutch < 0.01);
        [at(3500.0), at(5500.0)]
    });
    for at in 0..2 {
        assert!(made[2][at].0 > 1.15 * made[0][at].0);
        assert!((made[0][at].0..made[2][at].0).contains(&made[1][at].0));
    }
    assert!(!suits::say(&engine_of(trim, 0.0), mixed(0.85)).0);
}

/// Prints the flex fuel car without its sensor, on the fuel its ECU isn't told of: `cargo test --profile
/// release-dev the_wrong_fuel -- --ignored --nocapture`.
#[test]
#[ignore]
fn the_wrong_fuel() {
    for (told, burns) in [(0.0, 0.85), (0.0, 0.4), (0.85, 0.0)] {
        let mut build = engine_of("vireo.1-6-tx", burns);
        build.hardware.flex_sensor = false;
        build.ecu.flex.ethanol = told;
        println!("told {}, on {}", share_label(told), share_label(burns));
        println!("  {}", suits::say(&build, mixed(burns)).1);
        let mut rpm = 2000.0;
        while rpm < build.ecu.rev_limit {
            let engine = run(&build, rpm, 1.0, 30.0);
            let cycle = engine.cycle(&build, rpm);
            let worst =
                (engine.damage.cylinders.iter()).fold(0.0f32, |worst, c| worst.max(c.piston));
            println!(
                "  {rpm:.0} rpm: {:.0} N·m, {:.2} bar, λ {:.2}, knock {:.1}° and {:.1}° taken back, egt \
                 {:.0} °C, pistons {:.1} % worn in 30 s",
                engine.torque(&build, rpm),
                (engine.boost_pressure - AMBIENT_PRESSURE) / 1e5,
                cycle.lambda,
                engine.knock,
                engine.actuators.retard,
                cycle.collector_temperature - 273.15,
                worst * 100.0
            );
            rpm += 1000.0;
        }
    }
}
