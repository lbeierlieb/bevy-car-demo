//! Lorries (`lorry.rs`): on the motorway's carriageways only, slower, keeping right; the
//! cars pass them.

use super::*;

/// The carriageway leg as far back as the carriageway `a_carriageway` is on goes (where
/// it comes into the network).
fn first_carriageway(network: &Network) -> Leg {
    let mut leg = a_carriageway(network);
    for _ in 0..1000 {
        let node = network.start(leg);
        let before = (network.nodes[node as usize].edges.iter())
            .filter(|&&e| e != leg.edge && network.edges[e as usize].carriageway)
            .map(|&edge| Leg {
                edge,
                forward: network.edges[edge as usize].ends[1] == node,
            })
            .find(|&before| network.legal(before) && network.next(before).any(|l| l == leg));
        match before {
            Some(before) => leg = before,
            None => break,
        }
    }
    leg
}

/// A lorry set off at the start of a carriageway drives it to its end and goes there: it
/// passes every exit, never leaves the carriageways, keeps to the right lane and its
/// speed.
#[test]
fn a_lorry_stays_on_the_carriageways_to_the_motorways_end() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let leg = first_carriageway(&network);
    let mut cars = vec![TrafficCar::lorry(
        (&network, &terrain),
        leg,
        20.0,
        &mut Rng(7),
    )];
    let (mut time, mut driven, mut fastest) = (0.0f32, 0.0f32, 0.0f32);
    let mut exits = std::collections::HashSet::new();
    let dt = 1.0 / 30.0;
    while time < 3600.0 {
        step_all((&network, &terrain), &mut cars, &[], false, dt);
        time += dt;
        let car = &cars[0];
        let Some(driver) = car.driver.as_ref() else {
            break;
        };
        assert_eq!(driver.kind, Kind::Lorry);
        for &leg in &driver.route {
            assert!(
                network.edges[leg.edge as usize].carriageway,
                "off the carriageways after {time:.0} s"
            );
            if network
                .next(leg)
                .any(|way| !network.edges[way.edge as usize].carriageway)
            {
                exits.insert(leg);
            }
        }
        if let Some(lanes) = driver.lanes {
            assert!(lanes.lane <= 0, "out of the right lane after {time:.0} s");
        }
        driven += driver.speed * dt;
        fastest = fastest.max(driver.speed);
    }
    println!(
        "{:.1} km in {time:.0} s past {} exits, at most {:.0} km/h",
        driven / 1000.0,
        exits.len(),
        fastest * 3.6
    );
    assert!(cars[0].gone, "it goes at the motorway's end");
    assert!(exits.len() >= 2, "past exits");
    assert!(driven > 3000.0);
    assert!(fastest <= LORRY_SPEED + 0.01);
    assert!(fastest > LORRY_SPEED - 1.0, "at its speed");
}

/// Around a player on the motorway and one in a village, the lorries that appear are all
/// on carriageways (none in the village), about their share of the motorway's cars.
#[test]
fn lorries_appear_only_on_the_motorway() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let spawner = Spawner::new(&network);
    // Where the most motorway is around, and where there's none.
    let km = |p: Vec2, busy: Busy| spawner.near_km(p, busy);
    let spots = || spawner.spots.iter().step_by(20).map(|spot| spot.2);
    let motorway = spots()
        .max_by(|&a, &b| km(a, Busy::Motorway).total_cmp(&km(b, Busy::Motorway)))
        .unwrap();
    let village = spots()
        .filter(|&p| km(p, Busy::Motorway) == 0.0 && p.distance(motorway) > 3.0 * DESPAWN)
        .max_by(|&a, &b| km(a, Busy::Residential).total_cmp(&km(b, Busy::Residential)))
        .unwrap();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 60.0),
        ))
        .insert_resource(terrain)
        .add_plugins(TrafficPlugin);
    for p in [motorway, village] {
        app.world_mut()
            .spawn((Transform::from_xyz(p.x, 0.0, p.y), Anchor));
    }
    // A minute's driving.
    let mut lorries = std::collections::HashSet::new();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..60 * 60 {
        app.update();
        for car in (app.world_mut().query::<&TrafficCar>()).iter(app.world()) {
            seen.insert(car.id);
            let Some(driver) = car.driver.as_ref() else {
                continue;
            };
            assert_eq!(car.rig.is_some(), driver.kind != Kind::Car);
            if driver.kind == Kind::Lorry {
                lorries.insert(car.id);
                let edge = &network.edges[driver.route[0].edge as usize];
                assert!(edge.carriageway, "a lorry off the motorway");
                assert!(car.body.position.xz().distance(village) > DESPAWN);
            }
        }
    }
    // Now: those driving around the player on the motorway, against what it wants there.
    let (kinds, _) = wanted_around(&spawner, motorway, &levels(None), DEFAULT_CARS);
    let wanted = kinds[Busy::Motorway as usize];
    let near = (app.world_mut().query::<&TrafficCar>())
        .iter(app.world())
        .filter(|car| car.driver.is_some() && car.body.position.xz().distance(motorway) <= DESPAWN)
        .filter(|car| car.kind == Kind::Lorry)
        .count();
    println!(
        "{} lorries of {} cars seen, {near} round the player on the motorway, where it wants \
         {wanted:.1} cars on the motorway",
        lorries.len(),
        seen.len()
    );
    assert!(!lorries.is_empty(), "lorries on the motorway");
    assert!(near >= 1 && near as f32 <= LORRY_SHARE * wanted + 1.0);
}

/// A keen driver coming up behind a lorry in the right lane passes it in the left lane
/// and goes back right; the lorry keeps right at its speed.
#[test]
fn a_car_overtakes_a_lorry() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let leg = a_carriageway(&network);
    let fast = Temperament::keen(KEEN.1);
    let mut lorry = TrafficCar::lorry((&network, &terrain), leg, 400.0, &mut Rng(3));
    lorry.driver.as_mut().unwrap().lanes = Some(motorway::Lanes::new(0));
    let mut car = set_off(world, leg, 250.0, fast, fast.speed * network::MOTORWAY, 2);
    car.driver.as_mut().unwrap().lanes = Some(motorway::Lanes::new(0));
    let mut cars = vec![lorry, car];
    let ahead = |cars: &[TrafficCar]| {
        let along = |car: &TrafficCar| {
            let driver = car.driver.as_ref().unwrap();
            let lane = network.lane(driver.route[0]);
            let p = car.body.position.xz();
            // (Both on the same leg while this matters: along its lane.)
            (0..lane.points.len() - 1)
                .map(|k| {
                    let d = lane.points[k + 1] - lane.points[k];
                    let t = ((p - lane.points[k]).dot(d) / d.length_squared().max(1e-6))
                        .clamp(0.0, 1.0);
                    let q = lane.points[k] + d * t;
                    (q.distance(p), lane.at[k] + t * d.length())
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap()
                .1
        };
        along(&cars[1]) - along(&cars[0])
    };
    let (mut lanes, mut time) = (vec![0i8], 0.0);
    let mut slowest = f32::INFINITY;
    while time < 90.0 {
        let crashed = step_all((&network, &terrain), &mut cars, &[], false, 1.0 / 60.0);
        assert_eq!(crashed, 0);
        time += 1.0 / 60.0;
        let (Some(a), Some(b)) = (cars[0].driver.as_ref(), cars[1].driver.as_ref()) else {
            break;
        };
        assert_eq!(a.lanes.unwrap().lane, 0, "the lorry keeps right");
        assert!(a.speed <= LORRY_SPEED + 0.01);
        if a.route[0] != b.route[0] {
            break;
        }
        let lane = b.lanes.unwrap().lane;
        if *lanes.last().unwrap() != lane {
            lanes.push(lane);
        }
        slowest = slowest.min(b.speed);
        if lanes.len() >= 3 && ahead(&cars) > 50.0 {
            break;
        }
    }
    let ahead = ahead(&cars);
    println!(
        "lanes {lanes:?}, slowest {:.0} km/h, {ahead:.0} m ahead after {time:.1} s",
        slowest * 3.6
    );
    assert_eq!(lanes, [0, 1, 0], "out to the left and back");
    assert!(ahead > 50.0);
    assert!(slowest > LORRY_SPEED + 2.0, "it didn't wait behind");
}

/// A lorry honks as traffic does (its driver's chance is the calmest's): made to stand
/// behind a wreck in its lane, a lorry driven aggressively honks, the server sending its
/// horn in its rig's motion (heard as the lorry's air horn); a tractor never honks.
#[test]
fn a_lorry_honks_as_traffic_does() {
    let calmest = horns::chance(&Temperament::keen(KEEN.0));
    assert_eq!(horns::chance(&Temperament::lorry()), calmest);
    assert!(Kind::Lorry.honks() && Kind::Car.honks() && !Kind::Tractor.honks());
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let leg = a_carriageway(&network);
    let mut honked = 0;
    let lorries = 6u64;
    for seed in 0..lorries {
        let mut lorry = TrafficCar::lorry((&network, &terrain), leg, 100.0, &mut Rng(seed));
        let driver = lorry.driver.as_mut().unwrap();
        driver.lanes = Some(motorway::Lanes::new(0));
        driver.temper = Temperament {
            aggressive: true,
            ..Temperament::lorry()
        };
        let mut wreck = TrafficCar::new(world, 0, 0, leg, 400.0, Temperament::keen(1.0), 7);
        crash(&mut wreck);
        wreck.body.velocity = Vec3::ZERO;
        let mut cars = vec![lorry, wreck];
        let (mut toots, mut was) = (0, false);
        for _ in 0..60 * 60 {
            assert_eq!(
                step_all((&network, &terrain), &mut cars, &[], false, 1.0 / 60.0),
                0
            );
            let lorry = &cars[0];
            let horn = lorry.rig_motion().lamps.horn;
            assert_eq!(horn, lorry.driver.as_ref().unwrap().honker.honking());
            toots += usize::from(horn && !was);
            was = horn;
        }
        let driver = cars[0].driver.as_ref().unwrap();
        assert!(driver.speed < STANDING, "stopped behind the wreck");
        honked += u64::from(toots > 0);
    }
    println!("{honked} of {lorries} lorries honked");
    assert!(honked >= lorries / 3, "{honked}");
}
