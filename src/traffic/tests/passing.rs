//! Overtaking on two-way roads.

use super::*;

/// A straight stretch of a two-way road with a lane each way, `length` long within one
/// edge (no junction on it), its limit no more than `top` (m/s): its leg, where it
/// starts along its lane, and which way it goes.
fn a_straight(network: &Network, length: f32, top: f32) -> (Leg, f32, Vec2) {
    let legs = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
    for leg in legs {
        let edge = &network.edges[leg.edge as usize];
        let lane = network.lane(leg);
        if edge.oneway != 0 || edge.single || lane.length() < length + 60.0 {
            continue;
        }
        let mut s = 30.0;
        while s + length < lane.length() - 30.0 {
            let (a, b) = (lane.point(s), lane.point(s + length));
            let direction = (b - a).normalize();
            let straight = (lane.points.iter().zip(&lane.at))
                .filter(|(_, at)| (s..s + length).contains(*at))
                .all(|(p, _)| direction.perp_dot(*p - a).abs() < 2.0);
            let slow = (0..=(length / 20.0) as usize)
                .all(|k| network.limit(leg, s + 20.0 * k as f32) <= top);
            if straight && slow {
                return (leg, s, direction);
            }
            s += 50.0;
        }
    }
    panic!("no straight {length} m long");
}

/// The other way along a leg.
fn reverse(leg: Leg) -> Leg {
    Leg {
        edge: leg.edge,
        forward: !leg.forward,
    }
}

/// A slow driver (going under half the limit) on a straight, a keen one behind it: it
/// pulls out signalling left, passes, pulls back in signalling right, and is ahead of
/// it; nobody touches anyone.
#[test]
fn a_driver_passes_a_slow_driver_on_a_straight() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (leg, s, direction) = a_straight(&network, 400.0, 100.0 / 3.6);
    let limit = network.limit(leg, s);
    let slow = Temperament::keen(0.45);
    let mut cars = vec![
        set_off(world, leg, s + 25.0, slow, 0.45 * limit, 3),
        set_off(world, leg, s, Temperament::keen(KEEN.1), 0.45 * limit, 5),
    ];
    let looks = FactoryLooks::default().get(&catalogue, 0, 0);
    let (mut left, mut right, mut passed_at) = (false, false, None);
    let dt = 1.0 / 60.0;
    for step in 0..40 * 60 {
        assert_eq!(step_all((&network, &terrain), &mut cars, &[], true, dt), 0);
        let shown = cars[1].motion(&looks).lamps.indicators;
        left |= shown == [true, false];
        right |= shown == [false, true];
        let ahead = (cars[1].body.position - cars[0].body.position)
            .xz()
            .dot(direction);
        if ahead > 10.0 && passed_at.is_none() {
            passed_at = Some(step as f32 * dt);
        }
        if passed_at.is_some() && cars[1].driver.as_ref().unwrap().overtake.is_none() {
            break;
        }
    }
    println!(
        "{:.0} km/h limit: passed after {passed_at:?} s",
        limit * 3.6
    );
    assert!(passed_at.is_some(), "got past");
    assert!(left && right, "signalled out and back in");
    assert!(
        cars[1].driver.as_ref().unwrap().overtake.is_none(),
        "back in its lane"
    );
}

/// How a driver of `temper` behind a slow one on a straight did with another coming
/// the other way from `coming` m ahead: whether it pulled out while that one was still
/// ahead of it, and whether it got past the slow one; and whether anyone crashed.
fn with_one_coming(temper: Temperament, coming: f32) -> (bool, bool, bool) {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (leg, s, direction) = a_straight(&network, 400.0, 100.0 / 3.6);
    let limit = network.limit(leg, s);
    let back = network.lane(reverse(leg)).length() - s - coming;
    let mut cars = vec![
        set_off(
            world,
            leg,
            s + 20.0,
            Temperament::keen(0.45),
            0.45 * limit,
            3,
        ),
        set_off(world, leg, s, temper, 0.45 * limit, 5),
        set_off(world, reverse(leg), back, Temperament::keen(1.0), limit, 7),
    ];
    let (mut early, mut crashed) = (false, false);
    let dt = 1.0 / 60.0;
    for _ in 0..40 * 60 {
        crashed |= step_all((&network, &terrain), &mut cars, &[], true, dt) > 0;
        if crashed {
            break;
        }
        let ahead = |a: &TrafficCar, b: &TrafficCar| {
            (a.body.position - b.body.position).xz().dot(direction)
        };
        let out = cars[1]
            .driver
            .as_ref()
            .is_some_and(|d| d.overtake.is_some());
        early |= out && ahead(&cars[2], &cars[1]) > 0.0;
    }
    let past = (cars[1].body.position - cars[0].body.position)
        .xz()
        .dot(direction)
        > 0.0;
    (early, past, crashed)
}

/// Behind a slow driver with one coming the other way, a calm driver doesn't pull out
/// before it's gone by; an aggressive one pulls out at once and gets past.
#[test]
fn aggressive_drivers_pass_where_calm_ones_dont() {
    let calm = with_one_coming(Temperament::keen(0.92), 400.0);
    let wild = with_one_coming(Temperament::aggressive(0.5, -1.0), 400.0);
    println!("calm (out early, past, crashed): {calm:?}; aggressive: {wild:?}");
    assert!(!calm.0 && !calm.2, "calm: {calm:?}");
    assert!(wild.0 && wild.1, "aggressive: {wild:?}");
}

/// Drivers behind slow ones along a long winding road: whenever one pulls out, the
/// lane ahead runs straight (within 6 m of straight ahead) for 150 m.
#[test]
fn nobody_passes_into_a_bend() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    // The longest straight on a lane: the farthest it stays within 2 m of where it
    // heads, from anywhere on it.
    let straight = |leg: Leg| {
        let lane = network.lane(leg);
        let mut best = 0.0f32;
        let mut s = 0.0;
        while s < lane.length() {
            let (a, d) = (lane.point(s), lane.direction(s));
            let far = (lane.points.iter().zip(&lane.at))
                .find(|(p, at)| **at > s && d.perp_dot(**p - a).abs() > 2.0)
                .map_or(lane.length() - s, |(_, at)| at - s);
            best = best.max(far);
            s += 20.0;
        }
        best
    };
    // Two-way legs over 1 km long without a straight of 200 m.
    let legs: Vec<Leg> = (0..network.edges.len() as u32)
        .map(|edge| Leg {
            edge,
            forward: true,
        })
        .filter(|&leg| {
            let edge = &network.edges[leg.edge as usize];
            edge.oneway == 0
                && !edge.single
                && network.lane(leg).length() > 1000.0
                && straight(leg) < 200.0
        })
        .collect();
    assert!(!legs.is_empty(), "a long winding road");
    let (mut starts, mut steps) = (0, 0);
    for (n, &leg) in legs.iter().enumerate() {
        let lane = network.lane(leg);
        let limit = network.limit(leg, 30.0);
        let mut cars = vec![
            set_off(
                world,
                leg,
                50.0,
                Temperament::keen(0.45),
                0.45 * limit,
                3 + n as u64,
            ),
            set_off(
                world,
                leg,
                20.0,
                Temperament::keen(1.0),
                0.45 * limit,
                5 + n as u64,
            ),
        ];
        let dt = 1.0 / 60.0;
        while cars
            .iter()
            .all(|c| c.driver.as_ref().is_some_and(|d| d.route[0] == leg))
        {
            let was = cars[1].driver.as_ref().unwrap().overtake.is_some();
            step_all((&network, &terrain), &mut cars, &[], true, dt);
            steps += 1;
            let driver = cars[1].driver.as_ref().unwrap();
            if driver.overtake.is_some() && !was {
                starts += 1;
                let s = driver.start + driver.along;
                let (a, d) = (lane.point(s), lane.direction(s));
                for k in 0..15 {
                    let p = lane.point(s + 10.0 * k as f32);
                    assert!(d.perp_dot(p - a).abs() < 6.0, "pulled out into a bend");
                }
            }
        }
    }
    println!(
        "{} winding legs, {steps} steps behind slow ones, {starts} pulled out",
        legs.len()
    );
    assert!(steps > 60 * 60);
}

/// A player's car standing in the lane on a straight: the queue of drivers coming up
/// behind it gets past it, one after another, at a walk; nobody touches anyone.
#[test]
fn a_queue_gets_past_a_players_car_standing_in_the_lane() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (leg, s, direction) = a_straight(&network, 400.0, 100.0 / 3.6);
    let lane = network.lane(leg);
    let visitor = {
        let at = s + 150.0;
        let (p, d) = (lane.point(at), lane.direction(at));
        let mut car = TrafficCar::parked(&catalogue, 0, 0);
        let half = car.wheels.wheelbase / 2.0;
        car.body.position.y = f32::NEG_INFINITY;
        car.place(&terrain, p + d * half, p - d * half, 0.0, 0.0);
        Visitor {
            body: car.body.clone(),
            hull: car.hull,
            horn: false,
        }
    };
    let limit = network.limit(leg, s);
    let mut cars: Vec<TrafficCar> = (0..3)
        .map(|k| {
            let temper = Temperament::keen(0.9 + 0.1 * k as f32);
            set_off(
                world,
                leg,
                s + 40.0 - 30.0 * k as f32,
                temper,
                0.5 * limit,
                3 + k,
            )
        })
        .collect();
    let at = visitor.body.position.xz();
    let dt = 1.0 / 60.0;
    let mut time = 0.0;
    while time < 90.0 {
        let crashed = step_all(
            (&network, &terrain),
            &mut cars,
            std::slice::from_ref(&visitor),
            true,
            dt,
        );
        assert_eq!(crashed, 0, "touched at {time:.1} s");
        time += dt;
        if cars
            .iter()
            .all(|c| (c.body.position.xz() - at).dot(direction) > 20.0)
        {
            break;
        }
    }
    println!("all three past the player's car after {time:.1} s");
    assert!(time < 90.0, "all got past");
}
