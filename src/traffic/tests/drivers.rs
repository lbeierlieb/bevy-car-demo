//! Drivers on the roads: sharing traffic between players, lamps, horns, indicators,
//! following the roads, temperaments.

use super::*;
use crate::maths;

/// Players near each other share the traffic around them; one far away has their
/// own.
#[test]
fn traffic_is_shared_by_players_near_each_other() {
    let terrain = Terrain::baked();
    let (spawn, _) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
    // Two players 80 m apart, a third on the roads 2 km or more away.
    let network = Network::new(&terrain);
    let far = Spawner::new(&network)
        .spots
        .iter()
        .map(|spot| spot.2)
        .find(|p| p.distance(spawn) > 2000.0 && terrain.inside(p.x, p.y))
        .unwrap();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(terrain)
        .add_plugins(TrafficPlugin);
    let at = |p: Vec2| Transform::from_xyz(p.x, 0.0, p.y);
    for p in [spawn, spawn + Vec2::new(80.0, 0.0), far] {
        app.world_mut().spawn((at(p), Anchor));
    }
    // One car comes or goes per frame.
    for _ in 0..200 {
        app.update();
    }
    let cars: Vec<Vec2> = (app.world_mut())
        .query::<&TrafficCar>()
        .iter(app.world())
        .map(|car| car.body.position.xz())
        .collect();
    let around = |c: Vec2| cars.iter().filter(|p| p.distance(c) <= DESPAWN).count();
    // What the roads around them want (without a clock, at the day's level).
    let spawner = app.world().resource::<Spawner>();
    let wanted = |c: Vec2| wanted_around(spawner, c, &levels(None), DEFAULT_CARS).1;
    let (near, other) = (spawn + Vec2::new(80.0, 0.0), wanted(far));
    println!(
        "{} cars: {} around the two (wanted {}, {}), {} around the far one (wanted {other})",
        cars.len(),
        around(spawn),
        wanted(spawn),
        wanted(near),
        around(far),
    );
    assert!(around(spawn) >= wanted(spawn) && around(far) >= other);
    let shared = wanted(spawn).max(wanted(near)) + other;
    assert!(
        cars.len() <= shared + shared / SLACK,
        "the two near players share"
    );
}

/// A driver coming up to a car standing in its lane brakes (its brake lamps lit, as
/// the server sends it) and stands on the brake once stopped; cruising it doesn't.
#[test]
fn traffic_lights_its_brake_lamps_braking_for_a_car_ahead() {
    use crate::net::protocol::CarState;
    use crate::net::wire::{decode, encode};
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
    // A long lane near the spawn point, with room for both.
    let &(leg, s, _) = (Spawner::new(&network).spots.iter())
        .filter(|spot| spot.2.distance(center) < 800.0)
        .find(|&&(leg, s, _)| network.lane(leg).length() > s + 150.0)
        .expect("a long lane");
    let world = (&catalogue, &network, &terrain);
    let mut follower = TrafficCar::new(world, 0, 0, leg, s, Temperament::keen(1.0), 7);
    let mut leader = TrafficCar::new(world, 0, 0, leg, s + 120.0, Temperament::keen(1.0), 9);
    crash(&mut leader);
    leader.body.velocity = Vec3::ZERO;
    // Not passing it (as it would, a wreck standing in its lane).
    follower.driver.as_mut().unwrap().rest = f32::INFINITY;
    let looks = FactoryLooks::default().get(&catalogue, 0, 0);
    let lamps = |car: &TrafficCar| car.motion(&looks).lamps;
    let dt = 1.0 / 120.0;
    let (mut braked, mut cruised) = (false, false);
    for step in 0..30 * 120 {
        let vehicles: Vec<Vehicle> = [&follower, &leader]
            .iter()
            .map(|car| car.vehicle(None))
            .collect();
        drive(&mut follower, 0, &vehicles, &network, &terrain, dt);
        let speed = follower.driver.as_ref().unwrap().speed;
        if step < 60 && speed > 5.0 {
            cruised |= !lamps(&follower).braking;
        }
        if speed > 1.0 && lamps(&follower).braking {
            braked = true;
            // As the server sends it.
            let state = CarState {
                time: 1.0,
                position: follower.body.position,
                rotation: follower.body.rotation,
                velocity: follower.body.velocity,
                angular_velocity: Vec3::ZERO,
                motion: follower.motion(&looks),
                ghost: false,
                scripted: false,
                wake: true,
                heli: None,
                rocket: None,
            };
            let sent: CarState = decode(&encode(&state)).unwrap();
            assert!(sent.motion.lamps.braking && !sent.motion.lamps.reversing);
        }
    }
    assert!(cruised, "pulled along without braking at first");
    assert!(braked, "braked coming up to the car ahead");
    let driver = follower.driver.as_ref().unwrap();
    assert!(driver.speed < STANDING, "stopped: {} m/s", driver.speed);
    assert!(lamps(&follower).braking, "stands on the brake");
    assert!(!lamps(&leader).braking, "a wreck has no driver braking");
    assert_eq!(
        lamps(&leader).indicators,
        Lamps::HAZARDS,
        "a wreck's hazards"
    );
    assert_eq!(lamps(&follower).indicators, [false; 2], "going straight on");
}

/// Aggressive drivers coming up to a wreck standing in their lane (not passing it)
/// honk braking for it or standing behind it, about with their temperament's chance
/// (11 of 20), as the server sends their lamps; the wreck never does.
#[test]
fn traffic_honks_at_a_car_standing_in_its_way() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
    let &(leg, s, _) = (Spawner::new(&network).spots.iter())
        .filter(|spot| spot.2.distance(center) < 800.0)
        .find(|&&(leg, s, _)| network.lane(leg).length() > s + 150.0)
        .expect("a long lane");
    let world = (&catalogue, &network, &terrain);
    let looks = FactoryLooks::default().get(&catalogue, 0, 0);
    let dt = 1.0 / 120.0;
    let mut honked = 0;
    let drivers = 20u64;
    for seed in 0..drivers {
        let temper = Temperament::aggressive(0.5, 0.0);
        let mut follower = TrafficCar::new(world, 0, 0, leg, s, temper, 1000 + seed);
        let mut wreck = TrafficCar::new(world, 0, 0, leg, s + 120.0, temper, 7);
        crash(&mut wreck);
        wreck.body.velocity = Vec3::ZERO;
        follower.driver.as_mut().unwrap().rest = f32::INFINITY;
        let mut toots = 0;
        let mut was = false;
        for _ in 0..40 * 120 {
            let vehicles: Vec<Vehicle> = [&follower, &wreck]
                .iter()
                .map(|car| car.vehicle(None))
                .collect();
            drive(&mut follower, 0, &vehicles, &network, &terrain, dt);
            let lamps = follower.motion(&looks).lamps;
            let driver = follower.driver.as_ref().unwrap();
            assert_eq!(lamps.horn, driver.honker.honking());
            if lamps.horn && !was {
                toots += 1;
                assert!(driver.braking, "honked braking or standing");
            }
            was = lamps.horn;
            assert!(!wreck.motion(&looks).lamps.horn, "a wreck doesn't honk");
        }
        // At most a hard stop's honk and a wait's (twice each).
        assert!(toots <= 4, "{toots} toots");
        honked += u64::from(toots > 0);
    }
    println!("{honked} of {drivers} aggressive drivers honked");
    assert!(honked >= drivers / 3, "{honked}");
}

/// Drivers alone on the map's roads signal a turn at a junction on the side they turn
/// to, from a few seconds before it until through it, and don't going straight on.
#[test]
fn traffic_signals_its_turns() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let looks = FactoryLooks::default().get(&catalogue, 0, 0);
    let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
    let spots: Vec<_> = (Spawner::new(&network).spots.into_iter())
        .filter(|spot| spot.2.distance(center) < 600.0)
        .step_by(7)
        .take(14)
        .collect();
    let dt = 1.0 / 60.0;
    let (mut left, mut right, mut straight, mut stubs) = (0, 0, 0, 0);
    for (n, &(leg, s, _)) in spots.iter().enumerate() {
        let world = (&catalogue, &network, &terrain);
        let mut car = TrafficCar::new(world, 0, 0, leg, s, Temperament::keen(1.0), 11 + n as u64);
        // What it showed coming up to the junction ahead, and the way it pointed then.
        let mut approach: Option<([bool; 2], Vec3, Vec3)> = None;
        for _ in 0..60 * 60 {
            let vehicles = [car.vehicle(None)];
            let before = (car.driver.as_ref()).map(|d| (d.route[0], d.route.get(1).copied()));
            drive(&mut car, 0, &vehicles, &network, &terrain, dt);
            let shown = car.motion(&looks).lamps.indicators;
            let Some(driver) = car.driver.as_ref() else {
                break;
            };
            let (forward, right_of) =
                (car.body.rotation * Vec3::NEG_Z, car.body.rotation * Vec3::X);
            let (leg, next) = before.unwrap();
            // Through the corner (not one it started in): did it turn the way it
            // signalled?
            if driver.route[0] != leg
                && let Some((signalled, was, side)) = approach.take()
            {
                let turned = maths::atan2(forward.dot(side), forward.dot(was));
                let u_turn = next.is_some_and(|next| next.edge == leg.edge);
                let choice = network.next(leg).nth(1).is_some();
                // A short lane between two close junctions (on it, or into it): the turn
                // is judged by where it leads, beyond what's measured here.
                let stub = |leg: Leg| network.lane(leg).length() < 2.0 * CORNER + SIGNAL_CHORD;
                if stub(leg) || next.is_some_and(stub) {
                    stubs += 1;
                    continue;
                }
                match signalled {
                    [true, false] if u_turn => left += 1,
                    [true, false] => {
                        assert!(turned < -0.2, "signalled left, turned {turned} rad");
                        left += 1;
                    }
                    [false, true] => {
                        assert!(turned > 0.2, "signalled right, turned {turned} rad");
                        right += 1;
                    }
                    [false, false] if choice => {
                        assert!(turned.abs() < 0.9, "no signal, turned {turned} rad");
                        straight += 1;
                    }
                    [false, false] => {}
                    _ => panic!("hazards from a driver"),
                }
            }
            let lead = (SIGNAL_TIME * driver.speed).max(SIGNAL_LEAD);
            let to_go = driver
                .path
                .seam
                .map_or(f32::INFINITY, |seam| seam - driver.along);
            if to_go > lead && approach.is_none() {
                assert_eq!(shown, [false; 2], "{to_go} m before the corner");
            } else if to_go <= lead || approach.is_some() {
                let (signalled, ..) = *approach.get_or_insert((shown, forward, right_of));
                assert_eq!(shown, signalled, "the same signal all the way");
            }
        }
    }
    println!("{left} left, {right} right, {straight} straight on, {stubs} by stubs");
    assert!(left > 5 && right > 5 && straight > 5);
}

/// Drivers on the map's roads for a minute: they keep moving, stay near the limits
/// and seldom run into each other (only at junctions).
#[test]
fn drivers_follow_the_roads() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let spawner = Spawner::new(&network);
    let mut rng = Rng(12345);
    let mut cars: Vec<TrafficCar> = Vec::new();
    // Thirty cars on the roads near the spawn point.
    let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
    let mut spots: Vec<_> = spawner
        .spots
        .iter()
        .filter(|spot| spot.2.distance(center) < 600.0)
        .collect();
    for i in (1..spots.len()).rev() {
        spots.swap(i, (rng.next() * i as f32) as usize);
    }
    for &&(leg, s, p) in &spots {
        if cars.len() == 30 {
            break;
        }
        if cars
            .iter()
            .all(|car| car.body.position.xz().distance(p) > SPAWN_GAP)
        {
            let catalogue = crate::catalogue::builtin();
            let mut chassis = rng.pick(catalogue.chassis.iter().map(|c| c.traffic));
            // Every fifth the rarest chassis, so the rare ones are driven too.
            if cars.len() % 5 == 4 {
                chassis = (0..catalogue.chassis.len())
                    .min_by(|&a, &b| {
                        let traffic = |c: usize| catalogue.chassis[c].traffic;
                        traffic(a).total_cmp(&traffic(b))
                    })
                    .unwrap();
            }
            let temper = Temperament::roll(&mut rng);
            let world = (&catalogue, &network, &terrain);
            cars.push(TrafficCar::new(world, chassis, 0, leg, s, temper, rng.0));
        }
    }
    let dt = 1.0 / 120.0;
    let mut contacts = Vec::new();
    let mut travelled = 0.0;
    let mut too_fast = 0;
    let start = std::time::Instant::now();
    for _ in 0..60 * 120 {
        let vehicles: Vec<Vehicle> = cars.iter().map(|car| car.vehicle(None)).collect();
        for (i, car) in cars.iter_mut().enumerate() {
            if car.driver.is_some() {
                drive(car, i, &vehicles, &network, &terrain, dt);
                let Some(driver) = car.driver.as_ref() else {
                    continue;
                };
                travelled += driver.speed * dt;
                let limit = network.limit(driver.route[0], driver.start + driver.along);
                if driver.speed > driver.temper.speed * limit * 1.05 + 0.5 {
                    too_fast += 1;
                }
            } else if !car.gone {
                tumble(car, &terrain, &mut contacts, dt);
            }
        }
        for i in 0..cars.len() {
            for j in i + 1..cars.len() {
                let (a, b) = cars.split_at_mut(j);
                let (a, b) = (&mut a[i], &mut b[0]);
                if let Some(contact) = a.placed_hull().contact(&b.placed_hull()) {
                    crash(a);
                    crash(b);
                    collision::resolve(&mut a.body, Some(&mut b.body), &[contact], OBSTACLE, dt);
                }
            }
        }
    }
    let crashed = cars.iter().filter(|car| car.crashed).count();
    let average = travelled / (60.0 * cars.len() as f32);
    println!(
        "{} cars, {crashed} crashed, average {:.0} km/h, {too_fast} steps too fast, {:?} per step",
        cars.len(),
        average * 3.6,
        start.elapsed() / (60 * 120)
    );
    assert_eq!(cars.len(), 30);
    assert!(average > 6.0, "average {average} m/s");
    assert_eq!(too_fast, 0);
    assert!(crashed <= 8, "{crashed} crashed");
    // Each driver's front axle is on its lane.
    for car in cars.iter().filter(|car| car.driver.is_some()) {
        let driver = car.driver.as_ref().unwrap();
        let mut path = Path::default();
        path.build(&network, &driver.route, driver.start, None);
        let (front, _) = driver.front(&path);
        let forward = car.body.rotation * Vec3::NEG_Z;
        let axle = car.body.position.xz() + forward.xz().normalize() * car.wheels.wheelbase / 2.0;
        assert!(axle.distance(front) < 0.3, "{axle} {front}");
    }
}

/// About `AGGRESSIVE` of the drivers are aggressive; one alone on a long straight
/// goes faster than a calm one and pulls away quicker.
#[test]
fn aggressive_drivers_go_faster() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    let rolled: Vec<Temperament> = (0..2000).map(|_| Temperament::roll(&mut rng)).collect();
    let aggressive = rolled.iter().filter(|t| t.aggressive).count() as f32 / 2000.0;
    assert!(
        (aggressive - AGGRESSIVE).abs() < 0.03,
        "{aggressive} aggressive"
    );
    assert!(
        rolled
            .iter()
            .all(|t| t.speed >= KEEN.0 && t.speed <= AGGRESSIVE_SPEED.1)
    );
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
    let &(leg, s, _) = (Spawner::new(&network).spots.iter())
        .filter(|spot| spot.2.distance(center) < 3000.0)
        .find(|&&(leg, s, _)| {
            network.lane(leg).length() > s + 400.0 && network.limit(leg, s) > 20.0
        })
        .expect("a long fast lane");
    // From a standstill: the fastest each went, and how far each got in 10 s.
    let run = |temper: Temperament| {
        let mut car = TrafficCar::new(world, 0, 0, leg, s, temper, 3);
        let driver = car.driver.as_mut().unwrap();
        driver.speed = 0.0;
        driver.shifter.cruise(0.0);
        let (mut fastest, mut went) = (0.0f32, 0.0);
        let dt = 1.0 / 60.0;
        for step in 0..20 * 60 {
            let vehicles = [car.vehicle(None)];
            drive(&mut car, 0, &vehicles, &network, &terrain, dt);
            let speed = car.driver.as_ref().unwrap().speed;
            fastest = fastest.max(speed);
            if step < 10 * 60 {
                went += speed * dt;
            }
        }
        (fastest, went)
    };
    let calm = run(Temperament::keen(KEEN.0));
    let wild = run(Temperament::aggressive(0.5, 0.0));
    println!(
        "{:.0} % aggressive; calm {:.0} km/h, {:.0} m in 10 s; aggressive {:.0} km/h, {:.0} m",
        aggressive * 100.0,
        calm.0 * 3.6,
        calm.1,
        wild.0 * 3.6,
        wild.1
    );
    assert!(wild.0 > 1.2 * calm.0, "faster");
    assert!(wild.1 > 1.2 * calm.1, "pulls away quicker");
}

/// A driver set down within the corner at its leg's end (spawn spots can lie there)
/// drives on from where it is: its path starts there, heading the lane's way, and it
/// never moves back against it.
#[test]
fn a_driver_set_down_in_a_corner_drives_on() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    // A two-way leg going on into another one, with a full corner between them.
    let (leg, next) = (0..network.edges.len())
        .filter(|&e| network.edges[e].oneway == 0 && !network.edges[e].single)
        .map(|e| Leg {
            edge: e as u32,
            forward: true,
        })
        .find_map(|leg| {
            let next = network.next(leg).next()?;
            (next.edge != leg.edge && corner(&network, leg, next) == CORNER).then_some((leg, next))
        })
        .expect("a leg with a full corner after it");
    let lane = network.lane(leg);
    let s = lane.length() - CORNER / 2.0;
    let mut car = on_route(world, &[leg, next], s, 3);
    let path = &car.driver.as_ref().unwrap().path;
    let start = path.points[0];
    assert!(
        start.distance(lane.point(s)) < 0.01,
        "the path starts where it is"
    );
    let way = lane.direction(s);
    let seen = drive_along(world, &mut car, &[], |car| {
        car.driver.as_ref().is_none_or(|d| d.route[0] != leg)
    });
    let mut last = 0.0;
    for &(_, _, front, _, _) in &seen {
        let ahead = (front - start).dot(way);
        assert!(
            ahead >= last - 1e-3,
            "it moved back ({ahead:.2} m after {last:.2} m)"
        );
        last = ahead;
    }
    assert!(last > 0.0, "it drove on");
}

/// Parking lots are for drifting and meeting, not traffic (user's decision): no lane of
/// the network lies in REWE Baunach's lot (the car hunt's marker is in its middle) and no
/// parking aisle anywhere is in it; nowhere does a lane run deeper into a lot than a road
/// passing it; and drivers spawned on the roads round the lot drive for two minutes
/// without ever coming into it.
#[test]
fn traffic_keeps_out_of_parking_lots() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let rewe = Vec2::new(-87.0, 2286.0);
    let lot = terrain.lot_at(rewe).expect("REWE Baunach's lot").clone();
    let bridge = Vec2::new(-94.1, 2339.5);
    assert!(
        (terrain.roads.iter()).any(|r| r.bridge
            && r.width > 6.0
            && r.points.iter().any(|p| p.distance(bridge) < 3.0))
    );
    let aisles = (terrain.roads.iter()).filter(|road| road.aisle).count();
    assert!(
        terrain.lots.len() > 50 && aisles > 50,
        "{} lots, {aisles} aisles",
        terrain.lots.len()
    );
    for edge in &network.edges {
        let road = &terrain.roads[edge.road as usize];
        assert!(!road.aisle, "a parking aisle in the network");
        // (Nor is the two-lane bridge that leads to nothing but the lot.)
        assert!(
            !(road.bridge && road.points.iter().any(|p| p.distance(bridge) < 3.0)),
            "the lot's bridge in the network"
        );
        for lane in &edge.lanes {
            for &p in &lane.points {
                assert!(!lot.contains(p), "a lane at {p} in REWE Baunach's lot");
                assert!(
                    !terrain.in_lot(p, road.width / 2.0 + 4.0),
                    "a lane at {p} deep in a parking lot"
                );
            }
        }
    }
    let catalogue = crate::catalogue::builtin();
    let spots: Vec<_> = (Spawner::new(&network).spots.into_iter())
        .filter(|spot| spot.2.distance(rewe) < 400.0)
        .collect();
    assert!(spots.len() > 20, "{} spots round the lot", spots.len());
    let mut rng = Rng(4242);
    let mut cars: Vec<TrafficCar> = Vec::new();
    for (k, &(leg, s, p)) in spots.iter().enumerate().step_by(3) {
        if cars
            .iter()
            .all(|car| car.body.position.xz().distance(p) > SPAWN_GAP)
        {
            let temper = Temperament::roll(&mut rng);
            let world = (&catalogue, &network, &terrain);
            let mut car = TrafficCar::new(world, 0, 0, leg, s, temper, 900 + k as u64);
            car.id = cars.len() as u32 + 1;
            cars.push(car);
        }
    }
    let dt = 1.0 / 30.0;
    for _ in 0..120 * 30 {
        step_all((&network, &terrain), &mut cars, &[], true, dt);
        for car in cars.iter().filter(|car| !car.gone) {
            let p = car.body.position.xz();
            assert!(
                !lot.contains(p),
                "a traffic car at {p} in REWE Baunach's lot"
            );
        }
    }
}

#[test]
fn traffic_waits_at_a_level_crossing_while_the_train_passes() {
    // A driver 60 m before a crossing as the train, on its way out, is some 300 m short
    // of it. The driver stops before the rails, waits while
    // the train goes over, then drives on across.
    use crate::net::daytime::GameClock;
    use crate::rail::{LENGTH, Railway, Train};
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let railway = Railway::new(&terrain);
    // A crossing with a lane 60 m up to it (the first along the line).
    let lane_to = |crossing: &crate::terrain::LevelCrossing| {
        (0..network.edges.len())
            .flat_map(|e| {
                [true, false].map(|forward| Leg {
                    edge: e as u32,
                    forward,
                })
            })
            .find_map(|leg| {
                // Where the lane passes the crossing.
                let lane = network.lane(leg);
                let (k, t) = (0..lane.points.len() - 1).find_map(|k| {
                    let (a, b) = (lane.points[k], lane.points[k + 1]);
                    let t = ((crossing.at - a).dot(b - a) / a.distance_squared(b).max(1e-6))
                        .clamp(0.0, 1.0);
                    (a.lerp(b, t).distance(crossing.at) < 15.0).then_some((k, t))
                })?;
                let at = lane.at[k] + t * (lane.at[k + 1] - lane.at[k]);
                (at > 70.0).then_some((leg, at - 60.0))
            })
    };
    let (crossing, (leg, s)) = (railway.crossings[0].iter())
        .find_map(|c| Some((*c, lane_to(c)?)))
        .expect("a crossing with a lane up to it");
    let timetable = &railway.timetables[0];
    let rate = GameClock::default().rate;
    let coming = (0..7200)
        .find(|&u| {
            let pose = timetable.pose(f64::from(u) * rate, rate);
            pose.speed > 0.0 && (crossing.along - pose.along - 300.0).abs() < 20.0
        })
        .expect("the train on its way to the crossing");
    let clock = GameClock::new(120.0, f64::from(coming) * rate / 3600.0);
    let world = (&catalogue, &network, &terrain);
    let mut car = on_route(world, &[leg], s, 7);
    let hull = Train::hull();
    let dt = 1.0 / 60.0;
    let (mut waited, mut across) = (0.0, false);
    for step in 0..60 * 60 {
        let time = f64::from(step) * f64::from(dt);
        let closed = railway.closed(&terrain, &clock, time);
        let train = &railway.trains(&terrain, &clock, time)[0];
        let vehicles = [car.vehicle(None)];
        let overhang = vehicles[0].half_length - car.wheels.wheelbase / 2.0;
        let driver = car.driver.as_mut().expect("driving");
        driver.train = driver.held_by_train(overhang, &closed);
        drive(&mut car, 0, &vehicles, &network, &terrain, dt);
        let placed = hull.placed(train.body.position, train.body.rotation);
        assert!(
            car.placed_hull().contact(&placed).is_none(),
            "{time:.1} s: ran into the train"
        );
        let driver = car.driver.as_ref().expect("driving");
        if driver.speed < 0.1 && !closed.is_empty() {
            waited += dt;
        }
        // Over the rails only once the train is well past.
        let over = car.body.position.xz().distance(crossing.at) < 3.0;
        if over {
            assert!(
                (train.pose.along - crossing.along).abs() > LENGTH / 2.0,
                "{time:.1} s: on the crossing with the train"
            );
            across = true;
        }
        if across && car.body.position.xz().distance(crossing.at) > 30.0 {
            break;
        }
    }
    assert!(waited > 5.0, "waited {waited} s");
    assert!(across, "never went across");
}

/// A queue backed up past a level crossing (a player's car standing a little way past
/// it): the first driver fits beyond the rails and stops there, the next ones wait
/// before them, and when the train comes over, nobody stands on the rails and nobody is
/// hit; once the player's car is gone they drive on across.
#[test]
fn a_queue_past_a_level_crossing_keeps_off_the_rails() {
    use crate::net::daytime::GameClock;
    use crate::rail::{Railway, Train};
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let railway = Railway::new(&terrain);
    // The lane over rails with the most room past them, and legs leading up to it
    // for 150 m at least.
    let legs = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
    let (leg, rails) = (legs.clone())
        .filter(|&leg| network.legal(leg) && !network.edges[leg.edge as usize].single)
        .filter_map(|leg| Some((leg, *network.rails(leg).first()?)))
        .max_by(|a, b| {
            let room = |(leg, r): (Leg, f32)| network.lane(leg).length() - r;
            room(*a).total_cmp(&room(*b))
        })
        .expect("a lane over rails");
    let mut route = vec![leg];
    let mut before = rails;
    while before < 150.0 {
        let first = route[0];
        let back = (legs.clone())
            .filter(|&p| p.edge != first.edge && !network.edges[p.edge as usize].single)
            .find(|&p| network.next(p).any(|n| n == first))
            .expect("a way up to it");
        before += network.lane(back).length();
        route.insert(0, back);
    }
    // Where `d` before the rails is: on which leg of the route, how far along its lane.
    let before_rails = |d: f32| {
        let mut left = before - d;
        for (i, &leg) in route.iter().enumerate() {
            let length = network.lane(leg).length();
            if left < length {
                return (i, left);
            }
            left -= length;
        }
        unreachable!()
    };
    let lane = network.lane(leg);
    let crossing = (railway.crossings[0].iter())
        .min_by(|a, b| {
            let d = |c: &crate::terrain::LevelCrossing| c.at.distance(lane.point(rails));
            d(a).total_cmp(&d(b))
        })
        .copied()
        .unwrap();
    // The player's car, its back far enough past the rails for one car.
    let world = (&catalogue, &network, &terrain);
    let mut cars: Vec<TrafficCar> = (0..3)
        .map(|k| {
            let (i, s) = before_rails(60.0 + 25.0 * k as f32);
            on_route(world, &route[i..], s, 3 + k)
        })
        .collect();
    let length = 2.0 * cars[0].hull.half.z;
    let visitor = {
        let mut car = TrafficCar::parked(&catalogue, 0, 0);
        let half = car.hull.half.z;
        let at = rails + 4.5 + length + STANDSTILL_GAP + 3.0 + half;
        let (p, d) = (lane.point(at), lane.direction(at));
        let axle = car.wheels.wheelbase / 2.0;
        car.body.position.y = f32::NEG_INFINITY;
        car.place(&terrain, p + d * axle, p - d * axle, 0.0, 0.0);
        Visitor {
            body: car.body.clone(),
            hull: car.hull,
            horn: false,
        }
    };
    // The train 80 s off the crossing when the cars set off.
    let timetable = &railway.timetables[0];
    let rate = GameClock::default().rate;
    let arrives = |u: u32| {
        let pose = timetable.pose(f64::from(u) * rate, rate);
        (pose.along - crossing.along).abs() < 10.0
    };
    let at = (100..7200)
        .find(|&u| arrives(u) && !(u - 80..u).any(arrives))
        .expect("the train at the crossing");
    let clock = GameClock::new(120.0, f64::from(at - 80) * rate / 3600.0);
    let hull = Train::hull();
    // Whether a car reaches onto the rails' bed (its box within 2.2 m of the line's
    // middle there).
    let (_, way) = terrain.rail_lines[0].at(crossing.along);
    let on_rails = |car: &TrafficCar| {
        let placed = car.placed_hull();
        let across = way.perp();
        let middle = (placed.center.xz() - crossing.at).dot(across);
        let reach = (placed.axes.iter().zip(placed.half.to_array()))
            .map(|(axis, half)| axis.xz().dot(across).abs() * half)
            .sum::<f32>();
        middle.abs() - reach < 2.2
    };
    let dt = 1.0 / 30.0;
    let (mut waited, mut passed, mut across) = (0.0f32, false, 0);
    for step in 0..150 * 30 {
        let time = f64::from(step) * f64::from(dt);
        let closed = railway.closed(&terrain, &clock, time);
        let here = (closed.iter()).any(|c| c.at.distance(crossing.at) < 1.0);
        passed |= here;
        // The player's car drives off once the train's gone.
        let visitors: &[Visitor] = if passed && !here {
            &[]
        } else {
            std::slice::from_ref(&visitor)
        };
        let train = &railway.trains(&terrain, &clock, time)[0];
        let vehicles: Vec<Vehicle> = (cars.iter().map(|car| car.vehicle(None)))
            .chain(visitors.iter().map(|v| Vehicle::of(&v.body, &v.hull, None)))
            .collect();
        {
            let mut refs: Vec<(&mut TrafficCar, Realm)> =
                cars.iter_mut().map(|car| (car, Realm::NORMAL)).collect();
            give_way(&network, &mut refs, &vehicles, time, dt);
        }
        for (i, car) in cars.iter_mut().enumerate() {
            let overhang = vehicles[i].half_length - car.wheels.wheelbase / 2.0;
            let driver = car.driver.as_mut().expect("driving");
            driver.train = driver.held_by_train(overhang, &closed);
            drive(car, i, &vehicles, &network, &terrain, dt);
        }
        let placed = hull.placed(train.body.position, train.body.rotation);
        for (i, car) in cars.iter().enumerate() {
            assert!(
                car.placed_hull().contact(&placed).is_none(),
                "{time:.1} s: car {i} ran into the train"
            );
            for other in &cars[i + 1..] {
                assert!(car.placed_hull().contact(&other.placed_hull()).is_none());
            }
            if here {
                assert!(!on_rails(car), "{time:.1} s: car {i} on the rails");
            }
        }
        let standing = cars.iter().all(|c| c.driver.as_ref().unwrap().speed < 0.1);
        if standing && here {
            waited += dt;
        }
        across = (cars.iter())
            .filter(|c| (c.body.position.xz() - crossing.at).dot(lane.direction(rails)) > 10.0)
            .count();
        if across == 3 {
            break;
        }
    }
    println!("the queue stood {waited:.1} s while the train came by; {across} across in the end");
    assert!(passed, "the train came");
    assert!(
        waited > 5.0,
        "the queue stood while the train came: {waited} s"
    );
    assert_eq!(across, 3, "all drove on across");
}
