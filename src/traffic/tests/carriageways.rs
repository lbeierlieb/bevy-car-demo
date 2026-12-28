//! The motorway: changing lanes, merging, leaving, a long run.

use super::*;
use crate::maths;

/// A driver on the carriageway `leg`, `s` along it in lane `lane` (`motorway::Lanes`)
/// with `temper`, going `speed`.
pub(super) fn in_lane(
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
        assert!(!a.hazards.on() && !b.hazards.on(), "no hazards passing");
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

/// A driver at motorway speed coming up to players' cars going 50 km/h side by side in
/// every lane (the tail of a slowdown) switches its hazards on braking hard, as the
/// server sends its lamps, and off once it's settled behind them.
#[test]
fn a_driver_braking_hard_on_the_motorway_warns_with_its_hazards() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let looks = FactoryLooks::default().get(&catalogue, 0, 0);
    let leg = a_carriageway(&network);
    let temper = Temperament::keen(1.0);
    let mut cars = vec![in_lane(world, (leg, 200.0, 0), temper, 36.0, 3)];
    let (mut at, speed) = (450.0, 50.0 / 3.6);
    let lane = network.lane(leg);
    let lanes = 1 + network.across(leg, at).left;
    let mut players: Vec<TrafficCar> = (0..lanes)
        .map(|_| {
            let mut player = TrafficCar::parked(&catalogue, 0, 0);
            player.body.position.y = f32::NEG_INFINITY;
            player
        })
        .collect();
    let half = players[0].wheels.wheelbase / 2.0;
    // When they went on, how fast it went then, and when off.
    let (mut on, mut off) = (None, None);
    let dt = 1.0 / 60.0;
    for step in 0..40 * 60 {
        let time = step as f32 * dt;
        let visitors: Vec<Visitor> = (players.iter_mut().enumerate())
            .map(|(k, player)| {
                let d = lane.direction(at);
                let middle = lane.point(at)
                    + overtaking::left(d) * motorway::middle(&network.across(leg, at), k as i8);
                player.place(&terrain, middle + d * half, middle - d * half, speed, 0.0);
                Visitor {
                    body: player.body.clone(),
                    hull: player.hull,
                    horn: false,
                }
            })
            .collect();
        let crashed = step_all((&network, &terrain), &mut cars, &visitors, false, dt);
        assert_eq!(crashed, 0);
        at += speed * dt;
        let driver = cars[0].driver.as_ref().unwrap();
        let lit = cars[0].motion(&looks).lamps.indicators == Lamps::HAZARDS;
        assert_eq!(lit, driver.hazards.on());
        if lit && on.is_none() {
            on = Some((time, driver.speed));
        }
        if !lit && on.is_some() && off.is_none() {
            off = Some((time, driver.speed));
        }
        if off.is_some() {
            assert!(!lit, "on again");
        }
    }
    let ((on, from), (off, to)) = (on.expect("hazards on"), off.expect("hazards off"));
    println!(
        "hazards on at {:.0} km/h after {on:.1} s, off at {:.0} km/h {:.1} s later",
        from * 3.6,
        to * 3.6,
        off - on
    );
    assert!(from > 100.0 / 3.6);
    assert!((to - speed).abs() < 3.0, "settled behind them");
    assert!(off - on < 20.0);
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

/// A driver in the catalogue's `chassis` along `route` from `s` along its first leg's
/// lane, in lane `lane` there, with `temper`, going `speed`.
fn on_carriageway(
    world: (&Shared, &Network, &Terrain),
    chassis: usize,
    (route, s, lane): (&[Leg], f32, i8),
    temper: Temperament,
    speed: f32,
    seed: u64,
) -> TrafficCar {
    let (_, _, terrain) = world;
    let mut car = on_route_in(world, chassis, route, s, seed);
    let wheelbase = car.wheels.wheelbase;
    let driver = car.driver.as_mut().unwrap();
    (driver.rolled, driver.temper) = (temper, temper);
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
        let mut car = on_carriageway(world, 0, (&route, s, 0), temper, speed, 11 + n as u64);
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
            0,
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
    let mut car = on_carriageway(world, 0, (&route, s, 1), temper, 36.0, 4);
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

/// One of the motorway's carriageways, from its end at the map's edge to its other end:
/// its legs (keeping to it at each node) and where each begins along it (m), and the
/// ramps onto its merge lanes.
struct Carriageway {
    legs: Vec<Leg>,
    at: Vec<f32>,
    length: f32,
    index: HashMap<Leg, usize>,
    ramps: Vec<Leg>,
}

impl Carriageway {
    /// Both, the one from the map's north end (−z) first.
    fn both(network: &Network) -> [Self; 2] {
        let legs = (0..network.edges.len() as u32)
            .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }))
            .filter(|&leg| network.legal(leg));
        // Its ends: the carriageways' legs nothing leads into.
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
        let mut ends: Vec<Leg> = legs
            .filter(|&leg| network.edges[leg.edge as usize].carriageway && !leads_in(leg))
            .collect();
        assert_eq!(ends.len(), 2, "the carriageways' ends");
        ends.sort_by(|a, b| {
            network
                .lane(*a)
                .point(0.0)
                .y
                .total_cmp(&network.lane(*b).point(0.0).y)
        });
        let ramps = ramps(network);
        [ends[0], ends[1]].map(|end| {
            let legs = carriageway_on(network, end, f32::INFINITY);
            let mut at = Vec::new();
            let mut length = 0.0;
            for &leg in &legs {
                at.push(length);
                length += network.lane(leg).length();
            }
            let index: HashMap<Leg, usize> =
                legs.iter().enumerate().map(|(i, &l)| (l, i)).collect();
            let ramps = (ramps.iter())
                .filter(|(_, on)| index.contains_key(on))
                .map(|&(ramp, _)| ramp)
                .collect();
            Self {
                legs,
                at,
                length,
                index,
                ramps,
            }
        })
    }

    /// The leg `x` along it is on, and how far along that leg's lane (well short of the
    /// corner into the next leg: one set down in it may first turn back, see the backlog).
    fn place(&self, network: &Network, x: f32) -> (Leg, f32) {
        let i = self.at.partition_point(|&at| at <= x).saturating_sub(1);
        let leg = self.legs[i];
        let s = (x - self.at[i]).min(network.lane(leg).length() - 2.0 * CORNER);
        (leg, s.max(0.0))
    }

    /// How far along it a driver is, if it's on it.
    fn along(&self, driver: &Driver) -> Option<f32> {
        let i = *self.index.get(&driver.route[0])?;
        Some(self.at[i] + driver.start + driver.along)
    }
}

/// How many fixed points along a carriageway its flow is counted at (evenly spaced, not
/// at its ends), and the travel times between them taken.
const CORDONS: usize = 9;

/// What a run on one carriageway measured.
#[derive(Default)]
struct MotorwayRun {
    /// Cars per minute that came in, at its end and up the ramps.
    came: f32,
    /// Cars per minute past each cordon.
    flows: Vec<f32>,
    /// Each car's speed between two cordons it went past one after the other (km/h).
    trips: Vec<f32>,
    /// The mean speed (km/h) and the car-seconds in the right lane, in those left of it,
    /// and in the merge and exit lanes.
    lanes: [(f32, f32); 3],
    /// Cars on it at the start and at the end.
    population: (usize, usize),
    /// How many left the map at its end, went off at an exit, came up a ramp onto it and
    /// moved over out of the merge lane.
    through: usize,
    off: usize,
    merged: usize,
    crashed: usize,
    /// The longest any driver stood (slower than `CRAWLING`) on it while there was no
    /// wreck on it or there hadn't been for `WRECK_GONE`, the longest at all, and the
    /// longest any waited at the end of a merge lane (s).
    stood: f32,
    stood_at_all: f32,
    waited: f32,
    /// How often a driver on it was seen facing against its lane (once a second).
    wrong_way: usize,
    /// What a car's step cost (µs).
    cost: f64,
    /// What drivers' bodies did changing lanes, by the kind of change (`ChangeKind`).
    changes: [ChangeSeen; 4],
    /// How often drivers switched their hazards on (braking hard at a slowdown's tail,
    /// `hazards`), how often of those slower than 100 km/h, and the longest they were on
    /// (s).
    hazards: usize,
    hazards_slow: usize,
    hazards_longest: f32,
}

/// The kinds of lane change on a carriageway: out of the merge lane, into the exit lane,
/// to the left and to the right between the lanes.
#[derive(Clone, Copy, Debug)]
enum ChangeKind {
    Merge,
    Exit,
    Left,
    Right,
}

impl ChangeKind {
    fn of(from: i8, to: i8) -> Self {
        match (from, to) {
            (-1, _) => Self::Merge,
            (_, -1) => Self::Exit,
            _ if to > from => Self::Left,
            _ => Self::Right,
        }
    }
}

/// What drivers' bodies did changing lanes at motorway speed (faster than 20 m/s): how
/// many changes; the most a heading was off the lanes' direction (deg) and how fast that
/// would move it across them at the speed it set off at (m/s: a change is a shape along
/// the way, as long as that speed makes it); the most it was off the way the body's
/// middle moved (deg); the most it turned in a step (deg/s); and the most the yaw rate a
/// car told (its body's angular velocity, which players' games carry it on with) was off
/// how fast it turned (deg/s, over `TURN_STEPS`).
#[derive(Clone, Copy, Debug, Default)]
struct ChangeSeen {
    count: usize,
    yaw: f32,
    sideways: f32,
    slip: f32,
    turning: f32,
    told: f32,
}

/// Steps the yaw rate a car tells is checked over (far out on the map a step's turn is
/// only a few f32 steps of its position).
const TURN_STEPS: usize = 6;

/// Wrecks go after this long (s); a queue behind one takes this long again to clear.
const WRECK_GONE: f32 = 30.0;

/// `minutes` of mixed drivers on the carriageway `which` (of `Carriageway::both`), with
/// `seed`. It starts full: drivers along all of it, as far apart as they come in at its
/// end (one every 3–9 s, in the right lane or the left where the right one's taken); more
/// come up the ramps (one every 15–45 s each), and they go where they leave the map or
/// off at the exits; wrecks go after `WRECK_GONE`. Their chassis are drawn by the
/// catalogue's traffic shares, as traffic's are.
fn motorway_run(which: usize, seed: u64, minutes: f32) -> MotorwayRun {
    motorway_run_in(which, seed, minutes, Road::DRY)
}

/// `motorway_run` with the drivers driving for `road`.
fn motorway_run_in(which: usize, seed: u64, minutes: f32, road: Road) -> MotorwayRun {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let way = &Carriageway::both(&network)[which];
    let mut rng = Rng(seed);
    let chassis = |rng: &mut Rng| rng.pick(catalogue.chassis.iter().map(|c| c.traffic));
    let cordons: Vec<f32> = (1..=CORDONS)
        .map(|k| way.length * k as f32 / (CORDONS + 1) as f32)
        .collect();
    let mut cars: Vec<TrafficCar> = Vec::new();
    // Per car: whether it came up a ramp, where it was along the carriageway, when it went
    // past each cordon, whether its crash was counted, how long it's stood and waited,
    // whether it merged.
    struct Watch {
        ramp: bool,
        x: Option<f32>,
        past: [Option<f32>; CORDONS],
        crashed: bool,
        wrecked: f32,
        stood: f32,
        waited: f32,
        merged: bool,
        change: Option<(ChangeKind, f32)>,
        seen: Option<(Vec2, Vec2)>,
        turns: std::collections::VecDeque<(Quat, f32)>,
        lit: Option<f32>,
    }
    let watch = |ramp: bool| Watch {
        change: None,
        seen: None,
        turns: default(),
        ramp,
        x: None,
        past: [None; CORDONS],
        crashed: false,
        wrecked: 0.0,
        stood: 0.0,
        waited: 0.0,
        merged: false,
        lit: None,
    };
    let mut about: Vec<Watch> = Vec::new();
    // Full from the start.
    let mut x = 20.0 + rng.next() * 100.0;
    while x < way.length - 300.0 {
        let temper = Temperament::roll(&mut rng);
        let speed = temper.speed * network::MOTORWAY;
        let (leg, s) = way.place(&network, x);
        let seed = rng.0;
        cars.push(on_carriageway(
            world,
            chassis(&mut rng),
            (&[leg], s, 0),
            temper,
            speed,
            seed,
        ));
        about.push(watch(false));
        x += rng.range((3.0, 9.0)) * speed;
    }
    let on_it = |car: &TrafficCar| {
        !car.crashed
            && car
                .driver
                .as_ref()
                .is_some_and(|d| way.index.contains_key(&d.route[0]))
    };
    let at_start = cars.iter().filter(|c| on_it(c)).count();
    let entries: Vec<(Leg, bool)> = std::iter::once((way.legs[0], false))
        .chain(way.ramps.iter().map(|&ramp| (ramp, true)))
        .collect();
    let mut next: Vec<f32> = entries.iter().map(|_| rng.next() * 5.0).collect();
    let mut run = MotorwayRun::default();
    let mut came = 0;
    let mut past = [0usize; CORDONS];
    let mut lanes = [(0.0f64, 0u64); 3];
    let mut since_wreck = f32::INFINITY;
    let (mut steps, mut spent) = (0u64, std::time::Duration::ZERO);
    let dt = 1.0 / 60.0;
    let total = (minutes * 60.0 * 60.0) as usize;
    for step in 0..total {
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
            // (Behind the line where a ramp joins with no merge lane, as traffic's spawns.)
            let line = (network.next(leg))
                .find_map(|next| motorway::join_line(&network, leg, next))
                .unwrap_or(f32::INFINITY);
            let s = (line - 2.0).clamp(0.0, 20.0);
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
            let chassis = chassis(&mut rng);
            let seed = rng.0;
            cars.push(if ramp {
                TrafficCar::new(world, chassis, 0, leg, s, temper, seed)
            } else {
                on_carriageway(world, chassis, (&[leg], s, lane), temper, speed, seed)
            });
            about.push(watch(ramp));
            came += 1;
            next[i] = time
                + if ramp {
                    rng.range((15.0, 45.0))
                } else {
                    rng.range((3.0, 9.0))
                };
        }
        let started = std::time::Instant::now();
        for car in &mut cars {
            car.meet(road);
        }
        step_all((&network, &terrain), &mut cars, &[], true, dt);
        spent += started.elapsed();
        steps += cars.len() as u64;
        since_wreck += dt;
        if cars.iter().any(|c| c.crashed && !c.gone) {
            since_wreck = 0.0;
        }
        let once_a_second = step % 60 == 0;
        let mut k = 0;
        while k < cars.len() {
            let car = &cars[k];
            let a = &mut about[k];
            if car.crashed && !a.crashed {
                a.crashed = true;
                run.crashed += 1;
            }
            if car.crashed {
                a.wrecked += dt;
            }
            run.through += usize::from(car.gone);
            let left = car.driver.as_ref().is_some_and(|d| {
                let leg = d.route[0];
                !network.edges[leg.edge as usize].carriageway && !slip(&network, leg)
            });
            run.off += usize::from(left);
            if let Some(d) = car.driver.as_ref()
                && let Some(x) = way.along(d)
            {
                // Past the cordons.
                let from = a.x.unwrap_or(x);
                for (c, &at) in cordons.iter().enumerate() {
                    if from < at && x >= at {
                        past[c] += 1;
                        a.past[c] = Some(time);
                        if c > 0
                            && let Some(before) = a.past[c - 1]
                        {
                            let trip = (at - cordons[c - 1]) / (time - before);
                            run.trips.push(trip * 3.6);
                        }
                    }
                }
                a.x = Some(x);
                // Standing, waiting to merge.
                let merging = d.lanes.is_some_and(|l| l.merging);
                let standing = d.speed < CRAWLING;
                a.waited = if standing && merging {
                    a.waited + dt
                } else {
                    0.0
                };
                a.stood = if standing && !merging {
                    a.stood + dt
                } else {
                    0.0
                };
                run.waited = run.waited.max(a.waited);
                run.stood_at_all = run.stood_at_all.max(a.stood);
                if since_wreck > WRECK_GONE {
                    run.stood = run.stood.max(a.stood);
                }
                // Hazards: on going fast, and not for long.
                if d.hazards.on() {
                    if a.lit.is_none() {
                        run.hazards += 1;
                        run.hazards_slow += usize::from(d.speed < 100.0 / 3.6);
                    }
                    let lit = a.lit.unwrap_or(0.0) + dt;
                    a.lit = Some(lit);
                    run.hazards_longest = run.hazards_longest.max(lit);
                } else {
                    a.lit = None;
                }
                // Changing lanes at motorway speed: the body points along the lanes and
                // where it moves, turns from them smoothly and as fast as it says it turns.
                let middle = car.body.position.xz();
                let heading = (car.body.rotation * Vec3::NEG_Z).xz().normalize();
                // The lanes' direction about the body's middle (along the line it would
                // keep to were it to stop moving over where it is: as the lanes go), and
                // the heading's angle off it.
                let line = |x: f32| {
                    let (p, _) = d.path.point(x);
                    let offset = (d.lanes).map_or(0.0, |l| l.offset(d.path.beside(x)));
                    p + overtaking::left(d.path.across(x)) * offset
                };
                let x = d.along - car.wheels.wheelbase / 2.0;
                let yaw = (line(x + 2.0) - line(x - 2.0)).angle_to(heading);
                let seen = a.seen.replace((middle, heading));
                a.turns
                    .push_back((car.body.rotation, car.body.angular_velocity.y));
                if a.turns.len() > TURN_STEPS + 1 {
                    a.turns.pop_front();
                }
                let change = d
                    .lanes
                    .and_then(|l| l.change.map(|(from, _)| (from, l.lane)));
                let kind = change.map(|(from, to)| ChangeKind::of(from, to));
                if kind.is_none() {
                    a.change = None;
                } else if a.change.is_none() {
                    a.change = kind.map(|kind| (kind, d.speed));
                }
                if let Some((kind, set_off)) = a.change.filter(|_| d.speed > 20.0) {
                    let c = &mut run.changes[kind as usize];
                    c.count += usize::from(seen.is_none());
                    // (Not in the path's first metres: what lay behind its start, the
                    // corner into its leg, is gone from it.)
                    if x > 2.0 {
                        c.yaw = c.yaw.max(yaw.abs().to_degrees());
                        c.sideways = c.sideways.max(set_off * maths::tan(yaw.abs()));
                    }
                    if let Some((was, heading_was)) = seen {
                        let slip = heading.angle_to(middle - was).abs().to_degrees();
                        let turned = heading_was.angle_to(heading).abs().to_degrees() / dt;
                        c.slip = c.slip.max(slip);
                        c.turning = c.turning.max(turned);
                    }
                    if a.turns.len() > TURN_STEPS {
                        let (first, _) = a.turns[0];
                        let turned = (car.body.rotation * first.inverse()).to_scaled_axis().y
                            / (TURN_STEPS as f32 * dt);
                        let said = a.turns.iter().skip(1).map(|&(_, y)| y).sum::<f32>()
                            / TURN_STEPS as f32;
                        c.told = c.told.max((said - turned).abs().to_degrees());
                    }
                } else {
                    a.seen = None;
                }
                if let Some(l) = d.lanes {
                    if a.ramp && !a.merged && l.lane >= 0 && l.change.is_none() {
                        a.merged = true;
                        run.merged += 1;
                    }
                    if l.change.is_none() {
                        let i = (l.lane + 1).clamp(0, 2) as usize;
                        lanes[i].0 += f64::from(d.speed);
                        lanes[i].1 += 1;
                    }
                }
                // Facing its lane's way.
                if once_a_second {
                    let facing = (car.body.rotation * Vec3::NEG_Z).xz();
                    let lane = network.lane(d.route[0]);
                    if facing.dot(lane.direction(d.start + d.along)) < 0.0 {
                        run.wrong_way += 1;
                    }
                }
            }
            if car.gone || left || a.wrecked > WRECK_GONE {
                cars.swap_remove(k);
                about.swap_remove(k);
            } else {
                k += 1;
            }
        }
    }
    run.came = came as f32 / minutes;
    run.flows = past.iter().map(|&n| n as f32 / minutes).collect();
    run.lanes = lanes.map(|(sum, n)| ((sum / n.max(1) as f64 * 3.6) as f32, n as f32 / 60.0));
    run.population = (at_start, cars.iter().filter(|c| on_it(c)).count());
    run.cost = spent.as_secs_f64() * 1e6 / steps as f64;
    run
}

impl MotorwayRun {
    /// The median of the trips' speeds, and the share of the trips slower than `slow`
    /// (km/h).
    fn trips(&self, slow: f32) -> (f32, f32) {
        let mut trips = self.trips.clone();
        trips.sort_by(f32::total_cmp);
        let median = trips.get(trips.len() / 2).copied().unwrap_or(0.0);
        let under = trips.iter().filter(|&&t| t < slow).count();
        (median, under as f32 / trips.len().max(1) as f32)
    }

    fn print(&self, name: &str) {
        let [merge, right, left] = self.lanes;
        let (median, _) = self.trips(0.0);
        let least = self.flows.iter().copied().fold(f32::INFINITY, f32::min);
        println!(
            "{name}: {:.1} cars a minute came; past the cordons {:.1} to {:.1} a minute; \
             {} trips between cordons, median {median:.0} km/h, slowest {:.0}; cars on it \
             {} at the start, {} at the end; {} left the map, {} went off at exits, {} \
             merged from ramps; {} crashed; hazards on {} times ({} slower than 100 km/h), \
             at most {:.1} s; stood {:.1} s with no wreck about, {:.1} s at \
             all; waited to merge {:.1} s; {} seen facing the wrong way; right lane {:.0} \
             km/h ({:.0} car-s), left {:.0} ({:.0}), merge and exit lanes {:.0} ({:.0}); \
             {:.1} µs a car a step",
            self.came,
            least,
            self.flows.iter().copied().fold(0.0, f32::max),
            self.trips.len(),
            self.trips.iter().copied().fold(f32::INFINITY, f32::min),
            self.population.0,
            self.population.1,
            self.through,
            self.off,
            self.merged,
            self.crashed,
            self.hazards,
            self.hazards_slow,
            self.hazards_longest,
            self.stood,
            self.stood_at_all,
            self.waited,
            self.wrong_way,
            right.0,
            right.1,
            left.0,
            left.1,
            merge.0,
            merge.1,
            self.cost,
        );
    }
}

impl MotorwayRun {
    /// What a run of `RUN_MINUTES` on either carriageway holds to. The bounds come from
    /// `motorway_runs_over_seeds`, which prints each measure's mean, spread and range
    /// over many seeds each way: the flow's and the speeds' sit three to four spreads
    /// short of the mean (a loss of a sixth of the flow or of the speed fails), the
    /// others past the worst seen. Re-measure with it after changing how traffic drives on
    /// the motorway, and keep the bounds that far out.
    fn check(&self) {
        self.check_health();
        self.check_flow();
    }

    /// Its health (as `check`): nobody standing or waiting for long, nobody facing the
    /// wrong way, hardly a crash, hazards only from motorway speed.
    fn check_health(&self) {
        // Health: nobody stands for long where nothing's wrecked, nobody for good (wrecks
        // go after `WRECK_GONE`, the queue behind clears), nobody waits to merge for
        // long, nobody faces the wrong way, hardly anyone crashes.
        assert!(
            self.stood < 10.0,
            "stood {:.1} s with no wreck about",
            self.stood
        );
        assert!(self.stood_at_all < 60.0, "stood {:.1} s", self.stood_at_all);
        assert!(self.waited < 20.0, "waited {:.1} s to merge", self.waited);
        assert_eq!(self.wrong_way, 0, "seen facing the wrong way");
        assert!(self.crashed <= 1, "{} crashed", self.crashed);
        // Hazards only braking hard from motorway speed, and off again once settled.
        assert_eq!(self.hazards_slow, 0, "hazards on from under 100 km/h");
        assert!(
            self.hazards_longest < 20.0,
            "hazards on {:.1} s",
            self.hazards_longest
        );
    }

    /// Its flow, speeds and lanes (as `check`).
    fn check_flow(&self) {
        let [merge, right, left] = self.lanes;
        // It fills up a little (the ramps bring more than the exits take) but doesn't
        // pile up or drain.
        let fill = self.population.1 as f32 / self.population.0 as f32;
        assert!(
            (1.05..1.5).contains(&fill),
            "{:?} cars on it",
            self.population
        );
        // The flow past the cordons.
        let flow = self.flows.iter().sum::<f32>() / self.flows.len() as f32;
        assert!(flow > 9.5, "{flow:.1} cars a minute past the cordons");
        assert!(
            self.flows.iter().all(|&f| f > 7.0),
            "past the cordons: {:?} a minute",
            self.flows
        );
        // Through traffic between the cordons at motorway speed.
        let (median, slow) = self.trips(100.0);
        assert!(self.trips.len() > 100, "{} trips", self.trips.len());
        assert!(median > 120.0, "trips at {median:.0} km/h");
        assert!(
            slow < 0.05,
            "{:.0} % of the trips under 100 km/h",
            slow * 100.0
        );
        // The lanes: drivers keep right at their speed and pass on the left, faster.
        assert!(right.0 > 115.0, "the right lane at {:.0} km/h", right.0);
        assert!(left.0 > right.0, "the left lane at {:.0} km/h", left.0);
        let passing = left.1 / (left.1 + right.1);
        assert!(
            (0.1..0.4).contains(&passing),
            "{:.0} % in the left lane",
            passing * 100.0
        );
        assert!(merge.1 > 0.0);
        // Cars come up the ramps and merge, go off at the exits and leave at its end.
        assert!(self.merged > 30, "{} merged", self.merged);
        assert!(self.off > 3, "{} went off", self.off);
        assert!(self.through > 15, "{} left the map", self.through);
    }
}

impl MotorwayRun {
    /// Every kind of lane change in the run (out of the merge lane, into the exit lane, to
    /// the left and back right) at motorway speed is a smooth move along the way driven:
    /// the body points along the lanes within a few degrees (moving across them no faster
    /// than a 4 m lane in some 4 s, 2 m/s or 3.4° at 120 km/h, and a little more where a
    /// lane opens or closes beside), where it moves (no crabbing), turns with no jump from
    /// one step to the next (the map's 1–2° kinks turn every car at up to some 40°/s for a
    /// few steps), and tells the yaw rate it turns at (the players' games carry it on with
    /// that between states).
    fn check_lane_changes(&self, name: &str) {
        let mut wrong = Vec::new();
        for kind in [
            ChangeKind::Merge,
            ChangeKind::Exit,
            ChangeKind::Left,
            ChangeKind::Right,
        ] {
            let seen = self.changes[kind as usize];
            println!("{name}, {kind:?}: {seen:?}");
            for (fails, what) in [
                (seen.count < 3, "hardly seen"),
                (seen.sideways > 2.5, "across too fast"),
                (seen.slip > 2.5, "crabbing"),
                (seen.turning > 60.0, "turning in jumps"),
                (seen.told > 3.0, "telling another yaw rate"),
            ] {
                if fails {
                    wrong.push(format!("{kind:?}: {what}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{name}: {wrong:#?}");
    }
}

/// How long the tests' runs are (min).
const RUN_MINUTES: f32 = 3.0;

/// A busy carriageway from the map's north end to its south end (`motorway_run`) holds
/// to what `MotorwayRun::check` asks: its health, flow, speeds and lanes; its lane changes
/// are smooth (`MotorwayRun::check_lane_changes`).
#[test]
fn a_busy_motorway_southbound() {
    let run = motorway_run(0, 4242, RUN_MINUTES);
    run.print("southbound");
    run.check();
    run.check_lane_changes("southbound");
}

/// The same the other way.
#[test]
fn a_busy_motorway_northbound() {
    let run = motorway_run(1, 4242, RUN_MINUTES);
    run.print("northbound");
    run.check();
    run.check_lane_changes("northbound");
}

/// The busy southbound carriageway in heavy rain, the road soaked: as healthy as in the
/// dry (nobody standing or waiting for long, hardly a crash), the lane changes as smooth,
/// the traffic slower but still flowing.
#[test]
fn a_busy_motorway_in_heavy_rain() {
    use crate::weather::{Kind, Source, Timeline};
    let rain = Timeline {
        seed: 1,
        source: Source::Fixed(Kind::HeavyRain),
    };
    let road = Road::of(&rain, 14.0 * 3600.0);
    assert!(road.grip < 0.8, "{road:?}");
    let run = motorway_run_in(0, 4242, RUN_MINUTES, road);
    run.print("southbound in heavy rain");
    run.check_health();
    run.check_lane_changes("southbound in heavy rain");
    let (median, _) = run.trips(100.0);
    assert!((95.0..125.0).contains(&median), "trips at {median:.0} km/h");
    let flow = run.flows.iter().sum::<f32>() / run.flows.len() as f32;
    assert!(flow > 8.0, "{flow:.1} cars a minute past the cordons");
}

/// What the bounds in `MotorwayRun::check` come from: runs of `RUN_MINUTES` on each
/// carriageway with `MOTORWAY_SEEDS` seeds (16 if not set; the tests' seed first), side by
/// side, and each measure's mean, spread and range over them each way.
#[test]
#[ignore]
fn motorway_runs_over_seeds() {
    let seeds: u64 = (std::env::var("MOTORWAY_SEEDS").ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(16);
    let runs: Vec<(usize, MotorwayRun)> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..seeds)
            .flat_map(|k| [0, 1].map(|which| (which, 4242 + 7919 * k)))
            .map(|(which, seed)| {
                scope.spawn(move || (which, motorway_run(which, seed, RUN_MINUTES)))
            })
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    type Measure = fn(&MotorwayRun) -> f32;
    let measures: [(&str, Measure); 17] = [
        ("cars a minute past the cordons", |r| {
            r.flows.iter().sum::<f32>() / r.flows.len() as f32
        }),
        ("the fewest past a cordon", |r| {
            r.flows.iter().copied().fold(f32::INFINITY, f32::min)
        }),
        ("trips between cordons", |r| r.trips.len() as f32),
        ("their median speed", |r| r.trips(0.0).0),
        ("their share under 100 km/h", |r| r.trips(100.0).1),
        ("the right lane's speed", |r| r.lanes[1].0),
        ("the left lane's over it", |r| r.lanes[2].0 - r.lanes[1].0),
        ("the share in the left lane", |r| {
            r.lanes[2].1 / (r.lanes[1].1 + r.lanes[2].1)
        }),
        ("filling up", |r| {
            r.population.1 as f32 / r.population.0 as f32
        }),
        ("crashed", |r| r.crashed as f32),
        ("stood with no wreck about", |r| r.stood),
        ("stood at all", |r| r.stood_at_all),
        ("waited to merge", |r| r.waited),
        ("merged", |r| r.merged as f32),
        ("went off", |r| r.off as f32),
        ("left the map", |r| r.through as f32),
        ("seen facing the wrong way", |r| r.wrong_way as f32),
    ];
    for (which, name) in ["southbound", "northbound"].into_iter().enumerate() {
        println!("{name}, {seeds} seeds:");
        for (measure, f) in measures {
            let v: Vec<f32> = (runs.iter())
                .filter(|r| r.0 == which)
                .map(|r| f(&r.1))
                .collect();
            let n = v.len() as f32;
            let mean = v.iter().sum::<f32>() / n;
            let spread = (v.iter().map(|x| maths::powi(x - mean, 2)).sum::<f32>()
                / (n - 1.0).max(1.0))
            .sqrt();
            let least = v.iter().copied().fold(f32::INFINITY, f32::min);
            let most = v.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            println!(
                "  {measure}: {mean:.2} ± {spread:.2} ({least:.2} to {most:.2}; the tests' \
                 seed {:.2})",
                v[0]
            );
        }
    }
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

/// Alone up each ramp onto a merge lane, a driver liking the limit, once out of the merge
/// lane, speeds up to its cruise and never slows down by more than `DROP` on its way
/// within `ON_FOR`: it judges the bends of the lane it's in (`Path::kept`), not the merge
/// lane's closing taper it left behind, and the bends where its path begins steadily
/// (`Line::direction`); either alone left some slowing by 20 km/h and more.
#[test]
fn merged_drivers_dont_slow_for_the_merge_lanes_taper() {
    /// How much it may slow down from the fastest it went since merging, and for how far
    /// on it's watched (m/s, m).
    const DROP: f32 = 5.0 / 3.6;
    const ON_FOR: f32 = 600.0;
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let ramps = ramps(&network);
    let mut measured = 0;
    let mut worst = 0.0f32;
    for &(ramp, on) in &ramps {
        let mut route = vec![ramp];
        route.extend(carriageway_on(&network, on, 2.0 * ON_FOR));
        let mut car = on_route(world, &route, 20.0, 7);
        car.driver.as_mut().unwrap().speed = 15.0;
        let mut cars = vec![car];
        let dt = 1.0 / 60.0;
        let (mut driven, mut merged, mut fastest, mut drop) = (0.0, None, 0.0f32, (0.0f32, 0.0));
        for _ in 0..120 * 60 {
            step_all((&network, &terrain), &mut cars, &[], false, dt);
            let Some(d) = cars[0].driver.as_ref() else {
                break;
            };
            driven += d.speed * dt;
            if merged.is_none() && d.lanes.is_some_and(|l| l.lane >= 0 && l.change.is_none()) {
                merged = Some(driven);
            }
            if let Some(merged) = merged {
                if driven - merged > ON_FOR {
                    break;
                }
                fastest = fastest.max(d.speed);
                if fastest - d.speed > drop.0 {
                    drop = (fastest - d.speed, driven - merged);
                }
            }
        }
        let Some(merged) = merged else { continue };
        if driven - merged < ON_FOR {
            continue;
        }
        println!(
            "up {ramp:?} onto {on:?}: merged {merged:.0} m on, then slowed by {:.0} km/h \
             ({:.0} m after, down to {:.0} km/h)",
            drop.0 * 3.6,
            drop.1,
            (fastest - drop.0) * 3.6,
        );
        measured += 1;
        worst = worst.max(drop.0);
    }
    println!(
        "{measured} ramps, slowed by {:.0} km/h at most",
        worst * 3.6
    );
    assert!(measured > 10, "{measured} of {} ramps", ramps.len());
    assert!(worst < DROP, "slowed by {:.0} km/h", worst * 3.6);
}

/// Where a ramp joins a carriageway with no merge lane mapped (a rest area's way out),
/// a driver coming up it into a dense stream (one every 1.6 s at 120 km/h, keeping their
/// lane) gives way at the join, goes once there's room, and nobody crashes or brakes hard
/// for it.
#[test]
fn a_driver_gives_way_where_a_ramp_joins_without_a_merge_lane() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let legs = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
    let (ramp, on) = legs
        .filter(|&leg| network.legal(leg) && slip(&network, leg))
        .find_map(|ramp| {
            let on = network.next(ramp).find(|&on| {
                network.edges[on.edge as usize].carriageway
                    && path::choices(&network, &[ramp, on], None)[1] != LaneChoice::Right
            })?;
            Some((ramp, on))
        })
        .expect("a ramp joining with no merge lane");
    let s = (network.lane(ramp).length() - 100.0).max(0.0);
    let joiner = on_route(world, &[ramp, on], s, 7);
    let speed = 120.0 / 3.6;
    let temper = Temperament::keen(speed / network::MOTORWAY);
    let mut cars = vec![joiner];
    for (n, back) in (0..8).map(|k| (n_back(k), k)).map(|(b, k)| (k, b)) {
        let (route, s) = upstream(&network, on, back).expect("a carriageway leading in");
        let mut car = on_carriageway(world, 0, (&route, s, 0), temper, speed, 11 + n as u64);
        car.driver.as_mut().unwrap().lanes.as_mut().unwrap().look = 1e9;
        cars.push(car);
    }
    let (mut stood, mut crashed, mut hardest, mut joined) = (0.0, 0, 0.0f32, false);
    let mut speeds: Vec<f32> = (cars.iter())
        .map(|c| c.driver.as_ref().unwrap().speed)
        .collect();
    let dt = 1.0 / 60.0;
    for _ in 0..60 * 60 {
        crashed += step_all((&network, &terrain), &mut cars, &[], false, dt);
        for (k, car) in cars.iter().enumerate() {
            let Some(driver) = car.driver.as_ref() else {
                continue;
            };
            if k > 0 {
                hardest = hardest.max((speeds[k] - driver.speed) / dt);
            }
            speeds[k] = driver.speed;
        }
        let Some(driver) = cars[0].driver.as_ref() else {
            break;
        };
        if driver.speed < CRAWLING {
            stood += dt;
        }
        if driver.route[0] == on && !joined {
            joined = true;
        }
        if joined && driver.speed > 20.0 {
            break;
        }
    }
    println!(
        "stood {stood:.1} s, {crashed} crashed, the hardest braking {hardest:.1} m/s², \
         joined {joined}"
    );
    assert_eq!(crashed, 0);
    assert!(joined);
    assert!(stood > 0.0 && stood < 30.0, "stood {stood} s");
    assert!(hardest < 3.0);
}

/// How far before the join the stream's `k`th car is (m).
fn n_back(k: usize) -> f32 {
    40.0 + 55.0 * k as f32
}

/// Up each ramp onto a merge lane with the carriageway's right lane busy past the ramp's
/// end just as it comes, a driver slows no more on the ramp than alone, and the stream
/// doesn't brake for it: the ramp and the through lanes are lanes side by side, each
/// going on (the merging is the motorway's, in the merge lane).
/// `a_driver_merges_into_a_stream_with_gaps` has the merging itself.
#[test]
fn a_driver_up_a_ramp_doesnt_stop_for_the_through_lanes() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let speed = 120.0 / 3.6;
    let temper = Temperament::keen(speed / network::MOTORWAY);
    // The slowest the driver goes on the ramp, and whether it came onto the carriageway.
    let up = |ramp: Leg, on: Leg, stream: &[f32]| {
        let s = (network.lane(ramp).length() - 80.0).max(0.0);
        let mut merger = on_route(world, &[ramp, on], s, 7);
        merger.driver.as_mut().unwrap().speed = 15.0;
        let mut cars = vec![merger];
        for (n, &back) in stream.iter().enumerate() {
            if let Some((route, s)) = upstream(&network, on, back) {
                let car = on_carriageway(world, 0, (&route, s, 0), temper, speed, 11 + n as u64);
                cars.push(car);
            }
        }
        let dt = 1.0 / 60.0;
        let (mut slowest, mut stream_slowest) = (f32::INFINITY, f32::INFINITY);
        for _ in 0..30 * 60 {
            step_all((&network, &terrain), &mut cars, &[], false, dt);
            let Some(driver) = cars[0].driver.as_ref() else {
                break;
            };
            for car in &cars[1..] {
                if let Some(d) = car.driver.as_ref() {
                    stream_slowest = stream_slowest.min(d.speed);
                }
            }
            if driver.route[0] != ramp {
                return (slowest, stream_slowest, true);
            }
            slowest = slowest.min(driver.speed);
        }
        (slowest, stream_slowest, false)
    };
    let ramps = ramps(&network);
    let mut crashed = Vec::new();
    for &(ramp, on) in &ramps {
        let (alone, _, came_alone) = up(ramp, on, &[]);
        // The stream reaches the ramp's end about when the driver does.
        let (with, stream, came) = up(ramp, on, &[60.0, 100.0, 140.0, 180.0]);
        println!(
            "up {ramp:?}: slowest on the ramp {alone:.1} m/s alone, {with:.1} with the \
             stream (came on: {came_alone}, {came}); the stream's slowest {stream:.1}"
        );
        assert!(came_alone, "up {ramp:?}: never came on alone");
        // (One ramp joins with no merge lane: 15 m/s so near its line is more than a
        // driver could stop from, and faster than any is set down there:
        // `drivers_set_down_before_a_join_without_a_merge_lane_give_way`, the backlog.)
        if !came {
            crashed.push(ramp);
        }
        assert!(
            stream > 25.0,
            "up {ramp:?}: the stream slowed to {stream:.1} m/s"
        );
        assert!(
            with > alone - 2.0,
            "up {ramp:?}: slowed to {with:.1} m/s for the through lanes"
        );
    }
    println!("crashed with the stream: {crashed:?}");
    assert!(crashed.len() <= 1, "crashed with the stream: {crashed:?}");
    assert!(ramps.len() >= 10, "{} ramps", ramps.len());
}

/// Where a slip road joins with no merge lane, a driver set down as traffic does it (behind
/// the line, no faster than it can stop from) comes into a dense stream without a crash or
/// anyone braking hard, at every phase of the stream's gaps and for every temper.
#[test]
fn drivers_set_down_before_a_join_without_a_merge_lane_give_way() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let speed = 120.0 / 3.6;
    let temper = Temperament::keen(speed / network::MOTORWAY);
    let dt = 1.0 / 60.0;
    let tempers = [
        Temperament::keen(KEEN.0),
        Temperament::keen(KEEN.1),
        Temperament::aggressive(1.0, -1.0),
    ];
    let joins: Vec<(Leg, Leg, f32)> = (ramps(&network).into_iter())
        .filter_map(|(ramp, on)| Some((ramp, on, motorway::join_line(&network, ramp, on)?)))
        .collect();
    assert!(!joins.is_empty());
    for (ramp, on, line) in joins {
        for mine in tempers {
            for phase in 0..8 {
                let s = (line - JOIN_SPAWN).max(0.0);
                let mut joiner = TrafficCar::new(world, 0, 0, ramp, s, mine, 7);
                let driver = joiner.driver.as_mut().unwrap();
                driver.route = [ramp, on].into_iter().collect();
                driver.plan(&network);
                (driver.path).build(&network, &driver.route, driver.start, None);
                let mut cars = vec![joiner];
                for k in 0..8 {
                    let back = 45.0 + 40.0 * k as f32 + 5.0 * phase as f32;
                    let (legs, s) = upstream(&network, on, back).expect("a carriageway leading in");
                    let seed = 11 + k as u64;
                    let mut car = on_carriageway(world, 0, (&legs, s, 0), temper, speed, seed);
                    car.driver.as_mut().unwrap().lanes.as_mut().unwrap().look = 1e9;
                    cars.push(car);
                }
                let mut speeds: Vec<f32> = (cars.iter())
                    .map(|c| c.driver.as_ref().unwrap().speed)
                    .collect();
                let (mut hardest, mut joined) = (0.0f32, false);
                for _ in 0..40 * 60 {
                    let crashed = step_all((&network, &terrain), &mut cars, &[], false, dt);
                    assert_eq!(crashed, 0, "up {ramp:?}, phase {phase}");
                    for (k, car) in cars.iter().enumerate() {
                        let Some(driver) = car.driver.as_ref() else {
                            continue;
                        };
                        if k > 0 {
                            hardest = hardest.max((speeds[k] - driver.speed) / dt);
                        }
                        speeds[k] = driver.speed;
                    }
                    joined |= cars[0].driver.as_ref().is_none_or(|d| d.route[0] != ramp);
                    if joined && speeds[0] > 20.0 {
                        break;
                    }
                }
                assert!(joined, "up {ramp:?}, phase {phase}: never joined");
                assert!(
                    hardest < 3.0,
                    "up {ramp:?}, phase {phase}: the stream braked {hardest:.1} m/s²"
                );
            }
        }
    }
}
