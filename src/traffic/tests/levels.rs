//! Others on another level: a bridge over the road or a road under it (`Vehicle::on`).

use super::*;

/// Where two roads for traffic cross without meeting, one on a bridge over the other: a
/// leg of each and where along its lane that is (m).
fn crossings(network: &Network) -> Vec<[(Leg, f32); 2]> {
    let lane = |e: usize| &network.edges[e].lanes[0];
    let boxes: Vec<(Vec2, Vec2)> = (0..network.edges.len())
        .map(|e| {
            let points = || lane(e).points.iter().copied();
            (
                points().fold(Vec2::MAX, Vec2::min),
                points().fold(Vec2::MIN, Vec2::max),
            )
        })
        .collect();
    let mut found = Vec::new();
    for a in 0..network.edges.len() {
        for b in a + 1..network.edges.len() {
            let ends = [&network.edges[a].ends, &network.edges[b].ends];
            if boxes[a].0.cmpgt(boxes[b].1).any()
                || boxes[b].0.cmpgt(boxes[a].1).any()
                || ends[0].iter().any(|n| ends[1].contains(n))
            {
                continue;
            }
            for (i, s) in lane(a).points.windows(2).enumerate() {
                for (j, t) in lane(b).points.windows(2).enumerate() {
                    let (r, q) = (s[1] - s[0], t[1] - t[0]);
                    let d = r.perp_dot(q);
                    if d.abs() < 1e-9 {
                        continue;
                    }
                    let u = (t[0] - s[0]).perp_dot(q) / d;
                    let v = (t[0] - s[0]).perp_dot(r) / d;
                    if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                        let at = |e: usize, along: f32| {
                            let leg = Leg {
                                edge: e as u32,
                                forward: true,
                            };
                            (leg, along)
                        };
                        found.push([
                            at(a, lane(a).at[i] + u * r.length()),
                            at(b, lane(b).at[j] + v * q.length()),
                        ]);
                    }
                }
            }
        }
    }
    found
}

/// `leg` the way it may be driven, and where along that way's lane the point `s` along
/// `leg`'s is (m).
fn the_legal_way(network: &Network, (leg, s): (Leg, f32)) -> (Leg, f32) {
    if network.legal(leg) {
        return (leg, s);
    }
    let back = Leg {
        edge: leg.edge,
        forward: !leg.forward,
    };
    (back, network.lane(back).length() - s)
}

/// A route to `last` from at least `back` before `s` along its lane, or from as far as
/// roads lead there, and where on the first leg's lane that is (m).
fn leading_to(network: &Network, (last, s): (Leg, f32), back: f32) -> (Vec<Leg>, f32) {
    let mut route = vec![last];
    let mut far = s;
    while far < back {
        let node = network.start(route[0]);
        let Some(before) = (network.nodes[node as usize].edges.iter())
            .map(|&edge| Leg {
                edge,
                forward: network.edges[edge as usize].ends[1] == node,
            })
            .find(|&leg| {
                !route.contains(&leg)
                    && network.legal(leg)
                    && network.next(leg).any(|n| n == route[0])
            })
        else {
            break;
        };
        far += network.lane(before).length();
        route.insert(0, before);
    }
    (route, (far - back).max(0.0))
}

/// A car standing `s` along `leg`'s lane, on its road (on a bridge or not), `up` over it (m).
fn standing((network, terrain): (&Network, &Terrain), (leg, s): (Leg, f32), up: f32) -> TrafficCar {
    let catalogue = crate::catalogue::builtin();
    let lane = network.lane(leg);
    let (p, d) = (lane.point(s), lane.direction(s));
    let mut car = TrafficCar::parked(&catalogue, 0, 0);
    let half = car.wheels.wheelbase / 2.0;
    car.body.position.y = network.height(leg, s);
    car.place(terrain, p + d * half, p - d * half, 0.0, 0.0);
    car.body.position.y += up;
    car
}

/// The roads' heights traffic goes by (`Network::height`) are those cars stand at, all
/// over the network, and those of roads crossing over each other are farther apart than
/// `LEVEL`, with room.
#[test]
fn the_networks_heights_tell_a_bridge_from_the_road_under_it() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let mut worst = (0.0f32, Vec2::ZERO);
    for (leg, s, p) in Spawner::new(&network).spots {
        let level = if network.edges[leg.edge as usize].bridge {
            f32::INFINITY
        } else {
            f32::NEG_INFINITY
        };
        let off = terrain.ground(p.x, p.y, level).height - network.height(leg, s);
        if off.abs() > worst.0 {
            worst = (off.abs(), p);
        }
    }
    let crossings = crossings(&network);
    let least = (crossings.iter())
        .map(|&[a, b]| (network.height(a.0, a.1) - network.height(b.0, b.1)).abs())
        .fold(f32::INFINITY, f32::min);
    println!(
        "off by {:.2} m at most (at {}); {} crossings, at least {least:.1} m apart",
        worst.0,
        worst.1,
        crossings.len()
    );
    assert!(worst.0 < 0.5);
    assert!(crossings.len() > 20);
    assert!(least > LEVEL + 1.0);
}

/// Along every road crossing over or under another, a driver goes by a car standing right
/// over or under its lane as if it weren't there: as fast at each step as alone.
#[test]
fn nobody_brakes_for_a_car_on_a_bridge_over_the_road_or_under_it() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let mut braked = Vec::new();
    for crossing in crossings(&network) {
        for (mine, theirs) in [(0, 1), (1, 0)] {
            let (leg, s) = the_legal_way(&network, crossing[mine]);
            let other = standing((&network, &terrain), crossing[theirs], 0.0);
            let (mut route, from) = leading_to(&network, (leg, s), 150.0);
            // (On past it.)
            route.extend(network.next(leg).next());
            let drive = |others: &[&TrafficCar]| {
                let mut car = on_route(world, &route, from, 7);
                let mut left = 20 * 60;
                drive_along(world, &mut car, others, |car| {
                    left -= 1;
                    let d = car.driver.as_ref().unwrap();
                    left == 0 || (d.route[0] == leg && d.start + d.along > s + 5.0)
                })
            };
            let (alone, with) = (drive(&[]), drive(&[&other]));
            let slower = (alone.iter().zip(&with))
                .map(|(a, b)| a.3 - b.3)
                .fold(0.0, f32::max);
            if alone.len() != with.len() || slower > 0.0 {
                braked.push((other.body.position, leg, slower));
            }
        }
    }
    assert!(
        braked.is_empty(),
        "braked for a car above or below: {braked:#?}"
    );
}

/// Up and down the steepest roads a driver stops behind a car standing in its lane (or
/// pulls out to go round it), one off the ground as over a crest (`up`) too.
#[test]
fn a_driver_stops_for_a_car_up_or_down_a_steep_hill() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    // How steep a leg is on average over 100 m from `s`.
    let climb =
        |leg: Leg, s: f32| (network.height(leg, s + 100.0) - network.height(leg, s)) / 100.0;
    let mut hills: Vec<(f32, Leg, f32)> = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }))
        .filter(|&leg| network.legal(leg) && network.lane(leg).length() > 130.0)
        .map(|leg| {
            let n = ((network.lane(leg).length() - 120.0) / 10.0) as usize;
            let (slope, s) = (0..=n)
                .map(|k| (climb(leg, 10.0 * k as f32), 10.0 * k as f32))
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap();
            (slope, leg, s)
        })
        .collect();
    hills.sort_by(|a, b| b.0.total_cmp(&a.0));
    assert!(hills[0].0 > 0.1, "a steep hill: {:?}", hills[0]);
    for &(slope, leg, s) in hills.iter().take(6) {
        let back = Leg {
            edge: leg.edge,
            forward: !leg.forward,
        };
        let down = network.lane(back).length() - s - 100.0;
        for (leg, s) in [(leg, s), (back, down)] {
            if !network.legal(leg) {
                continue;
            }
            for up in [0.0, 1.5] {
                let other = standing((&network, &terrain), (leg, s + 100.0), up);
                let mut car = on_route(world, &[leg], s.max(0.0), 7);
                let seen = drive_along(world, &mut car, &[&other], |car| {
                    let driver = car.driver.as_ref().unwrap();
                    driver.speed < 0.1 || driver.overtake.is_some()
                });
                let gap = other.body.position.distance(car.body.position)
                    - other.hull.half.z
                    - car.hull.half.z;
                let out = car.driver.as_ref().unwrap().overtake.is_some();
                let speed = seen.last().unwrap().3;
                println!(
                    "slope {slope:.2}, {up} m up: {gap:.1} m behind it going {speed:.1} m/s, \
                     pulling out: {out}"
                );
                assert!(gap > 1.0 && (out || speed < 0.1 && gap < 15.0));
            }
        }
    }
}

/// A car in a narrow part holds it, one on another level there (driving under a
/// single-lane bridge) doesn't.
#[test]
fn a_car_under_a_narrow_bridge_doesnt_hold_it() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    for part in &network.narrows.parts {
        let leg = part.legs[0];
        let s = network.lane(leg).length() / 2.0;
        let on = |up: f32| {
            let car = standing((&network, &terrain), (leg, s), up);
            part.holds(&network, &car.vehicle(None))
        };
        assert!(on(0.0) && on(1.5), "in it");
        assert!(!on(-4.0) && !on(4.0), "on another level");
    }
}
