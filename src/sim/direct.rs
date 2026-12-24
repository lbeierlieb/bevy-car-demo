//! Direct injection in the cars that have it: what limits it, what it does for the engine, and port
//! injection added to it.

use super::cooling::with;
use crate::catalogue::builtin;
use crate::physics::engine::direct::DirectFeed;
use crate::physics::engine::hardware::EngineHardware;
use crate::physics::engine::{AMBIENT_PRESSURE, Engine, EngineBuild};

const STEP: f32 = 1.0 / 120.0;

/// Each step of the engine floored at `rpm` from idling along, for `seconds`.
fn floored(build: &EngineBuild, rpm: f32, seconds: f32, mut each: impl FnMut(&Engine)) -> Engine {
    let mut engine = Engine::default();
    for step in 0..((2.0 + seconds) / STEP) as usize {
        let throttle = if step < 240 { 0.1 } else { 1.0 };
        engine.step(build, throttle, rpm, true, STEP);
        if throttle == 1.0 {
            each(&engine);
        }
    }
    engine
}

fn direct_trims() -> Vec<String> {
    let catalogue = builtin();
    (catalogue.trims.iter())
        .filter(|trim| {
            let setup = with(&trim.id, &[]);
            setup.engine.build.hardware.direct.is_some()
        })
        .map(|trim| trim.id.clone())
        .collect()
}

fn feed(build: &EngineBuild, engine: &Engine, rpm: f32) -> DirectFeed {
    engine.fed_directly(build, rpm).expect("direct injection")
}

/// Prints the cars with direct injection flat out over their revs, in their cars (`MEASURE`: only
/// trims with that in their id; `BOOST` bar, `RODS` and `GASKET` times the factory's strength,
/// `SPARK` more degrees everywhere), as limits they come near: `cargo test --profile release-dev
/// direct_injection_figures -- --ignored --nocapture`.
#[test]
#[ignore]
fn direct_injection_figures() {
    let number = |name: &str| std::env::var(name).ok()?.parse::<f32>().ok();
    let only = std::env::var("MEASURE").unwrap_or_default();
    for trim in direct_trims().iter().filter(|trim| trim.contains(&only)) {
        let mut setup = with(trim, &[]);
        let build = &mut setup.engine.build;
        let hardware: &mut EngineHardware = &mut build.hardware;
        hardware.bottom_end.rod_strength *= number("RODS").unwrap_or(1.0);
        hardware.head_gasket *= number("GASKET").unwrap_or(1.0);
        if let (Some(turbo), Some(boost)) = (&mut hardware.turbo, number("BOOST")) {
            turbo.wastegate.spring = boost * 1e5;
        }
        if number("BOOST").is_some() {
            use crate::physics::engine::ecu::Ecu;
            build.ecu = Ecu::calibrated(
                &build.hardware,
                &build.maps,
                build.fuel.octane,
                build.ecu.model,
            );
        }
        if let Some(more) = number("SPARK") {
            let spark = &mut build.ecu.spark;
            for i in 0..spark.axis(0).len() {
                for j in 0..spark.axis(1).len() {
                    spark.set_cell(&[i, j], spark.cell(&[i, j]) + more);
                }
            }
        }
        let build = &setup.engine.build;
        println!(
            "{trim}: pipes hold {:?} bar",
            build.hardware.intake.holds.map(|holds| holds / 1e5)
        );
        let mut rpm = 1500.0;
        while rpm < build.ecu.rev_limit {
            let (mut most, mut time, mut rail, mut lift) = (0.0f32, 0.0f32, f32::MAX, 0.0f32);
            let mut engine = Engine::default();
            for step in 0..1200 {
                engine.step(build, if step < 240 { 0.1 } else { 1.0 }, rpm, true, STEP);
                let feed = feed(build, &engine, rpm);
                most = most.max(feed.of_limit());
                time = time.max(feed.of_window);
                rail = rail.min(feed.rail);
                lift = lift.max(engine.fed(build, rpm).map_or(0.0, |feed| feed.of_limit()));
            }
            let cycle = engine.cycle(build, rpm);
            let torque = engine.torque(build, rpm);
            let hardware = &build.hardware;
            println!(
                "{rpm:5.0} rpm {torque:4.0} N·m {:4.0} kW boost {:5.2} spark {:5.1}° (MBT {:5.1}°, \
                 knock limit {:5.1}°, {:.2}° over) λ {:.2} charge {:3.0} °C −{:4.1} K egt {:4.0} °C \
                 | hp pump {:3.0} % window {:3.0} % rail {rail:3.0} lift {:3.0} % | gasket {:.2} rod {:.2} \
                 turbo {:.2}",
                torque * rpm * std::f32::consts::PI / 30.0 / 1e3,
                (engine.boost_pressure - AMBIENT_PRESSURE) / 1e5,
                engine.actuators.spark,
                build
                    .maps
                    .mbt(engine.actuators.cam_profile, rpm, cycle.load),
                cycle.knock_limit,
                cycle.knock,
                cycle.lambda,
                engine.charge_temperature - 273.15,
                engine.chilled,
                cycle.collector_temperature - 273.15,
                most * 100.0,
                time * 100.0,
                lift * 100.0,
                engine.peak_pressure / hardware.head_gasket,
                hardware.rod_load(rpm, engine.peak_pressure),
                hardware
                    .turbo
                    .map_or(0.0, |turbo| engine.turbo_speed / turbo.max_speed()),
            );
            rpm += 250.0;
        }
    }
}

/// A factory engine's high-pressure pump and its injectors' time have some in hand, a tip-in's
/// overshoot included, and aren't far too big.
#[test]
fn factory_direct_injection_has_some_to_spare() {
    let trims = direct_trims();
    assert_eq!(trims.len(), 10, "{trims:?}");
    for trim in &trims {
        let setup = with(trim, &[]);
        let build = &setup.engine.build;
        let (mut pump, mut time) = (0.0f32, 0.0f32);
        let mut rpm = 1500.0;
        while rpm < build.ecu.rev_limit {
            floored(build, rpm, 5.0, |engine| {
                let feed = feed(build, engine, rpm);
                pump = pump.max(feed.of_limit());
                time = time.max(feed.of_window);
                assert_eq!((feed.share, feed.rail), (1.0, feed.target), "{trim} {rpm}");
            });
            rpm += 250.0;
        }
        println!(
            "{trim:18} pump {:.0} %, window {:.0} %",
            pump * 100.0,
            time * 100.0
        );
        assert!((0.6..0.9).contains(&pump), "{trim}: pump {pump}");
        assert!((0.6..0.9).contains(&time), "{trim}: window {time}");
    }
}

/// What's injected directly cools the charge in the cylinder, not what the ECU's sensor reads in the
/// manifold: the engine takes more spark and breathes a little more. An engine with all its
/// injectors in the ports has none of it.
#[test]
fn the_charge_cools_in_the_cylinder() {
    let setup = with("harlow.2-3t", &[]);
    let build = &setup.engine.build;
    let rpm = 4000.0;
    let engine = floored(build, rpm, 5.0, |_| {});
    let cycle = engine.cycle(build, rpm);
    assert!((15.0..25.0).contains(&engine.chilled), "{}", engine.chilled);
    assert!(
        (6.0..9.0).contains(&cycle.direct_knock),
        "{}",
        cycle.direct_knock
    );
    // The same engine as if the cooling did nothing.
    let mut warm = engine;
    warm.chilled = 0.0;
    let less = warm.cycle(build, rpm).load / cycle.load;
    assert!((0.95..0.985).contains(&less), "{less}");
    let port = with("pipit.1-5", &[]);
    let build = &port.engine.build;
    let engine = floored(build, rpm, 2.0, |engine| assert_eq!(engine.chilled, 0.0));
    let cycle = engine.cycle(build, rpm);
    assert_eq!((cycle.cooled, cycle.direct_knock), (0.0, 0.0));
    assert!(engine.fed_directly(build, rpm).is_none());
}

/// A high-pressure pump too small for the engine: its rail's pressure falls at the top and the engine
/// runs lean there, but not lower down.
#[test]
fn a_small_high_pressure_pump_runs_out_at_the_top() {
    let mut setup = with("harlow.2-3t", &[]);
    let build = &mut setup.engine.build;
    let whole = build.clone();
    let direct = build.hardware.direct.as_mut().unwrap();
    direct.pump.as_mut().unwrap().sweeps *= 0.45;
    let rpm = 6000.0;
    let engine = floored(build, rpm, 5.0, |_| {});
    let short = feed(build, &engine, rpm);
    let lambda = engine.cycle(build, rpm).lambda;
    assert!(
        short.share < 0.95 && short.rail < 0.7 * short.target,
        "{short:?}"
    );
    let right = floored(&whole, rpm, 5.0, |_| {}).cycle(&whole, rpm).lambda;
    assert!(lambda > right + 0.04, "λ {lambda}, {right}");
    let low = floored(build, 2000.0, 5.0, |_| {});
    assert_eq!(feed(build, &low, 2000.0).share, 1.0);
}

/// Why the engine of `trim` with the parts `fitted` can't run, if it can't.
fn lacks(trim: &str, fitted: &[(&str, Option<&str>)]) -> Option<String> {
    let setup = with(trim, fitted);
    let why = crate::items::engine_lacks(&setup.build.catalogue, &setup.car);
    assert_eq!(setup.engine.parts.runs(), why.is_none(), "{why:?}");
    why
}

/// An engine runs only with injectors its ECU drives, and says in words what it lacks. A manifold
/// without bosses on a head without bores leaves no place for any.
#[test]
fn an_engine_needs_injectors_its_ecu_drives() {
    let harlow = "harlow.2-3t";
    assert_eq!(lacks(harlow, &[]), None);
    let why = lacks(harlow, &[("ECU", Some("ecu.k24"))]).expect("port injection only");
    assert!(why.contains("doesn't drive direct injectors"), "{why}");
    let why = lacks(harlow, &[("Direct injectors", None)]).expect("no injectors");
    assert_eq!(why, "The engine has no direct injectors");
    let why = lacks(harlow, &[("High-pressure pump", None)]).expect("no pump");
    assert_eq!(why, "The engine has no high-pressure pump");
    for absent in ["direct-injectors.none", "high-pressure-pump.none"] {
        let slot = ["High-pressure pump", "Direct injectors"];
        let slot = slot[usize::from(absent.starts_with("direct"))];
        assert!(lacks(harlow, &[(slot, Some(absent))]).is_some(), "{absent}");
    }
    // One that drives both kinds runs it, on the direct ones alone.
    assert_eq!(lacks(harlow, &[("ECU", Some("ecu.programmable-4"))]), None);
    // Nor does it need port injectors in a manifold with bosses for them.
    let bosses = [
        (
            "Intake manifold",
            Some("d-series.intake-manifold.d23t-bosses"),
        ),
        ("Throttle body", Some("d-series.throttle-body.d23t")),
        ("Injectors", None),
    ];
    assert_eq!(lacks(harlow, &bosses), None);
    // A port-injected engine on the ECU of one with direct injection.
    let why = lacks("tessel.2-0", &[("ECU", Some("ecu.d23t"))]).expect("no place for them");
    assert!(why.contains("only drives direct injectors"), "{why}");
    // The T16T's manifold on the T15's head.
    let bare = [
        ("Intake manifold", Some("t-series.intake-manifold.t16t")),
        ("Throttle body", Some("t-series.throttle-body.t16t")),
    ];
    let why = lacks("pipit.1-5", &bare).expect("nothing injects");
    assert!(why.contains("no place for injectors"), "{why}");
}

/// The Harlow 2.3 Turbo's engine built for `boost` (bar) on race fuel (`octane`; rods, gasket, pipes
/// and a turbo that take it), its own direct injection kept; `ports`: with port injectors in a
/// manifold with bosses for them besides.
fn built(boost: f32, octane: f32, ports: bool) -> EngineBuild {
    let mut fitted = vec![("ECU", Some("ecu.programmable-4"))];
    if ports {
        fitted.extend([
            (
                "Intake manifold",
                Some("d-series.intake-manifold.d23t-bosses"),
            ),
            ("Throttle body", Some("d-series.throttle-body.d23t")),
            ("Injectors", Some("d-series.injectors.630-cc-min")),
        ]);
    }
    fitted.push(("Fuel pump", Some("fuel-pump.330-l-h")));
    let setup = with("harlow.2-3t", &fitted);
    assert!(setup.engine.parts.runs());
    let mut build = setup.engine.build.clone();
    assert_eq!(build.hardware.injectors.is_some(), ports);
    let hardware = &mut build.hardware;
    hardware.bottom_end.rod_strength *= 2.0;
    hardware.head_gasket *= 2.0;
    hardware.intake.holds = [1e6; 2];
    hardware.map_sensor = Some(400e3);
    let turbo = hardware.turbo.as_mut().unwrap();
    let bigger = 1.25;
    turbo.compressor.diameter *= bigger;
    turbo.turbine.diameter *= bigger;
    turbo.turbine.area *= 1.3;
    turbo.wastegate.area *= bigger * bigger;
    turbo.wastegate.spring = boost * 1e5;
    let model = build.ecu.model;
    build.ecu = crate::physics::engine::ecu::Ecu::calibrated(hardware, &build.maps, octane, model);
    build.fuel.octane = octane;
    build
}

/// Prints what the built engine makes with and without port injection over the boost, at 6250 rpm:
/// `cargo test --profile release-dev port_injection_gains -- --ignored --nocapture`.
#[test]
#[ignore]
fn port_injection_gains() {
    let rpm = 6250.0;
    for octane in [95.0, 102.0] {
        for boost in [1.0, 1.2, 1.4, 1.6, 1.8, 2.0, 2.2, 2.4, 2.6, 2.8, 3.0] {
            for ports in [false, true] {
                let build = built(boost, octane, ports);
                let engine = floored(&build, rpm, 6.0, |_| {});
                let cycle = engine.cycle(&build, rpm);
                let power = engine.torque(&build, rpm) * rpm * std::f32::consts::PI / 30.0 / 1e3;
                println!(
                    "{octane} RON {boost} bar, ports {ports}: {power:.0} kW, {:.2} bar, λ {:.2}, \
                     knock {:.1}°, {:.0} % direct, {:?}",
                    (engine.boost_pressure - AMBIENT_PRESSURE) / 1e5,
                    cycle.lambda,
                    cycle.knock,
                    engine.actuators.direct * 100.0,
                    feed(&build, &engine, rpm)
                );
            }
        }
    }
}

/// Port injection added to an engine with direct injection carries what the high-pressure pump and
/// its injectors can't: the engine is fed at a power direct injection alone runs lean at.
#[test]
fn port_injection_helps_out_where_direct_injection_ends() {
    let rpm = 6250.0;
    let [alone, helped] = [false, true].map(|ports| built(2.6, 102.0, ports));
    let run = |build: &EngineBuild| {
        let engine = floored(build, rpm, 6.0, |_| {});
        let cycle = engine.cycle(build, rpm);
        let feed = feed(build, &engine, rpm);
        let power = engine.torque(build, rpm) * rpm * std::f32::consts::PI / 30.0 / 1e3;
        println!(
            "{power:.0} kW, λ {:.2}, knock {:.1}°, {:.0} % direct, {feed:?}",
            cycle.lambda,
            cycle.knock,
            engine.actuators.direct * 100.0
        );
        (engine, cycle.lambda, feed)
    };
    let (_, lean, short) = run(&alone);
    assert!(short.share < 0.95, "{short:?}");
    let (engine, lambda, feed) = run(&helped);
    assert_eq!(feed.share, 1.0, "{feed:?}");
    assert!((0.4..0.95).contains(&engine.actuators.direct));
    assert!(lean > lambda + 0.025, "λ {lean}, {lambda}");
    // Lower down, and at part load, all of it still goes in directly.
    let easy = floored(&helped, 2500.0, 3.0, |_| {});
    assert_eq!(easy.actuators.direct, 1.0);
    // The cooling goes with the share.
    assert!(engine.chilled < 0.95 * floored(&alone, 3500.0, 3.0, |_| {}).chilled);
}
