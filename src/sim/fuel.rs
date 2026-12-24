//! What a car's engine gets of the fuel it asks for with the tank, the pump and the injectors it has.

use super::cooling::{run, with};
use crate::catalogue::builtin;
use crate::physics::engine::Engine;
use crate::physics::fuel::Feed;

const STEP: f32 = 1.0 / 120.0;

/// The pump's feed of `trim`'s engine with the parts `fitted` flat out at `rpm`, and its λ.
fn flat_out(trim: &str, fitted: &[(&str, Option<&str>)], rpm: f32) -> (Feed, f32) {
    let setup = with(trim, fitted);
    let build = &setup.engine.build;
    let engine = run(&setup, rpm, 1.0, 40.0, 5.0);
    let feed = engine.fed(build, rpm).expect("a pump");
    (feed, engine.cycle(build, rpm).lambda)
}

/// No factory engine comes near what its pump can do, its boost overshooting as it's floored
/// included, and none has a pump far too big; an engine with a flex fuel sensor on the fuel it needs the
/// most of, E85. (Its injectors: `factory_engines_have_injectors_to_spare`.)
#[test]
fn factory_pumps_have_flow_to_spare() {
    for trim in &builtin().trims {
        let mut setup = with(&trim.id, &[]);
        if setup.engine.build.hardware.flex_sensor {
            setup.engine.build.fuel = crate::gas::GRADES[3].fuel;
        }
        let build = &setup.engine.build;
        let (mut most, mut at) = (0.0f32, 0.0);
        let mut rpm = 2000.0;
        while rpm < build.ecu.rev_limit {
            let mut engine = Engine::default();
            for i in 0..900 {
                let throttle = if i < 300 { 0.0 } else { 1.0 };
                engine.step(build, throttle, rpm, true, STEP);
                let feed = engine.fed(build, rpm).expect("a pump");
                if feed.of_limit() > most {
                    (most, at) = (feed.of_limit(), rpm);
                }
            }
            rpm += 250.0;
        }
        let percent = 100.0 * most;
        println!("{:18} wants {percent:.0} % of its pump at {at}", trim.id);
        assert!((0.6..0.9).contains(&most), "{}: {most}", trim.id);
    }
}

/// A pump too small runs the engine lean at the top, the rail's pressure falling, and lower down it
/// does: the more boost it works against, the sooner. A bigger one changes nothing.
#[test]
fn a_pump_too_small_runs_the_engine_lean_at_the_top() {
    for (trim, small, top) in [
        ("harlow.2-3t", "fuel-pump.75-l-h", 6000.0),
        ("merrow.r80", "fuel-pump.75-l-h", 5750.0),
    ] {
        let small = [("Fuel pump", Some(small))];
        let big = [("Fuel pump", Some("fuel-pump.330-l-h"))];
        let (stock, right) = flat_out(trim, &[], top);
        let (starved, lean) = flat_out(trim, &small, top);
        assert_eq!((stock.share, stock.rail), (1.0, 3.0));
        assert!(starved.share < 0.95 && starved.rail < 2.7, "{starved:?}");
        assert!(lean > right + 0.04, "{trim}: λ {lean}, {right}");
        let (easy, same) = flat_out(trim, &small, 2000.0);
        assert_eq!(easy.share, 1.0, "{trim}: {easy:?}");
        let usual = flat_out(trim, &[], 2000.0).1;
        assert!((same - usual).abs() < 1e-3, "{trim}: λ {same}, {usual}");
        assert_eq!(flat_out(trim, &big, top).1, right);
    }
}
