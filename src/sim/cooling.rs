//! What a car's coolant and charge come to with the cooling it has.

use crate::car::CarSetup;
use crate::catalogue::builtin;
use crate::physics::engine::Engine;

const STEP: f32 = 1.0 / 120.0;

/// The car's engine run at `rpm` and `throttle` for `seconds`, the car driving at `speed` (m/s).
pub(super) fn run(setup: &CarSetup, rpm: f32, throttle: f32, speed: f32, seconds: f32) -> Engine {
    let mut engine = Engine::default();
    engine.airspeed = speed;
    for _ in 0..(seconds / STEP) as usize {
        engine.step(&setup.engine.build, throttle, rpm, true, STEP);
    }
    engine
}

/// Every trim's coolant and charge (°C) idling, held at 3000/min standing, flat out at 150 km/h and
/// at 130 km/h on the motorway, and the most fuel its engine burns (l/h).
/// `cargo test --profile release-dev cooling_of_the_trims -- --ignored --nocapture`.
#[test]
#[ignore]
fn cooling_of_the_trims() {
    for trim in &builtin().trims {
        let setup = CarSetup::named(&trim.id);
        let limit = setup.engine.build.ecu.rev_limit;
        let top = |engine: Engine| {
            let celsius = |kelvin: f32| kelvin - 273.15;
            let (coolant, charge) = (engine.thermal.coolant, engine.charge_temperature);
            format!("{:6.2}/{:6.2}", celsius(coolant), celsius(charge))
        };
        let (mut most, mut at) = (0.0f32, 0.0);
        let mut rpm = 2000.0;
        while rpm < limit {
            let engine = run(&setup, rpm, 1.0, 40.0, 5.0);
            let litres = engine.fuel_flow * 3600.0 / 0.74;
            if litres > most {
                (most, at) = (litres, rpm);
            }
            rpm += 250.0;
        }
        println!(
            "{:18} idle {} standing {} flat out {} motorway {} fuel {most:.1} l/h at {at}",
            trim.id,
            top(run(&setup, 900.0, 0.0, 0.0, 900.0)),
            top(run(&setup, 3000.0, 0.25, 0.0, 900.0)),
            top(run(&setup, 0.9 * limit, 1.0, 150.0 / 3.6, 180.0)),
            top(run(&setup, 3000.0, 0.25, 130.0 / 3.6, 900.0)),
        );
    }
}

/// Trim `trim` with the parts `fitted` (the names of their slots, the part's id, none: taken off).
pub(super) fn with(trim: &str, fitted: &[(&str, Option<&str>)]) -> CarSetup {
    let catalogue = crate::catalogue::with_every_variant();
    let mut car = crate::catalogue::trim(&catalogue, trim).car.clone();
    for &(slot, id) in fitted {
        crate::car::tests_with_parts::fit(&catalogue, &mut car, &[slot], id);
    }
    built(&catalogue, &car)
}

fn built(catalogue: &crate::catalogue::Shared, car: &crate::items::Item) -> CarSetup {
    let (build, parts) = car.resolve(catalogue).expect("a car");
    let engine = crate::physics::engine::EngineBuild::of_parts(&parts);
    CarSetup::with_car(build, parts, engine, car.clone())
}

/// The coolant (°C) after holding `rpm` at part throttle for a quarter of an hour at `speed`.
fn coolant(setup: &CarSetup, rpm: f32, speed: f32) -> f32 {
    run(setup, rpm, 0.25, speed, 900.0).thermal.coolant - 273.15
}

/// Fans keep a car cool standing; without them it overheats there, and driving it needs none.
/// Without a radiator the engine runs, and overheats wherever it is.
#[test]
fn without_fans_a_car_overheats_standing_and_without_a_radiator_always() {
    for trim in ["vireo.1-6", "tessel.2-0", "harlow.5-0"] {
        let stock = with(trim, &[]);
        let still = with(trim, &[("Radiator fans", None)]);
        assert!(coolant(&stock, 3000.0, 0.0) < 100.0, "{trim}");
        let hot = coolant(&still, 3000.0, 0.0);
        assert!(hot > 130.0, "{trim} without fans: {hot} °C");
        let fast = 130.0 / 3.6;
        let [driving, before] = [&still, &stock].map(|setup| coolant(setup, 3000.0, fast));
        assert!((driving - before).abs() < 0.1, "{trim}: {driving} °C");
        let bare = with(trim, &[("Radiator", Some("radiator.none"))]);
        assert!(bare.engine.build.hardware.cooling.radiator_area == 0.0);
        let boiling = coolant(&bare, 3000.0, fast);
        assert!(boiling > 150.0, "{trim} without a radiator: {boiling} °C");
    }
}

/// A radiator of a smaller core runs hotter, and one further open cools more and drags more.
#[test]
fn cooling_follows_the_core_and_the_openings() {
    use crate::items::{Does, Kind, Panel};
    let flat_out = |setup: &CarSetup| {
        let engine = run(setup, 6000.0, 1.0, 150.0 / 3.6, 300.0);
        engine.thermal.coolant - 273.15
    };
    let stock = with("harlow.5-0", &[]);
    let small = "radiator.355x285x32-copper-brass";
    let small = with(
        "harlow.5-0",
        &[("Radiator", Some(small)), ("Radiator fans", None)],
    );
    let (was, hot) = (flat_out(&stock), flat_out(&small));
    assert!(hot > was + 10.0, "{hot} °C, {was} °C");
    // The same car with its bumper twice as open.
    let wider = crate::catalogue::builtin_changed(|catalogue| {
        for def in &mut catalogue.defs {
            if let (true, Kind::Body(Panel::FrontBumper), Does::Body(aero)) =
                (def.id.starts_with("harlow."), def.kind, &mut def.does)
            {
                aero.openings[0] *= 2.0;
            }
        }
    });
    let car = &crate::catalogue::trim(&wider, "harlow.5-0").car;
    let area = |cooling: crate::physics::cooling::InCar| cooling.area;
    let more = area(crate::items::cooling(&wider, car));
    let usual = area(stock.engine.parts.cooling.unwrap());
    assert!(more > 1.05 * usual, "{more} m², {usual} m²");
    // (Drag counts against the chassis' own car: the same body with another's bumper.)
    let catalogue = &stock.build.catalogue;
    assert_eq!(crate::items::openings_drag(catalogue, &stock.car), 0.0);
    let scoop = with("pipit.1-6-r4", &[("Bonnet", Some("pipit.bonnet-scoop"))]);
    let drag = crate::items::openings_drag(&scoop.build.catalogue, &scoop.car);
    assert!((drag - 0.025).abs() < 1e-6, "{drag} m²");
}

/// An intercooler works by the air of its own opening: a top-mount one under a scoop, none under a
/// plain bonnet, and a front-mount one takes some of the radiator's. One the car has no place for
/// doesn't go in.
#[test]
fn intercoolers_get_the_air_of_their_place() {
    let cools = |setup: &CarSetup| {
        let cooler = setup.engine.build.hardware.intercooler;
        cooler.expect("an intercooler").effectiveness
    };
    let area = |setup: &CarSetup| setup.engine.build.hardware.cooling.radiator_area;
    let front = with("pipit.1-6-r4", &[]);
    let top = ("Intercooler", Some("intercooler.top-420x200x65"));
    let covered = with("pipit.1-6-r4", &[top]);
    let scooped = with(
        "pipit.1-6-r4",
        &[top, ("Bonnet", Some("pipit.bonnet-scoop"))],
    );
    let [front_cools, covered_cools, scooped_cools] = [&front, &covered, &scooped].map(cools);
    assert!(covered_cools < 0.5, "{covered_cools}");
    assert!((0.7..0.85).contains(&scooped_cools), "{scooped_cools}");
    assert_eq!(front_cools, 0.8);
    assert!(area(&uncooled(&front)) > area(&front));
    let catalogue = &scooped.build.catalogue;
    assert_eq!(
        crate::items::cooling_misfit(catalogue, &scooped.car),
        None,
        "the Pipit has a place for one on top"
    );
    let vireo = with("vireo.1-6", &[top]);
    assert_eq!(
        crate::items::cooling_misfit(catalogue, &vireo.car).unwrap(),
        "The intercooler is a top-mount one, and the Vireo has no room on top of its engine"
    );
}

/// `setup`'s car without its intercooler.
fn uncooled(setup: &CarSetup) -> CarSetup {
    let catalogue = &setup.build.catalogue;
    let mut car = setup.car.clone();
    let none = Some("intercooler.none");
    crate::car::tests_with_parts::fit(catalogue, &mut car, &["Intercooler"], none);
    built(catalogue, &car)
}

/// Every radiator weighs what one of its size does, and too big a one doesn't go into a small nose.
#[test]
fn radiators_weigh_and_take_room_by_their_size() {
    use crate::physics::engine::parts::Effect;
    let catalogue = crate::catalogue::with_every_variant();
    for def in &catalogue.defs {
        let crate::items::Does::EnginePart { slot, part } = def.does else {
            continue;
        };
        for effect in &catalogue.slots[slot].parts[part].effects {
            if let Effect::Radiator(radiator) = effect {
                assert_eq!(def.mass, radiator.weighs(), "{}", def.id);
            }
        }
    }
    let big = ("Radiator", Some("radiator.800x500x50-aluminium"));
    let setup = with("vireo.1-6", &[big]);
    let hits = crate::geometry::fit::check(&catalogue, &setup.car);
    let hits: Vec<String> = hits.iter().map(|hit| hit.says()).collect();
    assert!(
        hits.iter().any(|hit| hit.contains("radiator support")),
        "{hits:#?}"
    );
}
