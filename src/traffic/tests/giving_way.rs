//! Giving way at junctions, roundabouts and traffic lights.

use super::*;

/// A route through a junction's turn: legs back from its leg in for at least `before`
/// (the same road where it goes on), the turn's legs, and where on the first leg's lane
/// to start so that its leg in's lane ends `before` ahead.
fn through(network: &Network, junction: u32, turn: usize, before: f32) -> (Vec<Leg>, f32) {
    let junction = &network.junctions.list[junction as usize];
    let turn = &junction.turns[turn];
    let back = |leg: Leg| Leg {
        edge: leg.edge,
        forward: !leg.forward,
    };
    let mut route = vec![junction.entrances[turn.entrance].leg];
    let mut length = network.lane(route[0]).length();
    while length < before + 1.0 {
        let first = route[0];
        let road = network.edges[first.edge as usize].road;
        let mut ways: Vec<Leg> = (network.next(back(first)))
            .map(back)
            .filter(|&l| network.legal(l) && !route.iter().any(|r| r.edge == l.edge))
            .collect();
        // Onto a one-way road (a roundabout's ring): the legs into its start.
        if ways.is_empty() {
            let node = network.start(first);
            ways = (network.nodes[node as usize].edges.iter())
                .map(|&edge| Leg {
                    edge,
                    forward: network.edges[edge as usize].ends[1] == node,
                })
                .filter(|&l| network.legal(l) && !route.iter().any(|r| r.edge == l.edge))
                .collect();
        }
        let Some(&way) = (ways.iter())
            .find(|l| network.edges[l.edge as usize].road == road)
            .or(ways.first())
        else {
            break;
        };
        length += network.lane(way).length();
        route.insert(0, way);
    }
    route.extend(&turn.legs);
    (route, (length - before).max(0.0))
}

/// The give-way junction in Gerach (`junctions.rs`' tests): its index, its side road's
/// entrance (giving way) and the two with priority.
fn the_give_way_junction(terrain: &Terrain, network: &Network) -> (u32, usize, [usize; 2]) {
    use junctions::Rule;
    let frame = terrain.frame.expect("Gerach has its frame");
    let (x, z) = frame.to_local(49.98886, 10.84716);
    let p = Vec2::new(x as f32, z as f32);
    let j = (network.junctions.list.iter())
        .position(|j| {
            (j.entrances.iter())
                .any(|e| network.lane(e.leg).points.last().unwrap().distance(p) < 15.0)
        })
        .expect("the junction");
    let junction = &network.junctions.list[j];
    let rule =
        |r: Rule| (0..junction.entrances.len()).filter(move |&k| junction.entrances[k].rule == r);
    let side = rule(Rule::GiveWay).next().unwrap();
    let first: Vec<usize> = rule(Rule::Priority).collect();
    (j as u32, side, [first[0], first[1]])
}

/// What became of a driver in a junction test: when it came, the longest it was held
/// giving way (s), and when it was through the junction (s).
#[derive(Debug, Default, Clone, Copy)]
struct Passage {
    came: f32,
    held: f32,
    entered: bool,
    through: Option<f32>,
    crashed: bool,
}

/// Drivers along `arrivals` (when each comes, its route and where on it it starts;
/// each starts once no car is within 20 m of its start) stepped with `step_all` until
/// each is through `junction` and 30 m on (or crashed), or `until` (s): what became of
/// each.
fn at_junction(
    world: (&Shared, &Network, &Terrain),
    junction: u32,
    arrivals: &[(f32, Vec<Leg>, f32)],
    until: f32,
) -> Vec<Passage> {
    at_junction_watched(world, junction, arrivals, until, |_, _| {})
}

/// `at_junction`, with `watch` shown the cars after each step and the clock their
/// lights went by.
fn at_junction_watched(
    world: (&Shared, &Network, &Terrain),
    junction: u32,
    arrivals: &[(f32, Vec<Leg>, f32)],
    until: f32,
    mut watch: impl FnMut(&[TrafficCar], f64),
) -> Vec<Passage> {
    let (_, network, terrain) = world;
    let dt = 1.0 / 30.0;
    let (mut cars, mut who): (Vec<TrafficCar>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut seen = vec![Passage::default(); arrivals.len()];
    let mut waiting: Vec<usize> = (0..arrivals.len()).collect();
    let mut time = 0.0;
    while time < until && !(waiting.is_empty() && cars.is_empty()) {
        waiting.retain(|&k| {
            let (when, route, s) = &arrivals[k];
            let start = network.lane(route[0]).point(*s);
            let near = |c: &TrafficCar| c.body.position.xz().distance(start) < 20.0;
            if *when > time || cars.iter().any(near) {
                return true;
            }
            let mut car = on_route(world, route, *s, 31 + k as u64);
            car.id = k as u32 + 1;
            cars.push(car);
            who.push(k);
            seen[k].came = time;
            false
        });
        let clock = CLOCK.get();
        step_all((network, terrain), &mut cars, &[], true, dt);
        watch(&cars, clock);
        time += dt;
        let mut done = Vec::new();
        for (i, car) in cars.iter().enumerate() {
            let passage = &mut seen[who[i]];
            let Some(driver) = &car.driver else {
                passage.crashed = true;
                done.push(i);
                continue;
            };
            if let Some(give) = driver.give.filter(|g| g.junction == junction) {
                passage.held = passage.held.max(give.waited);
            }
            // In it, then out of it (some way on; not coming to it again).
            let inside = (driver.crossings.iter())
                .find(|c| c.junction == junction && c.entry < driver.along);
            passage.entered |= inside.is_some();
            if passage.entered && inside.is_none() {
                passage.through = Some(time);
                done.push(i);
            } else if car.gone {
                done.push(i);
            }
        }
        for &i in done.iter().rev() {
            cars.remove(i);
            who.remove(i);
        }
    }
    for (k, passage) in seen.iter().enumerate() {
        println!("{k}: {passage:?}");
    }
    seen
}

/// A side road with a give-way line: a driver coming out of it waits while a stream of
/// drivers passes on the road with priority, then goes; nobody touches anyone.
#[test]
fn a_side_road_waits_for_a_passing_stream() {
    const STREAM: usize = 5;
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (j, side, first) = the_give_way_junction(&terrain, &network);
    let junction = &network.junctions.list[j as usize];
    // A way out of the side road, and one on the road with priority it gives way to.
    let (out, past) = (junction.conflicts.iter())
        .filter_map(|c| {
            let y = c.yields?;
            let (a, b) = (c.turns[y], c.turns[1 - y]);
            (junction.turns[a].entrance == side && first.contains(&junction.turns[b].entrance))
                .then_some((a, b))
        })
        .next()
        .expect("the side road gives way");
    let (side_route, s) = through(&network, j, out, 40.0);
    let (stream_route, t) = through(&network, j, past, 80.0);
    let mut arrivals: Vec<(f32, Vec<Leg>, f32)> = (0..STREAM)
        .map(|k| (2.5 * k as f32, stream_route.clone(), t))
        .collect();
    arrivals.push((5.0, side_route, s));
    let seen = at_junction(world, j, &arrivals, 90.0);
    let side_car = seen.last().unwrap();
    let before = (seen[..STREAM].iter())
        .filter(|p| p.through.unwrap() < side_car.through.unwrap())
        .count();
    println!("{before} of the stream went before the side road's driver");
    assert!(seen.iter().all(|p| !p.crashed && p.through.is_some()));
    assert!(side_car.held > 3.0, "waited: {side_car:?}");
    assert!(before >= 3, "waited while the stream passed");
}

/// A driver turning left on the road with priority waits for one coming the other way
/// going straight on, then turns.
#[test]
fn a_left_turner_waits_for_oncoming_traffic() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (j, _, first) = the_give_way_junction(&terrain, &network);
    let junction = &network.junctions.list[j as usize];
    let (left, straight) = (junction.conflicts.iter())
        .filter_map(|c| {
            let y = c.yields?;
            let (a, b) = (&junction.turns[c.turns[y]], &junction.turns[c.turns[1 - y]]);
            (first.contains(&a.entrance)
                && first.contains(&b.entrance)
                && a.side == -1
                && b.side == 0)
                .then_some((c.turns[y], c.turns[1 - y]))
        })
        .next()
        .expect("a left turn across oncoming traffic");
    let (turning, s) = through(&network, j, left, 35.0);
    let (coming, t) = through(&network, j, straight, 50.0);
    let seen = at_junction(world, j, &[(0.0, turning, s), (0.0, coming, t)], 60.0);
    assert!(seen.iter().all(|p| !p.crashed && p.through.is_some()));
    assert!(seen[0].held > 0.5, "waited: {:?}", seen[0]);
    assert!(seen[0].through.unwrap() > seen[1].through.unwrap());
}

/// Drivers coming from all four sides of a right-before-left crossing in a village for
/// three minutes, each side one every 4–12 s, turning any way: every one gets through,
/// none waits for good.
#[test]
fn nobody_waits_for_good_at_a_busy_junction() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let frame = terrain.frame.expect("Gerach has its frame");
    let (x, z) = frame.to_local(49.98381, 10.85183);
    let p = Vec2::new(x as f32, z as f32);
    let j = (network.junctions.list.iter())
        .position(|j| {
            (j.entrances.iter())
                .any(|e| network.lane(e.leg).points.last().unwrap().distance(p) < 15.0)
        })
        .expect("the crossing") as u32;
    let junction = &network.junctions.list[j as usize];
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let mut arrivals = Vec::new();
    for entrance in 0..junction.entrances.len() {
        let turns: Vec<usize> = (0..junction.turns.len())
            .filter(|&t| junction.turns[t].entrance == entrance)
            .collect();
        let mut time = rng.range((0.0, 4.0));
        while time < 180.0 {
            let turn = turns[(rng.next() * turns.len() as f32) as usize % turns.len()];
            let (route, s) = through(&network, j, turn, 50.0);
            arrivals.push((time, route, s));
            time += rng.range((8.0, 20.0));
        }
    }
    arrivals.sort_by(|a, b| a.0.total_cmp(&b.0));
    let seen = at_junction(world, j, &arrivals, 400.0);
    let longest = seen.iter().map(|p| p.held).fold(0.0, f32::max);
    let crashed = seen.iter().filter(|p| p.crashed).count();
    let waited = seen.iter().filter(|p| p.held > 0.0).count();
    println!(
        "{} drivers, {waited} waited, the longest {longest:.1} s, {crashed} crashed",
        seen.len()
    );
    assert!(
        seen.iter().all(|p| p.crashed || p.through.is_some()),
        "all got through"
    );
    assert!(waited > 5, "they met");
    assert!(longest < 40.0, "{longest} s");
    assert!(crashed <= 2, "{crashed} crashed");
}

/// Forty drivers on the map's roads round the spawn for three minutes (giving way at
/// junctions or not, driving for `road`): how many crashed, the km they drove, and what a
/// step cost.
fn town_run(give: bool, road: Road) -> (usize, f32, std::time::Duration) {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let center = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
    let spots: Vec<_> = (Spawner::new(&network).spots.into_iter())
        .filter(|spot| spot.2.distance(center) < 500.0)
        .collect();
    let mut rng = Rng(777);
    let mut cars: Vec<TrafficCar> = Vec::new();
    let mut tries = 0;
    while cars.len() < 40 && tries < 10_000 {
        tries += 1;
        let (leg, s, p) = spots[(rng.next() * spots.len() as f32) as usize % spots.len()];
        if cars
            .iter()
            .all(|car| car.body.position.xz().distance(p) > SPAWN_GAP)
        {
            let temper = Temperament::roll(&mut rng);
            let world = (&catalogue, &network, &terrain);
            let mut car = TrafficCar::new(world, 0, 0, leg, s, temper, rng.0);
            car.id = cars.len() as u32 + 1;
            cars.push(car);
        }
    }
    let (mut crashed, mut travelled) = (0, 0.0);
    let dt = 1.0 / 60.0;
    let start = std::time::Instant::now();
    for _ in 0..180 * 60 {
        for car in &mut cars {
            car.meet(road);
        }
        crashed += step_all((&network, &terrain), &mut cars, &[], give, dt);
        travelled += (cars.iter().filter_map(|c| c.driver.as_ref()))
            .map(|d| d.speed * dt)
            .sum::<f32>();
    }
    (crashed, travelled / 1000.0, start.elapsed() / (180 * 60))
}

/// Forty drivers on the map's roads for three minutes, giving way at junctions and
/// not: fewer crash giving way.
#[test]
fn giving_way_makes_fewer_junction_crashes() {
    let (with, km, step) = town_run(true, Road::DRY);
    let (without, km_without, step_without) = town_run(false, Road::DRY);
    println!(
        "giving way: {with} crashed ({km:.0} km driven, {step:?} a step); not: {without} \
         ({km_without:.0} km, {step_without:?})"
    );
    assert!(with < without);
    assert!(km > 0.8 * km_without, "kept moving");
}

/// The same forty drivers round the town in heavy rain, the roads soaked: no more crash
/// than in the dry, and they keep moving, a little slower.
#[test]
fn traffic_in_the_rain_drives_slower_and_crashes_no_more() {
    use crate::weather::{Kind, Source, Timeline};
    let rain = Timeline {
        seed: 1,
        source: Source::Fixed(Kind::HeavyRain),
    };
    let road = Road::of(&rain, 14.0 * 3600.0);
    let (dry, km_dry, _) = town_run(true, Road::DRY);
    let (wet, km_wet, _) = town_run(true, road);
    println!("dry: {dry} crashed, {km_dry:.0} km; heavy rain: {wet} crashed, {km_wet:.0} km");
    assert!(wet <= dry, "{wet} crashed in the rain, {dry} dry");
    assert!(km_wet < km_dry, "slower");
    assert!(km_wet > 0.75 * km_dry, "kept moving");
}

/// A junction on a roundabout's ring in Gerach, a way into the ring there from a leg
/// giving way, and a way along the ring it gives way to.
fn a_roundabout_entry(network: &Network) -> (u32, usize, usize) {
    let ring = |leg: Leg| network.edges[leg.edge as usize].roundabout;
    (network.junctions.list.iter().enumerate())
        .find_map(|(j, junction)| {
            junction.conflicts.iter().find_map(|c| {
                let y = c.yields?;
                let (a, b) = (c.turns[y], c.turns[1 - y]);
                let entrance = |t: usize| junction.entrances[junction.turns[t].entrance].leg;
                let on = |t: usize| ring(*junction.turns[t].legs.last().unwrap());
                (!ring(entrance(a)) && on(a) && ring(entrance(b)) && on(b))
                    .then_some((j as u32, a, b))
            })
        })
        .expect("a roundabout")
}

/// A driver coming into a roundabout waits while a stream of drivers goes round on the
/// ring, none of whom waits; nobody touches anyone.
#[test]
fn coming_into_a_roundabout_gives_way_to_the_ring() {
    const STREAM: usize = 4;
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (j, into, along) = a_roundabout_entry(&network);
    let junction = &network.junctions.list[j as usize];
    let leg = junction.entrances[junction.turns[into].entrance].leg;
    let at = network.lane(leg).points.last().copied();
    let (entering, s) = through(&network, j, into, 40.0);
    let (ring, t) = through(&network, j, along, 60.0);
    let mut arrivals: Vec<(f32, Vec<Leg>, f32)> = (0..STREAM)
        .map(|k| (2.5 * k as f32, ring.clone(), t))
        .collect();
    // It comes while the stream is under way: the ring's first driver is near when it
    // reaches its line.
    arrivals.push((5.0, entering, s));
    let seen = at_junction(world, j, &arrivals, 60.0);
    let entered = seen.last().unwrap();
    let before = (seen[..STREAM].iter())
        .filter(|p| p.through.unwrap() < entered.through.unwrap())
        .count();
    println!("{before} on the ring went before the one coming in (at {at:?})");
    assert!(seen.iter().all(|p| !p.crashed && p.through.is_some()));
    assert!(entered.held > 1.0, "waited: {entered:?}");
    assert!(
        seen[..STREAM].iter().all(|p| p.held == 0.0),
        "none waits on the ring"
    );
    assert!(before >= 2);
}

/// A driver alone goes into a roundabout, round it past a way out and out at the next:
/// no indicator going in or round, the right one before its way out; on the ring at
/// a roundabout's speed.
#[test]
fn a_driver_goes_round_a_roundabout_signalling_its_way_out() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let ring = |leg: Leg| network.edges[leg.edge as usize].roundabout;
    let (j, into, _) = a_roundabout_entry(&network);
    let (mut route, s) = through(&network, j, into, 60.0);
    // Round the ring past one way out, out at the next.
    let mut passed = 0;
    loop {
        let last = *route.last().unwrap();
        let ways: Vec<Leg> = network.next(last).collect();
        let out = ways.iter().find(|&&l| !ring(l));
        let on = ways.iter().find(|&&l| ring(l));
        match (out, on) {
            (Some(&out), _) if passed == 1 => {
                route.push(out);
                break;
            }
            (out, Some(&on)) => {
                passed += usize::from(out.is_some());
                route.push(on);
            }
            _ => panic!("the ring ends"),
        }
        assert!(route.len() < 30, "round the ring");
    }
    // And on a little.
    let exit = *route.last().unwrap();
    let after = network.next(exit).next().expect("a road on");
    route.push(after);
    let mut car = on_route(world, &route, s, 5);
    let seen = drive_along(world, &mut car, &[], |car| {
        car.driver.as_ref().unwrap().route[0] == after
    });
    assert_eq!(seen.last().unwrap().0, after, "got out");
    let last_ring = route[route.len() - 3];
    let first_ring = route.iter().position(|&l| ring(l)).unwrap();
    let entrance = route[first_ring - 1];
    let mut right = false;
    let (mut slowest, mut fastest) = (f32::INFINITY, 0.0f32);
    for &(leg, _, _, speed, indicators) in &seen {
        if ring(leg) {
            slowest = slowest.min(speed);
            fastest = fastest.max(speed);
        }
        if leg == last_ring {
            assert_ne!(indicators, [true, false], "never left");
            right |= indicators == [false, true];
        } else if leg == entrance || ring(leg) {
            assert_eq!(indicators, [false; 2], "none going in or round ({leg:?})");
        }
    }
    println!(
        "on the ring {:.0}–{:.0} km/h, {} legs",
        slowest * 3.6,
        fastest * 3.6,
        route.iter().filter(|&&l| ring(l)).count()
    );
    assert!(right, "signalled right before its way out");
    assert!(slowest > 15.0 / 3.6 && fastest < 50.0 / 3.6);
}

/// Drivers from every leg into Gerach's busiest signalled junction, one every 6 s from
/// each for a minute, turning every way: nobody crosses the line on red (but in the
/// all red just after amber), the lights hold some, every one gets through.
#[test]
fn traffic_lights_hold_drivers_on_red() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let (j, junction) = (network.junctions.list.iter().enumerate())
        .filter(|(_, j)| j.lights.is_some())
        .max_by_key(|(_, j)| j.entrances.len())
        .expect("a signalled junction");
    let lights = junction.lights.as_ref().unwrap();
    let mut arrivals = Vec::new();
    for k in 0..junction.entrances.len() {
        let turns: Vec<usize> = (0..junction.turns.len())
            .filter(|&t| {
                let turn = &junction.turns[t];
                turn.entrance == k
                    && turn.legs.last().unwrap().edge != junction.entrances[k].leg.edge
            })
            .collect();
        for n in 0..10 {
            let (route, s) = through(&network, j as u32, turns[n % turns.len()], 60.0);
            arrivals.push((6.0 * n as f32 + k as f32, route, s));
        }
    }
    let (mut last, mut on_red, mut held) = (
        std::collections::HashMap::new(),
        Vec::new(),
        std::collections::HashSet::new(),
    );
    let seen = at_junction_watched(world, j as u32, &arrivals, 200.0, |cars, clock| {
        for car in cars {
            let Some(driver) = &car.driver else { continue };
            let Some(c) = driver.crossings.iter().find(|c| c.junction == j as u32) else {
                continue;
            };
            let entrance = junction.turns[c.turn].entrance;
            let wait = junction.entrances[entrance].wait;
            let overhang = car.hull.half.z - car.wheels.wheelbase / 2.0;
            let to_line = c.entry - wait - driver.along - overhang;
            let shown = lights.light(entrance, clock);
            if driver
                .give
                .is_some_and(|g| g.junction == j as u32 && g.held)
            {
                held.insert(car.id);
            }
            let before = last.insert(car.id, to_line);
            if before.is_some_and(|b| b >= -COMMITTED) && to_line < -COMMITTED {
                let late = lights.light(entrance, clock - f64::from(lights::ALL_RED));
                if shown == lights::Light::Red && late == lights::Light::Red {
                    on_red.push((car.id, clock));
                }
            }
        }
    });
    println!(
        "{} legs in, {} phases, a {:.0} s cycle; {} drivers, {} held",
        junction.entrances.len(),
        lights.greens.len(),
        lights.cycle(),
        seen.len(),
        held.len()
    );
    let longest = (seen.iter())
        .map(|p| p.through.map_or(f32::INFINITY, |t| t - p.came))
        .fold(0.0, f32::max);
    println!("the longest from 60 m before to through {longest:.0} s");
    assert!(on_red.is_empty(), "crossed on red: {on_red:?}");
    assert!(seen.iter().all(|p| !p.crashed && p.through.is_some()));
    assert!(longest < 2.5 * lights.cycle(), "{longest} s");
    assert!(held.len() >= seen.len() / 4, "the lights held some");
}
