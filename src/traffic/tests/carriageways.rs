//! The motorway: changing lanes, merging, leaving, a long run.

use super::*;

/// A driver on the carriageway `leg`, `s` along it in lane `lane` (`motorway::Lanes`)
/// with `temper`, going `speed`.
fn in_lane(
    world: (&Shared, &Network, &Terrain),
    (leg, s, lane): (Leg, f32, i8),
    temper: Temperament,
    speed: f32,
    seed: u64,
) -> TrafficCar {
    let (_, network, terrain) = world;
    let mut car = set_off(world, leg, s, temper, speed, seed);
    assert!(network.edges[leg.edge as usize].carriageway);
    let wheelbase = car.wheels.wheelbase;
    let driver = car.driver.as_mut().unwrap();
    driver.lanes = Some(motorway::Lanes::new(lane));
    let (front, direction) = driver.front(&driver.path);
    driver.rear = front - direction * wheelbase;
    let rear = driver.rear;
    car.place(terrain, front, rear, speed, 0.0);
    car
}

/// Where a car is along `leg`'s lane (its middle, m).
fn along_lane(network: &Network, leg: Leg, car: &TrafficCar) -> f32 {
    let lane = network.lane(leg);
    let p = car.body.position.xz();
    let mut best = (f32::INFINITY, 0.0);
    for k in 0..lane.points.len() - 1 {
        let d = lane.points[k + 1] - lane.points[k];
        let t = ((p - lane.points[k]).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let q = lane.points[k] + d * t;
        if q.distance(p) < best.0 {
            best = (q.distance(p), lane.at[k] + t * d.length());
        }
    }
    best.1
}

/// A keen driver coming up behind a slow one in the right lane of the motorway passes
/// it in the left lane and goes back right; the slow one keeps right.
#[test]
fn a_fast_driver_passes_a_slow_one_on_the_left() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let leg = a_carriageway(&network);
    let slow = Temperament::keen(0.7);
    let fast = Temperament::keen(KEEN.1);
    let mut cars = vec![
        in_lane(
            world,
            (leg, 400.0, 0),
            slow,
            slow.speed * network::MOTORWAY,
            1,
        ),
        in_lane(
            world,
            (leg, 250.0, 0),
            fast,
            fast.speed * network::MOTORWAY,
            2,
        ),
    ];
    let (mut lanes, mut time, mut out) = (vec![0i8], 0.0, None);
    let mut slowest: f32 = f32::INFINITY;
    while time < 60.0 {
        let crashed = step_all((&network, &terrain), &mut cars, &[], false, 1.0 / 60.0);
        assert_eq!(crashed, 0);
        time += 1.0 / 60.0;
        let (Some(a), Some(b)) = (cars[0].driver.as_ref(), cars[1].driver.as_ref()) else {
            break;
        };
        assert_eq!(a.lanes.unwrap().lane, 0, "the slow one keeps right");
        let lane = b.lanes.unwrap().lane;
        if *lanes.last().unwrap() != lane {
            lanes.push(lane);
            out.get_or_insert(time);
        }
        slowest = slowest.min(b.speed);
        let ahead = along_lane(&network, leg, &cars[1]) - along_lane(&network, leg, &cars[0]);
        if lanes.len() >= 3 && ahead > 50.0 {
            break;
        }
    }
    let ahead = along_lane(&network, leg, &cars[1]) - along_lane(&network, leg, &cars[0]);
    println!(
        "lanes {lanes:?}, out after {:.1} s, slowest {:.0} km/h, {ahead:.0} m ahead after \
         {time:.1} s",
        out.unwrap_or(f32::NAN),
        slowest * 3.6
    );
    assert_eq!(lanes, [0, 1, 0], "out to the left and back");
    assert!(ahead > 50.0);
    assert!(
        slowest > slow.speed * network::MOTORWAY + 2.0,
        "it didn't wait behind"
    );
}

/// A keen driver in the right lane coming up to a player's car going slower in the
/// left lane doesn't pass it on the right: it keeps behind it.
#[test]
fn nobody_passes_on_the_right() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let leg = a_carriageway(&network);
    let fast = Temperament::keen(KEEN.1);
    let mut cars = vec![in_lane(world, (leg, 200.0, 0), fast, 36.0, 3)];
    // The player's car: 100 km/h in the left lane, from 120 m ahead.
    let (mut at, speed) = (320.0, 100.0 / 3.6);
    let mut player = TrafficCar::parked(&catalogue, 0, 0);
    player.body.position.y = f32::NEG_INFINITY;
    let half = player.wheels.wheelbase / 2.0;
    let lane = network.lane(leg);
    let mut behind = f32::INFINITY;
    for _ in 0..40 * 60 {
        let middle = lane.point(at)
            + overtaking::left(lane.direction(at)) * {
                motorway::middle(&network.across(leg, at), 1)
            };
        let d = lane.direction(at);
        player.place(&terrain, middle + d * half, middle - d * half, speed, 0.0);
        let visitor = Visitor {
            body: player.body.clone(),
            hull: player.hull,
            horn: false,
        };
        let crashed = step_all(
            (&network, &terrain),
            &mut cars,
            &[visitor],
            false,
            1.0 / 60.0,
        );
        assert_eq!(crashed, 0);
        at += speed / 60.0;
        behind = behind.min(at - along_lane(&network, leg, &cars[0]));
    }
    let driver = cars[0].driver.as_ref().unwrap();
    println!(
        "at least {behind:.0} m behind the player's car, going {:.0} km/h in lane {}",
        driver.speed * 3.6,
        driver.lanes.unwrap().lane
    );
    assert!(behind > 5.0, "passed on the right");
    assert!(driver.speed < speed + 1.0);
}

/// Drivers coming up to a player's car standing in the right lane of the motorway go
/// round it in the left lane (nothing holds the carriageway for good).
#[test]
fn drivers_go_round_a_car_standing_on_the_motorway() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let leg = a_carriageway(&network);
    let lane = network.lane(leg);
    let at = 600.0;
    let mut player = TrafficCar::parked(&catalogue, 0, 0);
    player.body.position.y = f32::NEG_INFINITY;
    let half = player.wheels.wheelbase / 2.0;
    let (p, d) = (lane.point(at), lane.direction(at));
    player.place(&terrain, p + d * half, p - d * half, 0.0, 0.0);
    let visitor = Visitor {
        body: player.body.clone(),
        hull: player.hull,
        horn: false,
    };
    let mut cars: Vec<TrafficCar> = (0..3)
        .map(|k| {
            let temper = Temperament::keen(0.9 + 0.1 * k as f32);
            let speed = temper.speed * network::MOTORWAY;
            in_lane(
                world,
                (leg, 300.0 - 60.0 * k as f32, 0),
                temper,
                speed,
                5 + k as u64,
            )
        })
        .collect();
    let mut time = 0.0;
    while time < 60.0 {
        let crashed = step_all(
            (&network, &terrain),
            &mut cars,
            std::slice::from_ref(&visitor),
            false,
            1.0 / 60.0,
        );
        assert_eq!(crashed, 0);
        time += 1.0 / 60.0;
        if cars
            .iter()
            .all(|car| along_lane(&network, leg, car) > at + 20.0)
        {
            break;
        }
    }
    let slowest = (cars.iter())
        .map(|car| car.driver.as_ref().unwrap().speed)
        .fold(f32::INFINITY, f32::min);
    println!(
        "all three past the standing car after {time:.1} s, the slowest going {:.0} km/h by then",
        slowest * 3.6
    );
    assert!(time < 60.0, "all got past");
}

/// A calm driver behind a slow one doesn't pull out in front of an aggressive one
/// coming fast in the left lane: it waits until that one has gone by, then passes.
#[test]
fn a_calm_driver_doesnt_cut_in_front_of_a_faster_one() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let leg = a_carriageway(&network);
    let slow = Temperament::keen(0.7);
    let calm = Temperament::keen(KEEN.0);
    let wild = Temperament::aggressive(1.0, 0.0);
    let mut cars = vec![
        in_lane(
            world,
            (leg, 330.0, 0),
            slow,
            slow.speed * network::MOTORWAY,
            1,
        ),
        in_lane(
            world,
            (leg, 290.0, 0),
            calm,
            slow.speed * network::MOTORWAY,
            2,
        ),
        in_lane(
            world,
            (leg, 200.0, 1),
            wild,
            wild.speed * network::MOTORWAY,
            3,
        ),
    ];
    let (mut time, mut out, mut hardest) = (0.0, None, 0.0f32);
    let mut speed = cars[2].driver.as_ref().unwrap().speed;
    while time < 40.0 && out.is_none() {
        let crashed = step_all((&network, &terrain), &mut cars, &[], false, 1.0 / 60.0);
        assert_eq!(crashed, 0);
        time += 1.0 / 60.0;
        let wild = cars[2].driver.as_ref().unwrap();
        hardest = hardest.max((speed - wild.speed) * 60.0);
        speed = wild.speed;
        if cars[1].driver.as_ref().unwrap().lanes.unwrap().lane == 1 {
            let gap = along_lane(&network, leg, &cars[2]) - along_lane(&network, leg, &cars[1]);
            out = Some((time, gap));
        }
    }
    let (time, gap) = out.expect("the calm one passed");
    println!(
        "the calm one pulled out after {time:.1} s, {gap:.0} m behind the aggressive one, \
         which braked at most {hardest:.1} m/s²"
    );
    assert!(gap > 0.0, "pulled out in front of it");
    assert!(hardest < 1.0);
}

/// The carriageway legs back from `last` (the way they're driven, one leading into the
/// next) at least `back` before its start, ending with it, and where on the first one's
/// lane that is; none if the carriageway ends before (near the map's edge).
fn upstream(network: &Network, last: Leg, back: f32) -> Option<(Vec<Leg>, f32)> {
    let mut route = vec![last];
    let mut far = 0.0;
    while far < back {
        let node = network.start(route[0]);
        let before = (network.nodes[node as usize].edges.iter())
            .map(|&edge| Leg {
                edge,
                forward: network.edges[edge as usize].ends[1] == node,
            })
            .find(|&leg| {
                leg.edge != route[0].edge
                    && network.legal(leg)
                    && network.edges[leg.edge as usize].carriageway
            })?;
        far += network.lane(before).length();
        route.insert(0, before);
    }
    let s = far - back;
    Some((route, s))
}

/// A driver along `route` from `s` along its first leg's lane, in lane `lane` there,
/// with `temper`, going `speed`.
fn on_carriageway(
    world: (&Shared, &Network, &Terrain),
    (route, s, lane): (&[Leg], f32, i8),
    temper: Temperament,
    speed: f32,
    seed: u64,
) -> TrafficCar {
    let (_, _, terrain) = world;
    let mut car = on_route(world, route, s, seed);
    let wheelbase = car.wheels.wheelbase;
    let driver = car.driver.as_mut().unwrap();
    driver.temper = temper;
    driver.speed = speed;
    driver.shifter.cruise(speed);
    driver.lanes = Some(motorway::Lanes::new(lane));
    let (front, direction) = driver.front(&driver.path);
    driver.rear = front - direction * wheelbase;
    let rear = driver.rear;
    car.place(terrain, front, rear, speed, 0.0);
    car
}

/// The first ramp onto a carriageway with a merge lane: the ramp's leg and the
/// carriageway's leg it joins.
fn a_merge(network: &Network) -> (Leg, Leg) {
    let legs = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
    legs.filter(|&leg| network.legal(leg) && slip(network, leg))
        .find_map(|ramp| {
            let on = network.next(ramp).find(|&next| {
                network.edges[next.edge as usize].carriageway && network.has_turn_lanes(next)
            })?;
            Some((ramp, on))
        })
        .expect("a ramp onto a merge lane")
}

/// A driver merging this slow waits for a gap (m/s).
const WAITING: f32 = 3.0;

/// What became of a driver coming up a ramp to a stream of drivers on the carriageway
/// (in its right lane at `stream` m before where the ramp joins, all liking 120 km/h,
/// keeping to that lane unless `polite`, then free to move over): how long it waited in the merge
/// lane (slower than `WAITING`, s), how many crashed, how hard anyone on the carriageway braked (m/s²), and
/// between which of the stream it ended up (how many are ahead of it once it's in),
/// and whether any of the stream was in the left lane while it was merging.
fn merging(stream: &[f32], polite: bool) -> (f32, usize, f32, usize, bool) {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (ramp, on) = a_merge(&network);
    let s = network.lane(ramp).length() - 60.0;
    let mut merger = on_route(world, &[ramp, on], s, 7);
    merger.driver.as_mut().unwrap().speed = 15.0;
    let speed = 120.0 / 3.6;
    let temper = Temperament::keen(speed / network::MOTORWAY);
    let mut cars = vec![merger];
    for (n, &back) in stream.iter().enumerate() {
        let (route, s) = upstream(&network, on, back).expect("a carriageway leading in");
        let mut car = on_carriageway(world, (&route, s, 0), temper, speed, 11 + n as u64);
        if !polite {
            car.driver.as_mut().unwrap().lanes.as_mut().unwrap().look = 1e9;
        }
        cars.push(car);
    }
    let (mut stood, mut crashed, mut hardest) = (0.0, 0, 0.0f32);
    let mut speeds: Vec<f32> = cars
        .iter()
        .map(|c| c.driver.as_ref().unwrap().speed)
        .collect();
    let (mut merged, mut moved) = (None, false);
    let dt = 1.0 / 60.0;
    for _ in 0..90 * 60 {
        crashed += step_all((&network, &terrain), &mut cars, &[], false, dt);
        for (k, car) in cars.iter().enumerate() {
            let Some(driver) = car.driver.as_ref() else {
                continue;
            };
            if k > 0 && driver.lanes.is_some() {
                hardest = hardest.max((speeds[k] - driver.speed) / dt);
            }
            speeds[k] = driver.speed;
        }
        let Some(driver) = cars[0].driver.as_ref() else {
            break;
        };
        let Some(lanes) = driver.lanes else {
            continue;
        };
        if lanes.merging && driver.speed < WAITING {
            stood += dt;
        }
        moved |= lanes.merging
            && (cars[1..].iter())
                .filter_map(|c| c.driver.as_ref()?.lanes)
                .any(|l| l.lane > 0);
        if lanes.lane == 0 && merged.is_none() {
            let mine = cars[0].body.position.xz();
            let heading = (cars[0].body.rotation * Vec3::NEG_Z).xz();
            let ahead = (cars[1..].iter())
                .filter(|c| (c.body.position.xz() - mine).dot(heading) > 0.0)
                .count();
            merged = Some(ahead);
        }
        if merged.is_some() && driver.lanes.is_some_and(|l| l.change.is_none()) {
            // Once in, a few seconds more for the others behind.
            if cars
                .iter()
                .all(|c| c.driver.as_ref().is_none_or(|d| d.speed > 5.0))
            {
                break;
            }
        }
    }
    (stood, crashed, hardest, merged.expect("it merged"), moved)
}

/// A driver merges from the merge lane into a stream with gaps (one every 5.4 s) without
/// stopping, and nobody brakes hard for it.
#[test]
fn a_driver_merges_into_a_stream_with_gaps() {
    let (stood, crashed, hardest, ahead, _) = merging(&[60.0, 240.0, 420.0, 600.0], false);
    println!(
        "waited {stood:.1} s, {crashed} crashed, the hardest braking {hardest:.1} m/s², \
         in behind {ahead}"
    );
    assert_eq!(crashed, 0);
    assert_eq!(stood, 0.0);
    assert!(ahead < 4, "into a gap");
    assert!(hardest < 3.0);
}

/// A polite driver coming up to one merging moves over to the left lane for it (the
/// left lane being free).
#[test]
fn a_polite_driver_moves_over_for_one_merging() {
    let (_, crashed, _, ahead, moved) = merging(&[120.0], true);
    println!("moved over: {moved}, in behind {ahead}");
    assert_eq!(crashed, 0);
    assert!(moved);
}

/// With no gap in the stream (one every 1.6 s) a driver waits at the end of the merge
/// lane and goes once the stream's by; nobody brakes hard for it.
#[test]
fn a_driver_waits_at_the_merge_lanes_end_for_a_gap() {
    let stream: Vec<f32> = (0..8).map(|k| 40.0 + 55.0 * k as f32).collect();
    let (stood, crashed, hardest, ahead, _) = merging(&stream, false);
    println!(
        "waited {stood:.1} s, {crashed} crashed, the hardest braking {hardest:.1} m/s², \
         in behind {ahead}"
    );
    assert_eq!(crashed, 0);
    assert!(stood > 0.0 && stood < 30.0, "waited {stood} s");
    assert_eq!(ahead, stream.len(), "behind the stream");
    assert!(hardest < 3.0);
}

/// Bound for the first exit past where the merge lane off `a_merge`'s ramp closes: the
/// route from the ramp to it (the ramp, the carriageway, the slip road).
fn to_the_exit_past_a_merge(network: &Network) -> Vec<Leg> {
    let (ramp, on) = a_merge(network);
    let mut route = vec![ramp];
    for leg in carriageway_on(network, on, 3000.0) {
        route.push(leg);
        if let Some(off) = network.next(leg).find(|&next| slip(network, next)) {
            route.push(off);
            return route;
        }
    }
    panic!("no exit past {on:?}");
}

/// Up the ramp into a stream with gaps, a driver bound for an exit past where its merge
/// lane closes merges as any other; one in the stream bound for the same exit keeps to
/// the through lane until the exit lane opens. Neither drives on in the right-hand lane's
/// place where it's closed (in the through lane's cars' way, unseen by them: they ran into
/// each other there), nobody crashes, and both take the exit.
#[test]
fn drivers_bound_for_an_exit_past_a_merge_lanes_end_merge_first() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let route = to_the_exit_past_a_merge(&network);
    let (ramp, on, off) = (route[0], route[1], *route.last().unwrap());
    let speed = 120.0 / 3.6;
    let temper = Temperament::keen(speed / network::MOTORWAY);
    let s = network.lane(ramp).length() - 60.0;
    let mut merger = on_route(world, &route, s, 7);
    merger.driver.as_mut().unwrap().speed = 15.0;
    let mut cars = vec![merger];
    let bound = [0, 4];
    for (n, back) in [60.0, 240.0, 420.0, 600.0].into_iter().enumerate() {
        let (mut legs, s) = upstream(&network, on, back).expect("a carriageway leading in");
        if bound.contains(&(n + 1)) {
            legs.extend(&route[2..]);
        }
        cars.push(on_carriageway(
            world,
            (&legs, s, 0),
            temper,
            speed,
            11 + n as u64,
        ));
    }
    let (mut crashed, mut rode, mut out) = (0, Vec::new(), [false; 2]);
    let dt = 1.0 / 60.0;
    for _ in 0..90 * 60 {
        crashed += step_all((&network, &terrain), &mut cars, &[], false, dt);
        for (b, &k) in bound.iter().enumerate() {
            let Some(d) = cars[k].driver.as_ref() else {
                continue;
            };
            out[b] |= d.route[0] == off;
            // In the right-hand lane where it's closed, short of the corner off.
            let off_next = d.route.get(1) == Some(&off)
                && d.path
                    .seam
                    .is_some_and(|seam| d.along > seam - 2.0 * CORNER);
            if d.lanes.is_some_and(|l| l.lane < 0 && l.change.is_none())
                && d.path.beside(d.along).0.open < 0.5
                && !off_next
                && !rode.contains(&k)
            {
                rode.push(k);
            }
        }
        if out == [true; 2] {
            break;
        }
    }
    println!("{crashed} crashed, rode a closed lane: {rode:?}, took the exit: {out:?}");
    assert_eq!(crashed, 0);
    assert!(
        rode.is_empty(),
        "drove on where the lane's closed: {rode:?}"
    );
    assert_eq!(out, [true; 2], "took the exit");
}

/// A driver whose route leaves the motorway, coming along in the left lane, moves over
/// to the right lane and into the exit lane in time (not at the last moment) and takes
/// the ramp.
#[test]
fn a_driver_leaves_at_its_exit() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let legs = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
    // (With 400 m of carriageway before it: not one near the map's edge.)
    let (ramp, (mut route, s)) = legs
        .filter(|&leg| network.legal(leg) && network.edges[leg.edge as usize].carriageway)
        .find_map(|leg| {
            let ramp = network.next(leg).find(|&next| slip(&network, next))?;
            Some((ramp, upstream(&network, leg, 400.0)?))
        })
        .expect("a carriageway with a ramp off it");
    route.push(ramp);
    let temper = Temperament::keen(1.0);
    let mut car = on_carriageway(world, (&route, s, 1), temper, 36.0, 4);
    let mut changes = Vec::new();
    let mut last = 1;
    let mut took = false;
    for _ in 0..60 * 60 {
        step_all(
            (&network, &terrain),
            std::slice::from_mut(&mut car),
            &[],
            false,
            1.0 / 60.0,
        );
        let Some(driver) = car.driver.as_ref() else {
            break;
        };
        if slip(&network, driver.route[0]) {
            took = true;
            break;
        }
        let lane = driver.lanes.map_or(last, |l| l.lane);
        if lane != last {
            // How far before the exit (where the route's ramp begins).
            let i = driver.route.iter().position(|&l| l == ramp).unwrap();
            changes.push((lane, driver.path.legs[i].0 - driver.along));
            last = lane;
        }
    }
    println!("lane changes (lane, m before the exit): {changes:?}");
    assert!(took, "took the ramp");
    assert_eq!(changes.iter().map(|c| c.0).collect::<Vec<_>>(), [0, -1]);
    assert!(changes.iter().all(|c| c.1 > 50.0), "in time");
}

/// Five minutes of mixed drivers on the motorway around the interchange: cars come in
/// at both carriageways' ends at the map's edge (one every 3–9 s each way, in the right
/// lane or the left where the right one's taken) and up the ramps (one every 15–45 s
/// each), and go where they leave the map or off the ramps; wrecks go after 30 s.
/// Nobody stands for good (gridlock), few crash; prints the mean speed in each lane.
#[test]
fn a_long_run_on_the_motorway() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let edges = &network.edges;
    let legs = || {
        (0..edges.len() as u32)
            .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }))
            .filter(|&leg| network.legal(leg))
    };
    // Where cars come in: the carriageways' legs nothing leads into (at the map's
    // edge), and the ramps onto a merge lane.
    let leads_in = |leg: Leg| {
        let node = network.start(leg);
        (network.nodes[node as usize].edges.iter()).any(|&e| {
            e != leg.edge
                && [true, false].into_iter().any(|forward| {
                    let other = Leg { edge: e, forward };
                    network.legal(other) && network.end(other) == node
                })
        })
    };
    let mut entries: Vec<(Leg, bool)> = legs()
        .filter(|&leg| edges[leg.edge as usize].carriageway && !leads_in(leg))
        .map(|leg| (leg, false))
        .collect();
    assert_eq!(entries.len(), 2, "the carriageways' ends");
    entries.extend(
        legs()
            .filter(|&leg| slip(&network, leg))
            .filter_map(|ramp| {
                let on = network.next(ramp).next()?;
                (edges[on.edge as usize].carriageway && network.has_turn_lanes(on))
                    .then_some((ramp, true))
            }),
    );
    let mut rng = Rng(4242);
    let mut next: Vec<f32> = entries.iter().map(|_| rng.next() * 5.0).collect();
    let mut cars: Vec<TrafficCar> = Vec::new();
    // Per car: aggressive, whether its crash was counted, how long it's stood (s), how
    // long since it crashed (s).
    let mut about: Vec<(bool, bool, f32, f32)> = Vec::new();
    let (mut came, mut crashes, mut wild_crashes, mut through, mut off) = (0, 0, 0, 0, 0);
    let mut longest: f32 = 0.0;
    let mut lane_speeds = [(0.0f64, 0u64); 3];
    let (mut steps, mut spent) = (0u64, std::time::Duration::ZERO);
    let dt = 1.0 / 60.0;
    for step in 0..300 * 60 {
        let time = step as f32 * dt;
        for (i, &(leg, ramp)) in entries.iter().enumerate() {
            if time < next[i] {
                continue;
            }
            let temper = Temperament::roll(&mut rng);
            let speed = if ramp {
                15.0
            } else {
                temper.speed * network::MOTORWAY
            };
            let s = 20.0;
            let p = network.lane(leg).point(s);
            let room = |p: Vec2| {
                cars.iter()
                    .all(|c| c.body.position.xz().distance(p) > SPAWN_TIME * speed)
            };
            // In the right lane, else the left one.
            let lanes: &[i8] = if ramp { &[0] } else { &[0, 1] };
            let Some(&lane) = lanes.iter().find(|&&lane| {
                let left = network.across(leg, s);
                let d = network.lane(leg).direction(s);
                room(p + overtaking::left(d) * motorway::middle(&left, lane))
            }) else {
                next[i] = time + 0.5;
                continue;
            };
            let chassis = (rng.next() * catalogue.chassis.len() as f32) as usize;
            let chassis = chassis.min(catalogue.chassis.len() - 1);
            let seed = rng.0;
            let mut car = TrafficCar::new(world, chassis, 0, leg, s, temper, seed);
            if !ramp {
                car = on_carriageway(world, (&[leg], s, lane), temper, speed, seed);
                let driver = car.driver.as_mut().unwrap();
                driver.shifter =
                    Shifter::new(Powertrain::factory(&catalogue, chassis), temper.eager);
                driver.shifter.cruise(speed);
            }
            cars.push(car);
            about.push((temper.aggressive, false, 0.0, 0.0));
            came += 1;
            next[i] = time
                + if ramp {
                    rng.range((15.0, 45.0))
                } else {
                    rng.range((3.0, 9.0))
                };
        }
        let started = std::time::Instant::now();
        step_all((&network, &terrain), &mut cars, &[], true, dt);
        spent += started.elapsed();
        steps += cars.len() as u64;
        let mut k = 0;
        while k < cars.len() {
            let car = &cars[k];
            let a = &mut about[k];
            if car.crashed && !a.1 {
                a.1 = true;
                crashes += 1;
                wild_crashes += usize::from(a.0);
            }
            if car.crashed {
                a.3 += dt;
            }
            let gone = car.gone || a.3 > 30.0;
            through += usize::from(car.gone);
            let left = car.driver.as_ref().is_some_and(|d| {
                let leg = d.route[0];
                !edges[leg.edge as usize].carriageway && !slip(&network, leg)
            });
            off += usize::from(left);
            if let Some(d) = car.driver.as_ref() {
                a.2 = if d.speed < CRAWLING { a.2 + dt } else { 0.0 };
                longest = longest.max(a.2);
                if let Some(l) = d.lanes.filter(|l| l.change.is_none()) {
                    let i = (l.lane + 1).clamp(0, 2) as usize;
                    lane_speeds[i].0 += f64::from(d.speed);
                    lane_speeds[i].1 += 1;
                }
            }
            if gone || left {
                cars.swap_remove(k);
                about.swap_remove(k);
            } else {
                k += 1;
            }
        }
    }
    let mean = |(sum, n): (f64, u64)| (sum / n.max(1) as f64 * 3.6, n as f64 / 60.0);
    let [merge, right, left] = lane_speeds.map(mean);
    println!(
        "{came} cars came, {through} left the map, {off} drove off the ramps; {crashes} \
         crashed ({wild_crashes} aggressive); the longest anyone stood {longest:.1} s; \
         mean speeds: right lane {:.0} km/h ({:.0} car-s), left lane {:.0} ({:.0}), merge \
         and exit lanes {:.0} ({:.0}); {:.1} µs a car a step",
        right.0,
        right.1,
        left.0,
        left.1,
        merge.0,
        merge.1,
        spent.as_secs_f64() * 1e6 / steps as f64
    );
    // (The network ends short of the edge barricades, the exit in the north beyond. The
    // carriageways are too long to drive end to end in the time, so those through are
    // nearly all cars up the ramps near their ends. Which cars come (the chassis drawn
    // evenly from the catalogue's, the rolls after them) is a random sample: over other
    // seeds `through` is about 50 with a spread of 2 to 3, the same with any one chassis
    // alone, so the bound is some four spreads below, whatever the catalogue holds.)
    assert!(came > 100 && through > 40 && off > 3);
    assert!(longest < 60.0, "someone stood {longest} s");
    assert!(crashes <= 4, "{crashes} crashed");
    assert!(right.1 > left.1, "keeping right");
}

/// The carriageway's legs on from `leg` (itself first), keeping to the carriageway at
/// each node, for at least `length` m or to where it ends.
fn carriageway_on(network: &Network, leg: Leg, length: f32) -> Vec<Leg> {
    let mut legs = vec![leg];
    let mut far = network.lane(leg).length();
    while far < length {
        let last = *legs.last().unwrap();
        let Some(next) = network
            .next(last)
            .find(|&n| network.edges[n.edge as usize].carriageway && n.edge != last.edge)
        else {
            break;
        };
        far += network.lane(next).length();
        legs.push(next);
    }
    legs
}

/// The ramps onto a carriageway's merge lane, with the carriageway's leg each joins.
fn ramps(network: &Network) -> Vec<(Leg, Leg)> {
    let legs = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
    legs.filter(|&leg| network.legal(leg) && slip(network, leg))
        .filter_map(|ramp| {
            let on = network.next(ramp).find(|&next| {
                network.edges[next.edge as usize].carriageway && network.has_turn_lanes(next)
            })?;
            Some((ramp, on))
        })
        .collect()
}

/// Alone up each ramp onto a merge lane, a driver liking the limit merges before the
/// merge lane's end and is up to `UP_TO_SPEED` within `UP_WITHIN` of coming onto the
/// carriageway (where it runs on that far; one ramp near an end is too short): nothing on
/// the way slows it down (a path that kept weaving into the right-hand lane after its
/// merge lane closed held cars at 70-80 km/h for a kilometre and more).
#[test]
fn cars_up_every_ramp_get_up_to_speed() {
    /// The speed (m/s), and within how far of coming onto the carriageway (m).
    const UP_TO_SPEED: f32 = 110.0 / 3.6;
    const UP_WITHIN: f32 = 800.0;
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let ramps = ramps(&network);
    let mut measured = 0;
    for &(ramp, on) in &ramps {
        let mut route = vec![ramp];
        route.extend(carriageway_on(&network, on, 2.0 * UP_WITHIN));
        let runs_on: f32 = route[1..].iter().map(|&l| network.lane(l).length()).sum();
        let mut car = on_route(world, &route, 20.0, 7);
        car.driver.as_mut().unwrap().speed = 15.0;
        let mut cars = vec![car];
        let dt = 1.0 / 60.0;
        let (mut driven, mut came_on, mut merged, mut up) = (0.0, None, false, None);
        for _ in 0..90 * 60 {
            step_all((&network, &terrain), &mut cars, &[], false, dt);
            let Some(d) = cars[0].driver.as_ref() else {
                break;
            };
            driven += d.speed * dt;
            if came_on.is_none() && network.edges[d.route[0].edge as usize].carriageway {
                came_on = Some(driven);
            }
            merged |= d.lanes.is_some_and(|l| l.lane >= 0 && l.change.is_none());
            if let Some(came_on) = came_on
                && d.speed >= UP_TO_SPEED
            {
                up = Some(driven - came_on);
                break;
            }
        }
        println!(
            "up {ramp:?} onto {on:?} (on for {runs_on:.0} m): merged {merged}, up to speed \
             {up:?} m after coming on"
        );
        assert!(merged, "up {ramp:?}: merged");
        if runs_on > 2.0 * UP_WITHIN {
            measured += 1;
            assert!(up.is_some_and(|up| up < UP_WITHIN), "up {ramp:?}: {up:?} m");
        }
    }
    assert!(measured > 10, "{measured} of {} ramps", ramps.len());
}
