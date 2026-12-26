//! Tractors (`tractor.rs`): rare, on country roads among fields and never on the
//! motorway, slow; the cars pass them.

use crate::maths;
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
    let fences = fields::FenceGrid::new(&terrain);
    let plot = (spawner.spots.iter().step_by(3))
        .find_map(|&(leg, s, _)| {
            fields::plot(&network, &terrain, &fences, leg, s).filter(|p| p.strips >= 8)
        })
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

/// A route from `leg` on for `length` (m) as a tractor's would go (never onto the
/// motorway, ways picked by `rng`), without turning back: none where it can't.
fn a_tractors_route(network: &Network, leg: Leg, length: f32, rng: &mut Rng) -> Option<Vec<Leg>> {
    let mut route = vec![leg];
    let mut ahead = network.lane(leg).length();
    while ahead < length {
        let last = *route.last().unwrap();
        let ways: Vec<Leg> = (network.next(last))
            .filter(|way| tractor::may_drive(&network.edges[way.edge as usize]))
            .filter(|way| network.edges[way.edge as usize].oneway == 0)
            .collect();
        if ways.is_empty() {
            return None;
        }
        let weights = ways
            .iter()
            .map(|way| maths::powi(network.edges[way.edge as usize].width, 2));
        let next = ways[rng.pick(weights)];
        ahead += network.lane(next).length();
        route.push(next);
    }
    Some(route)
}

/// Gives `car`'s driver `route` (its first leg the one it's on), its path built anew.
fn give_route(network: &Network, car: &mut TrafficCar, route: &[Leg]) {
    let driver = car.driver.as_mut().unwrap();
    driver.route = route.iter().copied().collect();
    driver
        .path
        .build(network, &driver.route, driver.start, None);
}

/// Cars coming up behind a tractor on country roads among fields (secondary, tertiary,
/// unclassified roads), with cars coming the other way: how long each stays stuck
/// behind it before it's past (from coming within `BEHIND` of it; a stretch counted
/// for each that isn't past by the end): most get past, and nobody crashes. The roads
/// are every seventh spawn spot's that fits, so any change to the map picks others; on
/// some, winding or over crests, nobody may pass in time (each refusal there is the
/// bends, the view or someone coming), so 10 of 16 is enough.
#[test]
fn cars_get_past_tractors_on_country_roads() {
    const BEHIND: f32 = 60.0;
    const SECONDS: usize = 150;
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let spawner = Spawner::new(&network);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let mut rng = Rng(77);
    let mut used: Vec<Vec2> = Vec::new();
    let mut runs = Vec::new();
    for &(leg, s, p) in spawner.spots.iter().step_by(7) {
        if runs.len() == 16 {
            break;
        }
        let edge = &network.edges[leg.edge as usize];
        let lane = network.lane(leg);
        let busy = Busy::of(edge);
        if !matches!(busy, Busy::Secondary | Busy::Tertiary | Busy::Unclassified)
            || edge.oneway != 0
            || edge.single
            || lane.length() - s < 150.0
            || !tractor::among_fields(&terrain, p, lane.direction(s))
            || used.iter().any(|q| q.distance(p) < 1500.0)
        {
            continue;
        }
        let Some(route) = a_tractors_route(&network, leg, 3000.0, &mut rng) else {
            continue;
        };
        used.push(p);
        runs.push((route, s));
    }
    println!("{} country roads", runs.len());
    let dt = 1.0 / 60.0;
    let (mut crashed, mut stuck) = (0, Vec::new());
    for (n, (route, s)) in runs.iter().enumerate() {
        let leg = route[0];
        let mut tractor =
            TrafficCar::tractor((&network, &terrain), (leg, s + 40.0), false, &mut Rng(3));
        give_route(&network, &mut tractor, route);
        let k = n as f32 / (runs.len() - 1).max(1) as f32;
        let temper = Temperament::keen(KEEN.0 + (KEEN.1 - KEEN.0) * k);
        let limit = network.limit(leg, *s);
        let mut car = set_off(world, leg, *s, temper, 0.8 * limit, 5 + n as u64);
        give_route(&network, &mut car, route);
        let mut cars = vec![tractor, car];
        // Others coming the other way, from 500 m apart ahead along the route.
        let back: Vec<Leg> = (route.iter().rev())
            .map(|leg| Leg {
                edge: leg.edge,
                forward: !leg.forward,
            })
            .collect();
        let total: f32 = route.iter().map(|&leg| network.lane(leg).length()).sum();
        for (m, ahead) in [700.0, 1200.0, 1700.0, 2200.0].into_iter().enumerate() {
            // `ahead` m along the route from the car is `total - s - ahead` along the way back.
            let mut left = total - s - ahead;
            for (i, &leg) in back.iter().enumerate() {
                let length = network.lane(leg).length();
                if left < 0.0 {
                    break;
                }
                // (Where the route comes back along a road the other way, round a loop,
                // the way back there is the route's own way out: none set there, in the
                // tractor's lane.)
                if left < length - 10.0 && route.contains(&leg) {
                    break;
                }
                if left < length - 10.0 {
                    let limit = network.limit(leg, left);
                    let mut other = set_off(
                        world,
                        leg,
                        left,
                        Temperament::keen(1.0),
                        limit,
                        40 + m as u64,
                    );
                    give_route(&network, &mut other, &back[i..]);
                    cars.push(other);
                    break;
                }
                left -= length;
            }
        }
        let (mut since, mut passed) = (None::<f32>, None);
        for step in 0..SECONDS * 60 {
            crashed += step_all((&network, &terrain), &mut cars, &[], true, dt);
            let t = step as f32 * dt;
            let (Some(_), Some(driver)) = (cars[0].driver.as_ref(), cars[1].driver.as_ref()) else {
                break;
            };
            let forward = (cars[0].body.rotation * Vec3::NEG_Z).xz().normalize();
            let ahead = (cars[1].body.position - cars[0].body.position)
                .xz()
                .dot(forward);
            if since.is_none() && ahead > -BEHIND {
                since = Some(t);
            }
            if ahead > 10.0 && driver.overtake.is_none() {
                passed = since.map(|since| t - since);
                break;
            }
        }
        println!(
            "({:.0}, {:.0}) {:?}, {:.0} km/h: stuck {passed:?} s",
            cars[0].body.position.x,
            cars[0].body.position.z,
            Busy::of(&network.edges[leg.edge as usize]),
            limit * 3.6,
        );
        stuck.push(passed);
    }
    let got: Vec<f32> = stuck.iter().flatten().copied().collect();
    let mean = got.iter().sum::<f32>() / got.len().max(1) as f32;
    let all = (stuck.iter())
        .map(|s| s.unwrap_or(SECONDS as f32))
        .sum::<f32>()
        / stuck.len() as f32;
    println!(
        "past {} of {} tractors within {SECONDS} s, {mean:.0} s behind them on average \
         ({all:.0} s counting the others as {SECONDS}); {crashed} crashed",
        got.len(),
        stuck.len(),
    );
    assert_eq!(crashed, 0);
    assert!(got.len() >= 10, "past {} of {}", got.len(), stuck.len());
}

/// What finding the plots by the spots costs on Gerach (`work_fields` finds up to 40 new
/// ones a try, on the server's thread): each, at the most, and the worst 40 in a row.
#[test]
#[ignore]
fn finding_plots_costs() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let spawner = Spawner::new(&network);
    let started = std::time::Instant::now();
    let fences = fields::FenceGrid::new(&terrain);
    println!("the fences' grid built in {:?}", started.elapsed());
    let mut costs = Vec::new();
    let mut found = 0;
    for &(leg, s, _) in spawner.spots.iter().step_by(4) {
        let started = std::time::Instant::now();
        found += usize::from(fields::plot(&network, &terrain, &fences, leg, s).is_some());
        costs.push(started.elapsed().as_secs_f64() * 1e3);
    }
    let all: f64 = costs.iter().sum();
    let most = costs.iter().copied().fold(0.0, f64::max);
    let worst = (costs.windows(40).map(|w| w.iter().sum::<f64>())).fold(0.0, f64::max);
    println!(
        "{} spots ({found} plots, {} fences): {:.3} ms each, at most {most:.1} ms, the \
         worst 40 in a row {worst:.0} ms",
        costs.len(),
        terrain.fences.len(),
        all / costs.len() as f64,
    );
}

/// Two players a field tractor is due for: the first with no field near (off the roads)
/// doesn't keep it from the second.
#[test]
fn a_player_without_fields_doesnt_keep_the_tractors_from_another() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let spawner = Spawner::new(&network);
    let fences = fields::FenceGrid::new(&terrain);
    let field = (spawner.spots.iter().step_by(3))
        .find(|&&(leg, s, _)| fields::plot(&network, &terrain, &fences, leg, s).is_some())
        .expect("a plot")
        .2;
    // So that the plot is in the ring cars appear in.
    let by = field + Vec2::X * (SPAWN_NEAR + SPAWN_FAR) / 2.0;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 30.0),
        ))
        .insert_resource(terrain.clone())
        .add_plugins(TrafficPlugin);
    let nowhere = terrain.bounds().1 + 5000.0;
    for at in [nowhere, by] {
        app.world_mut()
            .spawn((Transform::from_xyz(at.x, 0.0, at.y), Anchor));
    }
    app.update();
    app.world_mut().resource_mut::<Spawner>().fields_always = true;
    for _ in 0..60 * 30 {
        app.update();
        let mut cars = app.world_mut().query::<&TrafficCar>();
        if cars.iter(app.world()).any(|car| car.work.is_some()) {
            return;
        }
    }
    panic!("no field tractor in a minute");
}
