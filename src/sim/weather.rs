//! The weather in a car's step (see "Weather in the physics" in `src/physics/CLAUDE.md`):
//! wet roads and the rubber's wet grip, cold mornings' tires, and a car in the rain
//! driving on to the bit from a saved state.

use super::handling::{cornering_heat_with, stopping_distance_in};
use super::{STEP, step_car};
use crate::car::{Car, CarSetup};
use crate::catalogue::tire;
use crate::terrain::Terrain;
use crate::weather::{Climate, Kind, Source, Timeline};

/// The hatch on `compound`, at its factory pressures.
fn hatch(compound: usize) -> CarSetup {
    let factory = CarSetup::factory_in(&crate::catalogue::with_every_variant(), 0, 0);
    let build = factory.build.clone().on_compound(compound);
    CarSetup::new(build, factory.engine.parts, factory.engine.build)
}

/// `kind` held, at the coldest (or warmest) quarter hour of its first day.
pub(super) fn held(kind: Kind, cold: bool) -> Climate {
    let timeline = Timeline {
        seed: 11,
        source: Source::Fixed(kind),
    };
    let times = (0..96).map(|q| q as f64 * 900.0);
    let air = |game: &f64| timeline.at(*game).temperature;
    let game = if cold {
        times.min_by(|a, b| air(a).total_cmp(&air(b)))
    } else {
        times.max_by(|a, b| air(a).total_cmp(&air(b)))
    };
    Climate::at(timeline, 48.0, game.unwrap())
}

/// From 100 km/h with ABS on warm tires, a soaked road stops a street tire a fifth to a
/// third further than a dry one (the hatch's brakes hold it short of its tires' grip in
/// the dry, so the wet costs it less than their grip); a touring tire a little less, a
/// sport tire more, and a race compound much further (user's decision: "race tires will
/// have a bad time").
#[test]
fn wet_roads_stop_further_and_race_tires_worst() {
    let rain = held(Kind::HeavyRain, false);
    let dry = held(Kind::Clear, false);
    let wet = rain.timeline.wetness(rain.game);
    assert!(wet > 0.99, "{wet}");
    let ratio = |compound: usize, name: &str| {
        let dry = stopping_distance_in(hatch(compound), 100.0, Some(dry));
        let wet = stopping_distance_in(hatch(compound), 100.0, Some(rain));
        println!(
            "{name}: {dry:.1} m dry, {wet:.1} m wet ({:+.0} %)",
            100.0 * (wet / dry - 1.0)
        );
        wet / dry
    };
    let touring = ratio(tire("touring"), "touring");
    let street = ratio(tire("street"), "street");
    let sport = ratio(tire("sport"), "sport");
    let race = ratio(tire("race"), "race");
    assert!((1.2..1.45).contains(&street), "{street}");
    assert!(touring < street && sport > street && race > sport + 0.2);
    assert!(race > 1.6, "{race}");
    // In a climate with dry roads, as at the reference.
    let reference = stopping_distance_in(hatch(tire("street")), 100.0, None);
    let clear = stopping_distance_in(hatch(tire("street")), 100.0, Some(dry));
    assert!(
        (clear / reference - 1.0).abs() < 0.03,
        "{clear} {reference}"
    );
}

/// Put out on a cold morning, tires start colder and take longer to come up to
/// temperature than on a warm afternoon, a race compound's grip most short of its best;
/// a wet road keeps them cooler still.
#[test]
fn cold_mornings_and_wet_roads_keep_tires_cool() {
    let (cold, warm) = (held(Kind::Clear, true), held(Kind::Clear, false));
    let air = |c: &Climate| c.timeline.at(c.game).temperature;
    println!(
        "{:.1} °C morning, {:.1} °C afternoon",
        air(&cold),
        air(&warm)
    );
    assert!(air(&warm) - air(&cold) > 8.0);
    let drive_at = |compound: usize, climate: Climate, share: f32| {
        let mut warmed_at = None;
        let mut grip_at = 0.0;
        let car = cornering_heat_with(
            hatch(compound),
            40.0,
            share,
            60.0,
            |car| car.into_climate(climate, true),
            |t, car| {
                let tire = &car.setup.front.tire;
                let grip = tire.condition(&car.corners[0].tread);
                if (t - 10.0).abs() < STEP / 2.0 {
                    grip_at = grip;
                }
                if warmed_at.is_none() && car.corners[0].tread.core_temperature() > 40.0 {
                    warmed_at = Some(t);
                }
            },
        );
        let core = car.corners[0].tread.core_temperature();
        (warmed_at.unwrap_or(f32::INFINITY), grip_at, core)
    };
    let drive = |compound: usize, climate: Climate| drive_at(compound, climate, 0.6);
    for (compound, name) in [(tire("street"), "street"), (tire("race"), "race")] {
        let (cold_at, cold_grip, cold_core) = drive(compound, cold);
        let (warm_at, warm_grip, warm_core) = drive(compound, warm);
        println!(
            "{name}: core at 40 °C after {cold_at:.1} s cold, {warm_at:.1} s warm; grip at 10 s \
             {cold_grip:.3} cold, {warm_grip:.3} warm; core after a minute {cold_core:.1} °C, \
             {warm_core:.1} °C"
        );
        assert!(cold_at > warm_at && cold_grip < warm_grip && cold_core < warm_core);
    }
    // A race tire on a soaked road, gently enough that it doesn't slide more than on a dry
    // one: cooler after a minute than in the dry, the same air.
    let soaked = held(Kind::HeavyRain, false);
    let (_, _, wet_core) = drive_at(tire("race"), soaked, 0.3);
    let overcast = Timeline {
        source: Source::Fixed(Kind::Overcast),
        ..soaked.timeline
    };
    let dry = Climate::at(overcast, soaked.rate, soaked.game);
    let (_, _, dry_core) = drive_at(tire("race"), dry, 0.3);
    println!("race: core after a minute {wet_core:.1} °C soaked, {dry_core:.1} °C dry");
    assert!(wet_core < dry_core - 2.0);
}

/// A car in the rain saved and loaded into another of its build drives on as it does, to
/// the bit, its climate's clock with it.
#[test]
fn a_car_in_the_rain_drives_on_from_its_saved_state() {
    let terrain = Terrain::flat();
    let mut car = Car::standing(hatch(tire("street")), &terrain);
    car.into_climate(held(Kind::Rain, true), true);
    car.controls.throttle = 0.6;
    car.drivetrain.shift_to(&car.setup.engine, 1);
    for _ in 0..240 {
        step_car(&mut car, &terrain, STEP);
    }
    car.controls.steer = 0.3;
    crate::snapshot::assert_drives_on(&car, &terrain);
}
