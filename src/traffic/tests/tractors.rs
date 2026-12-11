//! Tractors (`tractor.rs`): rare, on country roads among fields and never on the
//! motorway, slow; the cars pass them.

use std::collections::HashSet;

use super::*;
use crate::terrain::format::class::{FARMLAND, GREEN_CROP};

/// The km of country roads (secondary, tertiary, unclassified) round `p`.
fn country_km(spawner: &Spawner, p: Vec2) -> f32 {
    [Busy::Secondary, Busy::Tertiary, Busy::Unclassified]
        .iter()
        .map(|&busy| spawner.near_km(p, busy))
        .sum()
}

/// Round a player in the country, with every car that may be a tractor one (the
/// screenshots' `TRACTORS`): the tractors appear on country roads among fields, never
/// more than `ROAD_TRACTORS` round the player, never go onto the motorway and keep to
/// their speed. With the usual share they're rare: of the cars that appear, at most a
/// few.
#[test]
fn tractors_appear_only_on_country_roads() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let spawner = Spawner::new(&network);
    let country = (spawner.spots.iter().step_by(20).map(|spot| spot.2))
        .filter(|&p| spawner.near_km(p, Busy::Motorway) == 0.0)
        .max_by(|&a, &b| country_km(&spawner, a).total_cmp(&country_km(&spawner, b)))
        .unwrap();
    println!("round ({:.0}, {:.0})", country.x, country.y);
    let run = |share: Option<f32>, seconds: usize| {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f64(1.0 / 30.0),
            ))
            .insert_resource(terrain.clone())
            .add_plugins(TrafficPlugin);
        app.world_mut()
            .spawn((Transform::from_xyz(country.x, 0.0, country.y), Anchor));
        app.update();
        if let Some(share) = share {
            let mut spawner = app.world_mut().resource_mut::<Spawner>();
            spawner.tractor_share = share;
            spawner.fields_always = true;
        }
        let (mut seen, mut tractors) = (HashSet::new(), HashSet::new());
        let mut fields = HashSet::new();
        let mut fastest = 0.0f32;
        for _ in 0..seconds * 30 {
            app.update();
            let (mut round, mut working) = (0, 0);
            for car in (app.world_mut().query::<&TrafficCar>()).iter(app.world()) {
                let p = car.body.position.xz();
                if let Some(work) = car.work.as_ref() {
                    // A field tractor: in its field, on its plot (its way out aside).
                    assert_eq!(car.kind, Kind::Tractor);
                    if fields.insert(car.id) {
                        assert!(p.distance(country) > SPAWN_NEAR, "out of sight");
                    }
                    let class = terrain.land_class(work.plot.middle().x, work.plot.middle().y);
                    assert!((FARMLAND..=GREEN_CROP).contains(&class));
                    assert!(work.leaving() || work.plot.contains(p, 4.0), "off its plot");
                    working += usize::from(p.distance(country) <= DESPAWN);
                    continue;
                }
                let Some(driver) = car.driver.as_ref() else {
                    continue;
                };
                let new = seen.insert(car.id) && !fields.contains(&car.id);
                if car.kind != Kind::Tractor || fields.contains(&car.id) {
                    continue;
                }
                assert!(car.rig.is_some());
                let edge = &network.edges[driver.route[0].edge as usize];
                if new {
                    // Where it appeared.
                    let busy = Busy::of(edge);
                    assert!(
                        matches!(busy, Busy::Secondary | Busy::Tertiary | Busy::Unclassified),
                        "a tractor appeared on a {busy:?} road"
                    );
                    let lane = network.lane(driver.route[0]);
                    let at = lane.point(driver.start);
                    assert!(tractor::among_fields(
                        &terrain,
                        at,
                        lane.direction(driver.start)
                    ));
                }
                for leg in &driver.route {
                    assert!(tractor::may_drive(&network.edges[leg.edge as usize]));
                }
                tractors.insert(car.id);
                fastest = fastest.max(driver.speed);
                round += usize::from(car.body.position.xz().distance(country) <= DESPAWN);
            }
            assert!(
                round <= ROAD_TRACTORS + 1,
                "{round} tractors round the player"
            );
            assert!(working <= 1, "{working} field tractors round the player");
        }
        (seen.len(), tractors.len(), fields.len(), fastest)
    };
    let (cars, tractors, fields, fastest) = run(Some(1.0), 120);
    println!(
        "every one that may be: {tractors} tractors of {cars} cars, at most {:.0} km/h; \
         {fields} in the fields",
        fastest * 3.6
    );
    assert!(tractors >= 1, "a tractor on the country roads");
    assert!(fields >= 1, "a tractor in the fields");
    assert!(fastest <= TRACTOR_SPEED + 0.01);
    let (cars, tractors, fields, _) = run(None, 60);
    println!("the usual share: {tractors} tractors of {cars} cars, {fields} in the fields");
    assert!(tractors <= ROAD_TRACTORS && fields <= 1, "rare");
}

/// A keen driver coming up behind a tractor on a straight two-way country road passes
/// it and gets back in ahead of it; nobody touches anyone, and the tractor keeps to its
/// lane and speed.
#[test]
fn a_car_passes_a_tractor() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (leg, s, direction) = super::passing::a_straight(&network, 500.0, 100.0 / 3.6);
    let limit = network.limit(leg, s);
    let tractor = TrafficCar::tractor((&network, &terrain), (leg, s + 60.0), false, &mut Rng(3));
    let keen = Temperament::keen(KEEN.1);
    let car = set_off(world, leg, s, keen, 0.8 * limit, 5);
    let mut cars = vec![tractor, car];
    let (mut passed_at, mut slowest) = (None, f32::INFINITY);
    let dt = 1.0 / 60.0;
    for step in 0..60 * 60 {
        assert_eq!(step_all((&network, &terrain), &mut cars, &[], true, dt), 0);
        let (tractor, car) = (cars[0].driver.as_ref().unwrap(), cars[1].driver.as_ref());
        assert!(tractor.overtake.is_none(), "the tractor passes nobody");
        assert!(tractor.speed <= TRACTOR_SPEED + 0.01);
        let Some(car) = car else {
            break;
        };
        slowest = slowest.min(car.speed);
        let ahead = (cars[1].body.position - cars[0].body.position)
            .xz()
            .dot(direction);
        if ahead > 15.0 && car.overtake.is_none() {
            passed_at = Some(step as f32 * dt);
            break;
        }
    }
    println!(
        "{:.0} km/h limit: past the tractor after {passed_at:?} s, slowest {:.0} km/h",
        limit * 3.6,
        slowest * 3.6
    );
    assert!(passed_at.is_some(), "got past and back in");
}

/// A tractor working a plot from its first strip works it in strips up and down along
/// the road, each `fields::STRIP` from the last, staying on its plot, turning in the
/// headlands; then it comes out onto the road and drives on as a tractor.
#[test]
fn a_field_tractor_works_its_field_in_strips_and_leaves() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let spawner = Spawner::new(&network);
    let plot = (spawner.spots.iter().step_by(3))
        .find_map(|&(leg, s, _)| fields::plot(&network, &terrain, leg, s).filter(|p| p.strips >= 8))
        .expect("a plot");
    let middle = plot.middle();
    println!(
        "a plot {:.0} m by {} strips at ({:.0}, {:.0})",
        plot.length, plot.strips, middle.x, middle.y
    );
    let mut cars = vec![TrafficCar::field_tractor(
        (&network, &terrain),
        plot,
        0,
        &mut Rng(5),
    )];
    let dt = 1.0 / 20.0;
    let (mut time, mut strips, mut way) = (0.0f32, Vec::<f32>::new(), 0.0f32);
    let along = |car: &TrafficCar| plot.local(car.body.position.xz());
    while cars[0].work.is_some() && time < 3000.0 {
        assert_eq!(step_all((&network, &terrain), &mut cars, &[], false, dt), 0);
        time += dt;
        let car = &cars[0];
        let Some(work) = car.work.as_ref() else {
            break;
        };
        let p = car.body.position.xz();
        if !work.leaving() {
            assert!(
                plot.contains(p, 1.0),
                "off its plot at {:?} after {time:.0} s",
                along(car)
            );
            // Along a strip (heading along the road one way or the other, between the
            // headlands): which one.
            let forward = (car.body.rotation * Vec3::NEG_Z).xz();
            let heading = plot.local(p + forward) - plot.local(p);
            let u = along(car).x;
            let between = 15.0 < u && u < plot.length - 15.0;
            if heading.x.abs() > 0.999 && work.speed > 1.0 && between {
                if heading.x.signum() != way {
                    way = heading.x.signum();
                    strips.push(along(car).y);
                }
                let v = along(car).y;
                let i = (0..plot.strips).find(|&i| (plot.strip(i) - v).abs() < 0.5);
                assert!(i.is_some(), "between strips at v {v:.1} after {time:.0} s");
            }
        }
    }
    println!("{} strips in {time:.0} s at {strips:.1?}", strips.len());
    assert_eq!(strips.len(), plot.strips, "up and down every strip");
    for pair in strips.windows(2) {
        assert!(
            (pair[0] - pair[1] - fields::STRIP).abs() < 0.5,
            "a strip apart"
        );
    }
    let car = &mut cars[0];
    let driver = car.driver.as_ref().expect("on the road");
    assert_eq!(driver.route[0], plot.leg);
    let at = car.body.position.xz();
    for _ in 0..30 * 20 {
        assert_eq!(step_all((&network, &terrain), &mut cars, &[], false, dt), 0);
    }
    let gone = cars[0].body.position.xz().distance(at);
    println!("{gone:.0} m on in 30 s");
    assert!(gone > 100.0, "drives on");
}
