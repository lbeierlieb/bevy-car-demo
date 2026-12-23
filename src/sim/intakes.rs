//! What the factory engines do at full throttle on a bench, for before and after a change to their
//! intakes.

use crate::car::CarSetup;
use crate::physics::engine::Engine;

/// Every factory car's engine held at a few speeds from light load on full throttle: its torque, its
/// boost, how long that took and how warm the charge is.
#[test]
#[ignore]
fn what_the_factory_engines_do_at_full_throttle() {
    const DT: f32 = 1.0 / 500.0;
    let catalogue = crate::catalogue::builtin();
    for trim in &catalogue.trims {
        let setup = CarSetup::of_trim(&catalogue, &trim.id).unwrap();
        let build = &setup.engine.build;
        let redline = build.hardware.redline();
        for share in [0.35, 0.55, 0.9] {
            let rpm = (share * redline / 100.0).round() * 100.0;
            let mut engine = Engine::default();
            engine.airspeed = 20.0;
            for _ in 0..(6.0 / DT) as usize {
                engine.step(build, 0.12, rpm, true, DT);
            }
            let mut at = 0.0;
            let mut boosts = Vec::new();
            for _ in 0..(12.0 / DT) as usize {
                engine.step(build, 1.0, rpm, true, DT);
                at += DT;
                boosts.push((at, (engine.boost_pressure - 101_325.0) / 1e5));
            }
            let (_, end) = *boosts.last().unwrap();
            let most = boosts.iter().map(|(_, boost)| *boost).fold(0.0, f32::max);
            let took = |to: f32| boosts.iter().find(|(_, b)| *b >= to).map_or(-1.0, |b| b.0);
            let torque = engine.torque(build, rpm);
            println!(
                "{:16} {rpm:5} rpm {torque:8.3} Nm {:08x} boost {end:6.4} (most {most:.4}) \
                 half after {:.3} s, 0.9 after {:.3} s, charge {:.3} K, turbo {:.0} rad/s",
                trim.id,
                torque.to_bits(),
                if end > 0.05 { took(end / 2.0) } else { 0.0 },
                if end > 0.05 { took(end * 0.9) } else { 0.0 },
                engine.charge_temperature,
                engine.turbo_speed,
            );
        }
    }
}

/// What every factory car weighs, dry, to the bit, for the same.
#[test]
#[ignore]
fn what_the_factory_cars_weigh() {
    let catalogue = crate::catalogue::builtin();
    for trim in &catalogue.trims {
        let setup = CarSetup::of_trim(&catalogue, &trim.id).unwrap();
        let inertia = setup.inertia.to_array().map(f32::to_bits);
        println!(
            "weighs {} {} {:08x} {inertia:x?}",
            trim.id,
            setup.sprung_mass,
            setup.sprung_mass.to_bits(),
        );
    }
}
