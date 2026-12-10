//! The narrow part at the Baunach bridge: waiting, taking turns, convoys.

use super::*;

/// The Baunach bridge's single-lane legs, in order, with at least 100 m of legs before
/// and after them on the wider road either side.
fn the_baunach_bridge(terrain: &Terrain, network: &Network) -> Vec<Leg> {
    let frame = terrain.frame.expect("Gerach has its frame");
    let (x, z) = frame.to_local(49.98847, 10.85255);
    let spot = Vec2::new(x as f32, z as f32);
    let near = |e: usize| {
        let lane = &network.edges[e].lanes[0];
        (lane.points.iter())
            .map(|p| p.distance(spot))
            .fold(f32::INFINITY, f32::min)
    };
    let first = (0..network.edges.len())
        .filter(|&e| network.edges[e].single)
        .min_by(|&a, &b| near(a).total_cmp(&near(b)))
        .expect("single-lane edges");
    assert!(near(first) < 40.0, "the bridge is single-lane");
    let single = |leg: Leg| network.edges[leg.edge as usize].single;
    // On from `leg` through the single-lane legs, to the wider road's leg beyond.
    let on = |mut leg: Leg| {
        let mut legs = Vec::new();
        loop {
            let ways: Vec<Leg> = network.next(leg).collect();
            assert_eq!(ways.len(), 1, "a joint, no junction");
            leg = ways[0];
            legs.push(leg);
            if !single(leg) {
                return legs;
            }
        }
    };
    let mut route: Vec<Leg> = on(Leg {
        edge: first as u32,
        forward: false,
    })
    .into_iter()
    .map(|leg| Leg {
        edge: leg.edge,
        forward: !leg.forward,
    })
    .rev()
    .collect();
    route.push(Leg {
        edge: first as u32,
        forward: true,
    });
    route.extend(on(*route.last().unwrap()));
    let back = |leg: Leg| Leg {
        edge: leg.edge,
        forward: !leg.forward,
    };
    let length = |legs: &[Leg]| -> f32 { legs.iter().map(|&l| network.lane(l).length()).sum() };
    let mut before = length(&route[..1]);
    while before < 100.0 {
        let way = back(
            network
                .next(back(route[0]))
                .next()
                .expect("the road goes on"),
        );
        before += network.lane(way).length();
        route.insert(0, way);
    }
    let mut after = 0.0;
    while after < 100.0 {
        let way = network
            .next(*route.last().unwrap())
            .next()
            .expect("the road goes on");
        after += network.lane(way).length();
        route.push(way);
    }
    route
}

/// A driver crosses the Baunach bridge (single-lane, a pinch point of a wider road):
/// its lane runs into the middle before the bridge without a kink or braking for it,
/// it drives on the centreline over the bridge and back out into its lane beyond.
#[test]
fn a_driver_crosses_the_baunach_bridge() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let route = the_baunach_bridge(&terrain, &network);
    let after = *route.last().unwrap();
    let mut car = on_route(world, &route, 0.0, 3);
    let seen = drive_along(world, &mut car, &[], |car| {
        car.driver.as_ref().unwrap().route[0] == after
    });
    assert_eq!(seen.last().unwrap().0, after, "got over the bridge");
    let single = |leg: Leg| network.edges[leg.edge as usize].single;
    // The bridge and the legs either side of it.
    let first = route.iter().position(|&leg| single(leg)).unwrap();
    let last_single = route.iter().rposition(|&leg| single(leg)).unwrap();
    let near = &route[first - 1..=last_single + 1];
    let (mut off_middle, mut kink, mut slowest, mut last) =
        (0.0f32, 0.0f32, f32::INFINITY, None::<(Leg, f32)>);
    let (mut on_bridge, mut widest) = (0, 0.0f32);
    for &(leg, s, front, speed, _) in seen.iter().filter(|seen| near.contains(&seen.0)) {
        let (_, right) = across(&terrain, &network, leg, front);
        slowest = slowest.min(speed);
        // Not in the corners at the joints.
        let length = network.lane(leg).length();
        if s < CORNER + 2.0 || s > length - CORNER - 2.0 {
            last = None;
            continue;
        }
        if let Some((was, r)) = last
            && was == leg
        {
            kink = kink.max((right - r).abs());
        }
        last = Some((leg, right));
        if single(leg) {
            off_middle = off_middle.max(right.abs());
            on_bridge += 1;
        }
    }
    // In its lane on the wider road (before the merge).
    for &(leg, _, front, _, _) in seen.iter().filter(|seen| !single(seen.0)) {
        widest = widest.max(across(&terrain, &network, leg, front).1);
    }
    println!(
        "{} legs; {on_bridge} steps on the single lane, {off_middle:.3} m off its middle at \
         worst; {widest:.2} m right of the centreline beside it, {kink:.3} m sideways a \
         step at most, slowest {:.0} km/h",
        route.len(),
        slowest * 3.6
    );
    assert!(on_bridge > 60);
    assert!(
        off_middle < 0.2,
        "{off_middle} m off the single lane's middle"
    );
    assert!(widest > 1.4, "in its lane on the wider road: {widest} m");
    assert!(kink < 0.05, "{kink} m sideways in a step");
    assert!(slowest > 5.0, "slowed to {slowest} m/s");
}

/// How a driver got through the Baunach bridge (`cross`): from which side (0 the
/// route's way, 1 back), when it came, went in and came out (s), how long it was held
/// at the waiting line (s), and how far from the line its front bumper stood held (m).
#[derive(Debug, Default, Clone)]
struct Crossing {
    side: usize,
    came: f32,
    went_in: Option<f32>,
    came_out: Option<f32>,
    held: f32,
    stood: Option<f32>,
}

/// Drivers coming to the Baunach bridge from both sides (`arrivals`: when, from which
/// side; each starts at the start of its side's route, once no car is within 20 m of
/// it), with a player's car standing in the middle of the bridge until `player` (s),
/// stepped as `step` does (who goes in, `admit`, then each driver) until all are
/// through (each goes 3 s after it's out) or `until` (s). No car touches another or the
/// player's. How each got through.
fn cross(arrivals: &[(f32, usize)], player: f32, until: f32) -> Vec<Crossing> {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let there = the_baunach_bridge(&terrain, &network);
    let back: Vec<Leg> = (there.iter().rev())
        .map(|leg| Leg {
            edge: leg.edge,
            forward: !leg.forward,
        })
        .collect();
    let routes = [there, back];
    let single = |leg: Leg| network.edges[leg.edge as usize].single;
    // The player's car, in the middle of the bridge.
    let visitor = {
        let middle: Vec<Leg> = routes[0].iter().copied().filter(|&l| single(l)).collect();
        let lane = network.lane(middle[middle.len() / 2]);
        let (p, d) = (
            lane.point(lane.length() / 2.0),
            lane.direction(lane.length() / 2.0),
        );
        let mut car = TrafficCar::parked(&catalogue, 0, 0);
        let half = car.wheels.wheelbase / 2.0;
        car.body.position.y = f32::INFINITY;
        car.place(&terrain, p + d * half, p - d * half, 0.0, 0.0);
        Visitor {
            body: car.body.clone(),
            hull: car.hull,
            horn: false,
        }
    };
    let dt = 1.0 / 30.0;
    let (mut cars, mut who): (Vec<TrafficCar>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut crossings: Vec<Crossing> = Vec::new();
    let mut waiting: Vec<(f32, usize)> = arrivals.to_vec();
    let mut time = 0.0;
    while time < until && !(waiting.is_empty() && cars.is_empty()) {
        // New drivers where there's room.
        waiting.retain(|&(when, side)| {
            if when > time {
                return true;
            }
            let start = network.lane(routes[side][0]).point(0.0);
            if cars
                .iter()
                .any(|c| c.body.position.xz().distance(start) < 20.0)
            {
                return true;
            }
            let mut car = on_route(world, &routes[side], 0.0, 17 + crossings.len() as u64);
            car.id = crossings.len() as u32 + 1;
            cars.push(car);
            who.push(crossings.len());
            crossings.push(Crossing {
                side,
                came: time,
                ..Default::default()
            });
            false
        });
        let visitors: Vec<&Visitor> = (time < player).then_some(&visitor).into_iter().collect();
        let vehicles: Vec<Vehicle> = (cars.iter())
            .map(|car| car.vehicle(None))
            .chain(visitors.iter().map(|v| Vehicle::of(&v.body, &v.hull, None)))
            .collect();
        let at: Vec<(Vec2, Realm)> = (visitors.iter())
            .map(|v| (v.body.position.xz(), Realm::NORMAL))
            .collect();
        let mut refs: Vec<(&mut TrafficCar, Realm)> =
            cars.iter_mut().map(|car| (car, Realm::NORMAL)).collect();
        admit(&network, &mut refs, &at, dt);
        for (i, car) in cars.iter_mut().enumerate() {
            drive(car, i, &vehicles, &network, &terrain, dt);
        }
        time += dt;
        for i in 0..cars.len() {
            for j in i + 1..cars.len() {
                let state = |car: &TrafficCar| {
                    let d = car.driver.as_ref().unwrap();
                    format!(
                        "at {:.1} going {:.1} m/s on {:?}, {:?}",
                        car.body.position.xz(),
                        d.speed,
                        d.route[0],
                        d.narrow
                    )
                };
                assert!(
                    cars[i]
                        .placed_hull()
                        .contact(&cars[j].placed_hull())
                        .is_none(),
                    "drivers {:?} ({}) and {:?} ({}) touched at {time:.1} s",
                    crossings[who[i]],
                    state(&cars[i]),
                    crossings[who[j]],
                    state(&cars[j]),
                );
            }
            for v in &visitors {
                let hull = v.hull.placed(v.body.position, v.body.rotation);
                assert!(
                    cars[i].placed_hull().contact(&hull).is_none(),
                    "ran into the player's car"
                );
            }
        }
        // What each did.
        let mut done = Vec::new();
        for (i, car) in cars.iter().enumerate() {
            let seen = &mut crossings[who[i]];
            let driver = car.driver.as_ref().expect("still driving");
            if let Some(approach) = driver.narrow.filter(|a| a.held) {
                seen.held += dt;
                if driver.speed < STANDING {
                    seen.stood = Some(approach.to_line);
                }
            }
            let inside = single(driver.route[0]);
            if inside && seen.went_in.is_none() {
                seen.went_in = Some(time);
            }
            if !inside && seen.went_in.is_some() && seen.came_out.is_none() {
                seen.came_out = Some(time);
            }
            // Gone on a little way (not into the sharp corners at the junctions
            // farther on, where two cars passing at a crawl may touch).
            if seen.came_out.is_some_and(|out| time - out > 3.0)
                || driver.route[0] == *routes[seen.side].last().unwrap()
            {
                done.push(i);
            }
        }
        for &i in done.iter().rev() {
            cars.remove(i);
            who.remove(i);
        }
    }
    for seen in &crossings {
        println!("{seen:?}");
    }
    crossings
}

/// Whether a driver was held for a while, standing at its waiting line if it stopped
/// (it may have crept up to it slowly enough not to), or else (`stopped`) standing there.
fn waited_at_the_line(seen: &Crossing, stopped: bool) -> bool {
    let at_line = |d: f32| (-COMMITTED..1.5).contains(&d);
    seen.held > 1.0
        && if stopped {
            seen.stood.is_some_and(at_line)
        } else {
            seen.stood.is_none_or(at_line)
        }
}

/// Two drivers coming to the Baunach bridge from both ends at once: one waits at its
/// line while the other crosses, then goes; no standoff on the bridge.
#[test]
fn two_drivers_take_turns_at_the_baunach_bridge() {
    let seen = cross(&[(0.0, 0), (0.0, 1)], 0.0, 120.0);
    assert!(
        seen.iter().all(|s| s.came_out.is_some()),
        "both got through"
    );
    let (waited, went): (Vec<_>, Vec<_>) = seen.iter().partition(|s| s.held > 0.0);
    let ([waited], [went]) = (&waited[..], &went[..]) else {
        panic!("one waited, the other didn't");
    };
    assert!(waited_at_the_line(waited, false));
    assert!(waited.went_in.unwrap() >= went.came_out.unwrap());
}

/// Three drivers following each other to the Baunach bridge all go in; one coming the
/// other way after them waits until the last is out.
#[test]
fn a_convoy_follows_in_at_the_baunach_bridge() {
    let seen = cross(&[(0.0, 0), (3.0, 0), (6.0, 0), (12.0, 1)], 0.0, 120.0);
    assert!(seen.iter().all(|s| s.came_out.is_some()), "all got through");
    let (convoy, other): (Vec<_>, Vec<_>) = seen.iter().partition(|s| s.side == 0);
    assert!(convoy.iter().all(|s| s.held == 0.0), "the convoy went in");
    let last_out = convoy
        .iter()
        .map(|s| s.came_out.unwrap())
        .fold(0.0, f32::max);
    assert!(waited_at_the_line(other[0], false));
    assert!(other[0].went_in.unwrap() >= last_out);
}

/// A stream of drivers to the Baunach bridge from one side and one coming the other
/// way: once it waits, the stream's later drivers wait for it; it goes when those let
/// in before it are out, then the stream goes on.
#[test]
fn the_sides_take_turns_at_the_baunach_bridge() {
    let mut arrivals: Vec<(f32, usize)> = (0..14).map(|k| (3.0 * k as f32, 0)).collect();
    arrivals.insert(3, (8.0, 1));
    let seen = cross(&arrivals, 0.0, 180.0);
    assert!(seen.iter().all(|s| s.came_out.is_some()), "all got through");
    let other = seen.iter().find(|s| s.side == 1).unwrap();
    let stream: Vec<&Crossing> = seen.iter().filter(|s| s.side == 0).collect();
    assert!(waited_at_the_line(other, false));
    let (before, after): (Vec<&&Crossing>, Vec<&&Crossing>) =
        (stream.iter()).partition(|s| s.went_in.unwrap() < other.went_in.unwrap());
    println!(
        "{} of the stream before it, {} after; it waited {:.1} s",
        before.len(),
        after.len(),
        other.held
    );
    assert!(!before.is_empty() && after.len() >= 5, "it got a turn");
    for s in &before {
        assert!(s.came_out.unwrap() <= other.went_in.unwrap());
    }
    for s in &after {
        assert!(s.went_in.unwrap() >= other.came_out.unwrap());
    }
    assert!(
        waited_at_the_line(after[0], true),
        "the stream waited for it"
    );
}

/// A player's car standing on the Baunach bridge (pointing the way traffic goes) holds
/// a driver at the waiting line, not behind it on the bridge; once it's gone, the
/// driver crosses.
#[test]
fn a_players_car_on_the_baunach_bridge_holds_traffic_at_the_line() {
    let seen = cross(&[(0.0, 0)], 40.0, 120.0);
    let [seen] = &seen[..] else { unreachable!() };
    assert!(waited_at_the_line(seen, true));
    assert!(seen.held > 15.0, "held while the player's car was there");
    assert!(seen.went_in.unwrap() >= 40.0);
    assert!(seen.came_out.is_some(), "crossed once it was gone");
}

/// Drivers coming to the Baunach bridge from both sides for four minutes (each side
/// one every 15–45 s): every one gets through, none waits long. (Coming more often the
/// sides take turns car by car, about 15 s a car, and the queues grow.)
#[test]
fn nobody_waits_for_good_at_the_baunach_bridge() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut arrivals = Vec::new();
    for side in [0, 1] {
        let mut time = rng.range((0.0, 10.0));
        while time < 240.0 {
            arrivals.push((time, side));
            time += rng.range((15.0, 45.0));
        }
    }
    arrivals.sort_by(|a, b| a.0.total_cmp(&b.0));
    let seen = cross(&arrivals, 0.0, 400.0);
    let longest = seen.iter().map(|s| s.held).fold(0.0, f32::max);
    let through = (seen.iter())
        .map(|s| s.came_out.unwrap_or(f32::INFINITY) - s.came)
        .fold(0.0, f32::max);
    let waited = seen.iter().filter(|s| s.held > 0.0).count();
    println!(
        "{} drivers, {waited} waited, the longest {longest:.1} s; the slowest through in \
         {through:.1} s",
        seen.len()
    );
    assert_eq!(seen.len(), arrivals.len(), "all came");
    assert!(seen.iter().all(|s| s.came_out.is_some()), "all got through");
    assert!(waited > 3, "they met");
    assert!(longest < 60.0, "{longest} s");
}
