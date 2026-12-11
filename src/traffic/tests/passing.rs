//! Overtaking on two-way roads.

use super::*;

/// A straight stretch of a two-way road with a lane each way, `length` long within one
/// edge (no junction on it), its limit no more than `top` (m/s): its leg, where it
/// starts along its lane, and which way it goes.
pub(super) fn a_straight(network: &Network, length: f32, top: f32) -> (Leg, f32, Vec2) {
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
/// before it's gone by; an aggressive one pulls out at once and gets past. (500 m off: a
/// pass takes longer than that, counted from what the car speeds up.)
#[test]
fn aggressive_drivers_pass_where_calm_ones_dont() {
    let calm = with_one_coming(Temperament::keen(0.92), 500.0);
    let wild = with_one_coming(Temperament::aggressive(0.5, -1.0), 500.0);
    println!("calm (out early, past, crashed): {calm:?}; aggressive: {wild:?}");
    assert!(!calm.0 && !calm.2, "calm: {calm:?}");
    assert!(wild.0 && wild.1, "aggressive: {wild:?}");
}

/// Drivers behind slow ones along a long winding road: whenever one pulls out, the
/// bends for 150 m ahead let it go well faster than the one it passes.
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
                // The bends for 150 m on let it go well faster than the one it passes.
                let path = &driver.path;
                let first = path.at.partition_point(|&a| a <= driver.along);
                let slowest = (first..path.points.len())
                    .take_while(|&k| path.at[k] - driver.along <= 150.0)
                    .map(|k| driver.temper.bend(path.bends[k]))
                    .fold(f32::INFINITY, f32::min);
                let passed = cars[0].driver.as_ref().unwrap().speed;
                println!(
                    "pulled out at {:.0} km/h behind one at {:.0}, bends allowing {:.0}",
                    driver.speed * 3.6,
                    passed * 3.6,
                    slowest * 3.6
                );
                assert!(slowest >= passed + 5.0, "pulled out into a bend");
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
/// behind it gets past it, one after another; nobody touches anyone.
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

/// What a passing driver's body did over a pass, from pulling out until back in its lane:
/// the most its heading was off the way its middle moved (deg), the most it turned from
/// the road's direction (deg) and how fast (deg/s), its top speed (m/s), and how long the
/// pass took (s).
#[derive(Debug, Default)]
struct PassSeen {
    slip: f32,
    yaw: f32,
    turning: f32,
    top: f32,
    took: f32,
}

/// Steps `cars` (and `visitors`) for at most `seconds`, watching `cars[1]` pass along a
/// road going `direction`; nobody touches anyone.
fn watch_pass(
    (network, terrain): (&Network, &Terrain),
    cars: &mut [TrafficCar],
    visitors: &[Visitor],
    direction: Vec2,
    seconds: f32,
) -> PassSeen {
    let dt = 1.0 / 60.0;
    let mut seen = PassSeen::default();
    let (mut was, mut heading_was) = (cars[1].body.position.xz(), None);
    let mut out_at = None;
    for step in 0..(seconds / dt) as usize {
        assert_eq!(step_all((network, terrain), cars, visitors, true, dt), 0);
        let car = &cars[1];
        let driver = car.driver.as_ref().unwrap();
        let at = car.body.position.xz();
        let moved = at - was;
        was = at;
        let t = step as f32 * dt;
        let heading = (car.body.rotation * Vec3::NEG_Z).xz().normalize();
        let turned = heading_was.map(|h: Vec2| h.angle_to(heading).abs().to_degrees() / dt);
        heading_was = Some(heading);
        if driver.overtake.is_some() && out_at.is_none() {
            out_at = Some(t);
        }
        let Some(out_at) = out_at else {
            continue;
        };
        if moved.length() > 0.01 {
            seen.slip = seen.slip.max(heading.angle_to(moved).abs().to_degrees());
        }
        seen.yaw = seen.yaw.max(heading.angle_to(direction).abs().to_degrees());
        seen.turning = seen.turning.max(turned.unwrap_or(0.0));
        seen.top = seen.top.max(driver.speed);
        if driver.overtake.is_none() {
            seen.took = t - out_at;
            return seen;
        }
    }
    panic!("still passing after {seconds} s: {seen:?}");
}

/// Passing a slow driver on a straight, a keen one moves out and back in smoothly (no
/// step in its steering, its body pointing where it goes, as a car's on its wheels), and
/// floors it while out: it gets near the limit.
#[test]
fn a_pass_is_a_smooth_lane_change() {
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
    let seen = watch_pass((&network, &terrain), &mut cars, &[], direction, 40.0);
    println!("{:.0} km/h limit: {seen:?}", limit * 3.6);
    assert!(seen.slip < 2.0, "pointing where it goes: {seen:?}");
    assert!(seen.yaw < 10.0 && seen.turning < 15.0, "smooth: {seen:?}");
    assert!(seen.top > 0.85 * limit, "floored it: {seen:?}");
}

/// A player's car standing in the lane on a straight: a driver coming up behind it goes
/// round it into the other lane at speed; one standing behind it pulls out at a walk,
/// floors it once out, and is past and back in within a few seconds.
#[test]
fn a_driver_goes_round_a_standing_car_briskly() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (leg, s, direction) = a_straight(&network, 400.0, 100.0 / 3.6);
    let limit = network.limit(leg, s);
    let lane = network.lane(leg);
    let visitor = {
        let at = s + 100.0;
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
    // (The first car is gone: the one watched is `cars[1]`.)
    let pass = |s: f32, speed: f32| {
        let mut cars = vec![
            set_off(world, reverse(leg), 0.0, Temperament::keen(0.5), 0.0, 3),
            set_off(world, leg, s, Temperament::keen(KEEN.1), speed, 5),
        ];
        cars[0].driver = None;
        cars[0].gone = true;
        let visitors = std::slice::from_ref(&visitor);
        watch_pass((&network, &terrain), &mut cars, visitors, direction, 60.0)
    };
    let coming = pass(s, 0.5 * limit);
    let length = 2.0 * TrafficCar::parked(&catalogue, 0, 0).hull.half.z;
    let standing = pass(s + 100.0 - overtaking::ROUND_GAP - length, 0.0);
    println!(
        "{:.0} km/h limit; coming up: {coming:?}; standing behind: {standing:?}",
        limit * 3.6
    );
    assert!(coming.slip < 2.0 && coming.yaw < 10.0, "{coming:?}");
    assert!(coming.top > 0.6 * limit, "{coming:?}");
    assert!(standing.slip < 6.0 && standing.yaw < 25.0, "{standing:?}");
    assert!(standing.top > 9.0 && standing.took < 9.0, "{standing:?}");
}
