//! Petrol with ethanol in it, in cars made for it and in cars that aren't.

use super::cooling::with;
use super::{CHASSIS_HZ, step_car};
use crate::car::{Car, CarSetup};
use crate::physics::engine::{AMBIENT_PRESSURE, Engine, EngineBuild};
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
