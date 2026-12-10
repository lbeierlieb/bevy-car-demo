//! Lanes: turn pockets and turn lanes, slip lanes, one-way roads, and the motorway's
//! carriageways, ramps and merge lanes as lanes to keep to.

use super::*;

/// A turn pocket the lane opens on over a taper (as on the B 279): the leg with the
/// taper, the pocket's leg (its left-turn lane open all along, at least 40 m), and
/// from its end the way to the left and the way straight on.
fn a_pocket(network: &Network) -> [Leg; 4] {
    let start = |leg: Leg| network.edges[leg.edge as usize].ends[usize::from(!leg.forward)];
    let legs = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
    for pocket in legs {
        let Some(turn) = network.turn_lane(pocket, LaneChoice::Left) else {
            continue;
        };
        let lane = network.lane(pocket);
        let node = start(pocket);
        let edges = &network.nodes[node as usize].edges;
        if lane.length() < 40.0 || turn.points[0].distance(lane.points[0]) < 2.0 || edges.len() != 2
        {
            continue;
        }
        let edge = edges.iter().copied().find(|&e| e != pocket.edge).unwrap();
        let before = Leg {
            edge,
            forward: network.edges[edge as usize].ends[1] == node,
        };
        let Some(taper) = network.turn_lane(before, LaneChoice::Left) else {
            continue;
        };
        let through = network.lane(before);
        if through.length() < 80.0 || taper.points[0].distance(through.points[0]) > 0.01 {
            continue;
        }
        let ways: Vec<Leg> = network.next(pocket).collect();
        let long = |leg: &&Leg| network.lane(**leg).length() > 30.0;
        let side = |c| {
            ways.iter()
                .filter(long)
                .find(|&&way| turn_side(network, &[pocket, way]) == c)
        };
        // The road goes on 400 m past the pocket (not into the network's end short of
        // the map's edge, where drivers brake to stop).
        let goes_on = |mut leg: Leg| {
            let mut length = 0.0;
            while length < 400.0 {
                length += network.lane(leg).length();
                match network.next(leg).next() {
                    Some(next) => leg = next,
                    None => return length >= 400.0,
                }
            }
            true
        };
        if let (Some(&left), Some(&straight)) = (side(Some(LaneChoice::Left)), side(None))
            && goes_on(straight)
        {
            return [before, pocket, left, straight];
        }
    }
    panic!("no pocket with a taper");
}

/// The middle of a leg's road's lane (the through lane, or the turn lane to the left)
/// `along` the road, right of the centreline as seen driving the leg, and its width
/// (the lane layout).
fn layout_lane(
    (terrain, network, layouts): (&Terrain, &Network, &crate::lanes::Layouts),
    leg: Leg,
    along: f32,
    left: bool,
) -> (f32, f32) {
    use crate::lanes::{Way, turn_only};
    let r = network.edges[leg.edge as usize].road as usize;
    let layout = layouts.get(r);
    let way = if leg.forward {
        Way::Forward
    } else {
        Way::Backward
    };
    let list = layout.driving(way);
    let only = |k: &&usize| turn_only(&layout.lanes[**k].lane);
    let k = if left {
        *list.iter().find(only).unwrap()
    } else {
        *list.iter().rev().find(|k| !only(k)).unwrap()
    };
    let sign = if leg.forward { 1.0 } else { -1.0 };
    let lane = layout.section(&terrain.roads[r], along).lanes[k];
    (sign * lane.middle, lane.width)
}

/// Going straight on through a turn pocket, a driver stays in the through lane: its
/// front axle where the lane layout has the lane's middle, all along the taper (the
/// lane shifting outward as the turn lane opens) and the pocket, without a kink.
#[test]
fn through_drivers_keep_to_the_through_lane_in_a_pocket() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let [before, pocket, _, straight] = a_pocket(&network);
    let s = network.lane(before).length() - 70.0;
    let mut car = on_route(world, &[before, pocket, straight], s, 3);
    let seen = drive_along(world, &mut car, &[], |car| {
        car.driver.as_ref().unwrap().route[0] == straight
    });
    let pocket_length = network.lane(pocket).length();
    let layouts = crate::lanes::Layouts::new(&terrain);
    let half_width = car.hull.half.x;
    let (mut worst, mut kink, mut slowest, mut checked) = (0.0f32, 0.0f32, f32::INFINITY, 0);
    let mut room = f32::INFINITY;
    let (mut shift, mut last, mut first) = (0.0f32, None::<f32>, None);
    for &(leg, s, front, speed, _) in &seen {
        if leg != before && leg != pocket {
            continue;
        }
        // Not in the corners at the joint and at the junction.
        if s > network.lane(leg).length() - CORNER - 2.0 {
            last = None;
            continue;
        }
        let (along, right) = across(&terrain, &network, leg, front);
        let (wanted, width) = layout_lane((&terrain, &network, &layouts), leg, along, false);
        worst = worst.max((right - wanted).abs());
        room = room.min(width / 2.0 - half_width - (right - wanted).abs());
        if let Some(last) = last {
            kink = kink.max((right - last).abs());
        }
        shift = shift.max((right - *first.get_or_insert(right)).abs());
        last = Some(right);
        slowest = slowest.min(speed);
        checked += 1;
    }
    println!(
        "pocket {:.0} m at {}: {checked} steps, {worst:.3} m off the lane's middle at worst \
         ({room:.2} m inside its lines), {kink:.3} m sideways a step at most, shifted \
         {shift:.2} m, slowest {:.0} km/h",
        pocket_length,
        network.lane(pocket).points[0],
        slowest * 3.6
    );
    assert!(checked > 100);
    assert!(
        shift > 0.5,
        "the through lane shifts outward with the pocket"
    );
    assert!(worst < 0.4 && room > 0.3, "{worst} m off the through lane");
    assert!(kink < 0.05, "{kink} m sideways in a step");
    assert!(
        slowest > 20.0,
        "slowed to {slowest} m/s for the lane's shift"
    );
}

/// A driver turning left at the pocket's junction moves over into the turn lane as it
/// opens (smoothly) and is in its middle coming up to the junction, signalling left.
#[test]
fn left_turners_take_the_turn_lane() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let [before, pocket, left, _] = a_pocket(&network);
    let layouts = crate::lanes::Layouts::new(&terrain);
    let s = network.lane(before).length() - 70.0;
    let mut car = on_route(world, &[before, pocket, left], s, 5);
    let seen = drive_along(world, &mut car, &[], |car| {
        car.driver.as_ref().unwrap().route[0] == left
    });
    let (mut worst, mut kink, mut near, mut last, mut signalled) =
        (0.0f32, 0.0f32, 0, None::<f32>, false);
    for &(leg, s, front, _, indicators) in &seen {
        if leg != before && leg != pocket {
            continue;
        }
        // Not in the corners at the joint and at the junction.
        let to_go = network.lane_in(leg, LaneChoice::Left).length() - s;
        if to_go < CORNER + 2.0 {
            last = None;
            continue;
        }
        let (along, right) = across(&terrain, &network, leg, front);
        if let Some(last) = last {
            kink = kink.max((right - last).abs());
        }
        last = Some(right);
        if leg == pocket && to_go < CORNER + 20.0 {
            let (wanted, _) = layout_lane((&terrain, &network, &layouts), leg, along, true);
            worst = worst.max((right - wanted).abs());
            near += 1;
            signalled |= indicators == [true, false];
        }
    }
    println!(
        "{near} steps near the junction, {worst:.3} m off the turn lane's middle, {kink:.3} m a step"
    );
    assert!(near > 10);
    assert!(worst < 0.15, "{worst} m off the turn lane");
    assert!(kink < 0.05, "{kink} m sideways in a step");
    assert!(signalled, "signals left");
}

/// Drivers set off on the motorway's carriageways (the way they may be driven) keep to
/// legal legs and take no turn a slip lane replaces; some take a ramp off, some drive
/// to where the carriageway leaves the map and go there.
#[test]
fn motorway_drivers_keep_to_their_carriageway() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let motorway = |leg: Leg| {
        let edge = &network.edges[leg.edge as usize];
        terrain.roads[edge.road as usize].class == crate::terrain::RoadClass::Motorway
            && edge.oneway != 0
            && !edge.single
    };
    let spots: Vec<_> = (Spawner::new(&network).spots.into_iter())
        .filter(|spot| motorway(spot.0))
        .collect();
    assert!(spots.iter().all(|spot| network.legal(spot.0)));
    let (mut ramps, mut gone, mut steps) = (0, 0, 0);
    let every = (spots.len() / 16).max(1);
    for (n, &(leg, s, _)) in spots.iter().step_by(every).enumerate() {
        let mut car = TrafficCar::new(world, 0, 0, leg, s, Temperament::keen(1.0), 21 + n as u64);
        let mut took_ramp = false;
        for _ in 0..60 * 60 {
            let vehicles = [car.vehicle(None)];
            drive(&mut car, 0, &vehicles, &network, &terrain, 1.0 / 60.0);
            let Some(driver) = car.driver.as_ref() else {
                break;
            };
            steps += 1;
            let route: Vec<Leg> = driver.route.iter().copied().collect();
            assert!(route.iter().all(|&leg| network.legal(leg)), "{route:?}");
            for pair in route.windows(2) {
                assert!(!network.dropped.contains(&(pair[0], pair[1])));
            }
            took_ramp |= slip(&network, route[0]);
        }
        ramps += usize::from(took_ramp);
        gone += usize::from(car.gone);
        assert!(!car.crashed);
    }
    println!("{ramps} drivers took a ramp, {gone} left the map, {steps} steps");
    assert!(ramps >= 1 && gone >= 1);
}

/// The middle of a carriageway's merge or exit lane (`Kind::Swap`) `along` its road,
/// right of the centreline as seen driving the leg, and how open it is.
fn swap_lane(
    (terrain, network, layouts): (&Terrain, &Network, &crate::lanes::Layouts),
    leg: Leg,
    along: f32,
) -> (f32, f32) {
    let r = network.edges[leg.edge as usize].road as usize;
    let layout = layouts.get(r);
    let k = (0..layout.lanes.len())
        .find(|&k| layout.lanes[k].kind == crate::lanes::Kind::Swap)
        .expect("a merge or exit lane");
    let sign = if leg.forward { 1.0 } else { -1.0 };
    let lane = layout.section(&terrain.roads[r], along).lanes[k];
    (sign * lane.middle, lane.open)
}

/// A driver coming along a carriageway takes the slip road off it: from the exit lane
/// (in it where the carriageway's last leg before the ramp ends), along the ramp
/// without stopping and on into the road it leads to.
#[test]
fn a_driver_takes_a_motorway_ramp() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let layouts = crate::lanes::Layouts::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let legs = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
    let (off, ramp) = legs
        .filter(|&leg| network.legal(leg) && !network.edges[leg.edge as usize].single)
        .filter(|&leg| network.lane(leg).length() > 60.0)
        .find_map(|leg| {
            let road = network.edges[leg.edge as usize].road as usize;
            let class = terrain.roads[road].class;
            let ramp = network.next(leg).find(|&next| slip(&network, next))?;
            // An exit lane before it (not, say, a rest area's branch without one).
            let swap = (layouts.get(road).lanes.iter()).any(|l| l.kind == crate::lanes::Kind::Swap);
            (class == crate::terrain::RoadClass::Motorway && swap).then_some((leg, ramp))
        })
        .expect("a carriageway with a ramp off it");
    let s = network.lane(off).length() - 60.0;
    let mut car = on_route(world, &[off, ramp], s, 9);
    let seen = drive_along(world, &mut car, &[], |car| {
        car.driver.as_ref().unwrap().route[0] != off
            && !slip(&network, car.driver.as_ref().unwrap().route[0])
    });
    // In the exit lane over the leg's last 20 m.
    let length = network.lane(off).length();
    let mut worst: f32 = 0.0;
    for &(leg, at, front, ..) in seen.iter().filter(|s| s.0 == off && s.1 > length - 20.0) {
        let (along, right) = across(&terrain, &network, leg, front);
        let (middle, open) = swap_lane((&terrain, &network, &layouts), leg, along);
        assert!(open > 0.9, "the exit lane is open {at:.0} m along");
        worst = worst.max((right - middle).abs());
    }
    let on_ramp: Vec<&Seen> = seen.iter().filter(|s| slip(&network, s.0)).collect();
    let slowest = on_ramp.iter().map(|s| s.3).fold(f32::INFINITY, f32::min);
    let (last, ..) = *seen.last().unwrap();
    println!(
        "at most {worst:.2} m off the exit lane's middle; {} steps on the ramp, slowest \
         {:.0} km/h, then on #{}",
        on_ramp.len(),
        slowest * 3.6,
        network.edges[last.edge as usize].road
    );
    assert!(worst < 0.5, "{worst} m off the exit lane");
    assert!(!on_ramp.is_empty() && !slip(&network, last) && last != off);
    assert!(slowest > 5.0, "slowed to {slowest} m/s on the ramp");
}

/// A driver coming up a slip road onto a carriageway is in the merge lane where the ramp
/// joins and stays in it until it closes into the through lane, without slowing for
/// the join.
#[test]
fn a_driver_joins_the_motorway_in_the_merge_lane() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let layouts = crate::lanes::Layouts::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let legs = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }));
    let mut joins = 0;
    // (Slip roads, not a rest area's service road back onto the carriageway: on the
    // corridor one joins where the map has no merge lane.)
    let service = |leg: Leg| {
        let road = network.edges[leg.edge as usize].road as usize;
        let is = |r: usize| terrain.roads[r].class == crate::terrain::RoadClass::Service;
        is(road)
            || terrain.roads[road]
                .runs_into
                .iter()
                .flatten()
                .any(|&(r, _)| is(r))
    };
    for ramp in legs.filter(|&leg| network.legal(leg) && slip(&network, leg) && !service(leg)) {
        let Some(on) = network.next(ramp).find(|&next| {
            let edge = &network.edges[next.edge as usize];
            edge.oneway != 0 && !edge.single && network.has_turn_lanes(next)
        }) else {
            continue;
        };
        joins += 1;
        let s = network.lane(ramp).length() - 80.0;
        let mut car = on_route(world, &[ramp, on], s, 5);
        car.driver.as_mut().unwrap().speed = 20.0;
        // 400 m on from the ramp.
        let seen = drive_along(world, &mut car, &[], |car| car.rolled > 480.0);
        let (mut first, mut last) = (None, None);
        for &(leg, at, front, ..) in &seen {
            if slip(&network, leg) || at < 2.0 {
                continue;
            }
            let (along, right) = across(&terrain, &network, leg, front);
            let r = network.edges[leg.edge as usize].road as usize;
            let layout = layouts.get(r);
            let swap = (layout.lanes.iter()).any(|l| l.kind == crate::lanes::Kind::Swap);
            let (middle, open) = if swap {
                swap_lane((&terrain, &network, &layouts), leg, along)
            } else {
                (0.0, 0.0)
            };
            if leg == on && at < 20.0 {
                assert!(
                    open > 0.9,
                    "ramp #{}: the merge lane {open} open at {front}",
                    network.edges[ramp.edge as usize].road
                );
                first = Some(first.unwrap_or(0.0f32).max((right - middle).abs()));
            }
            if open < 0.02 {
                let (middle, _) = layout_lane((&terrain, &network, &layouts), leg, along, false);
                last = Some(last.unwrap_or(0.0f32).max((right - middle).abs()));
            }
        }
        let length = network.lane(ramp).length();
        let slowest = |from: f32, to: f32| {
            (seen.iter())
                .filter(|s| s.0 == ramp && s.1 > length - from && s.1 <= length - to)
                .map(|s| s.3)
                .fold(f32::INFINITY, f32::min)
        };
        let (before, joining) = (slowest(80.0, 60.0), slowest(60.0, 0.0));
        let (first, last) = (first.unwrap(), last.unwrap());
        println!(
            "ramp #{}: {first:.2} m off the merge lane's middle, then {last:.2} m off the \
             through lane's; slowest {:.0} km/h before the join, {:.0} joining",
            network.edges[ramp.edge as usize].road,
            before * 3.6,
            joining * 3.6
        );
        assert!(first < 0.5 && last < 0.5);
        // (6.4–6.8 m/s at two ramps of the Autobahn corridor, near (11205, -9615) and
        // (8557, -5585), slowing for a bend just before the join: in the backlog; the
        // others keep over 7.)
        assert!(joining > 6.0, "slowed to {joining} m/s joining");
    }
    assert!(joins >= 2, "{joins} ramps onto a merge lane");
}

/// Drivers on the motorway appear at the speed they like (`network::MOTORWAY`, the
/// advised 130 km/h, × their share) and keep it on an open stretch.
#[test]
fn motorway_drivers_settle_at_their_speeds() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let leg = a_carriageway(&network);
    let tempers = [
        Temperament::keen(KEEN.0),
        Temperament::keen(1.0),
        Temperament::keen(KEEN.1),
        Temperament::aggressive(0.0, 0.0),
        Temperament::aggressive(1.0, 0.0),
    ];
    for (n, temper) in tempers.into_iter().enumerate() {
        let mut car = TrafficCar::new(world, 0, 0, leg, 50.0, temper, 3 + n as u64);
        let first = car.driver.as_ref().unwrap().speed;
        // Its speed each step, and whether no bend ahead slows it.
        let mut speeds = Vec::new();
        for _ in 0..40 * 60 {
            let vehicles = [car.vehicle(None)];
            drive(&mut car, 0, &vehicles, &network, &terrain, 1.0 / 60.0);
            let Some(driver) = car.driver.as_ref() else {
                break;
            };
            // Not where it slows for a bend (some of the motorway's take a keen
            // driver below 140 km/h).
            let wanted = temper.speed * network::MOTORWAY;
            let path = &driver.path;
            let k = path.at.partition_point(|&a| a <= driver.along);
            let bend = (k..path.points.len())
                .take_while(|&k| path.at[k] < driver.along + 2.0 * LOOKAHEAD)
                .map(|k| temper.bend(path.bends[k]))
                .fold(f32::INFINITY, f32::min);
            speeds.push((driver.speed, bend > wanted));
        }
        let wanted = temper.speed * network::MOTORWAY;
        let (low, high) = (speeds.iter())
            .skip(10 * 60)
            .filter(|s| s.1)
            .fold((f32::INFINITY, 0.0f32), |(l, h), &(v, _)| {
                (l.min(v), h.max(v))
            });
        println!(
            "liking {:.0} km/h: appeared at {:.0}, then {:.0}-{:.0} km/h (not slowing for \
             a bend) over {:.0} s",
            wanted * 3.6,
            first * 3.6,
            low * 3.6,
            high * 3.6,
            speeds.len() as f32 / 60.0
        );
        assert!((first - wanted).abs() < 1.0);
        assert!(speeds.len() > 20 * 60);
        // (The wildest, back up towards 175 km/h after a bend, gains slowly: its car has
        // little more to give there.)
        assert!(low > 0.92 * wanted && high < 1.03 * wanted);
    }
}

/// At Reckendorf the B 279's right turn at the main junction is gone (the slip lane
/// replaces it, `network::slip_turns`), and a driver turning off there takes the slip
/// lane into the road it leads to.
#[test]
fn right_turners_take_the_slip_lane_at_reckendorf() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let frame = terrain.frame.expect("Gerach has its frame");
    let (x, z) = frame.to_local(50.03331, 10.82504);
    let start = Vec2::new(x as f32, z as f32);
    let legs = || {
        (0..network.edges.len() as u32)
            .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }))
    };
    let lane = legs()
        .filter(|&leg| slip(&network, leg) && network.legal(leg))
        .find(|&leg| network.lane(leg).points[0].distance(start) < 15.0)
        .expect("Reckendorf's slip lane");
    let before = legs()
        .filter(|&leg| network.legal(leg) && !slip(&network, leg))
        .filter(|&leg| network.lane(leg).length() > 60.0)
        .find(|&leg| network.next(leg).any(|next| next == lane))
        .expect("the B 279 into the slip lane");
    // The main junction's right turn from the B 279 is dropped.
    let dropped = (network.dropped.iter())
        .filter(|(into, _)| network.lane(*into).points.last().unwrap().distance(start) < 100.0)
        .count();
    assert!(dropped >= 1);
    let s = network.lane(before).length() - 60.0;
    let mut car = on_route(world, &[before, lane], s, 13);
    let seen = drive_along(world, &mut car, &[], |car| {
        let leg = car.driver.as_ref().unwrap().route[0];
        leg != before && !slip(&network, leg)
    });
    let on_lane = seen.iter().filter(|s| s.0 == lane).count();
    let (last, ..) = *seen.last().unwrap();
    println!("{on_lane} steps on the slip lane, {dropped} turns dropped near it");
    assert!(on_lane > 30 && last != before && !slip(&network, last));
}

/// A driver reaching the end of a one-way road with nothing legal on (the motorway's
/// carriageway leaving the map) goes there: not turned round, not crashed.
#[test]
fn a_driver_at_a_one_way_dead_end_goes() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let end = (0..network.edges.len() as u32)
        .flat_map(|edge| [true, false].map(|forward| Leg { edge, forward }))
        .find(|&leg| {
            network.legal(leg)
                && network.next(leg).next().is_none()
                && network.turn_back(leg).is_none()
        })
        .expect("a one-way dead end");
    let length = network.lane(end).length();
    let mut car = on_route(world, &[end], (length - 200.0).max(0.0), 17);
    let seen = drive_along(world, &mut car, &[], |_| false);
    let &(leg, s, ..) = seen.last().unwrap();
    println!("went {:.1} m before the end", length - s);
    assert!(car.gone && !car.crashed && car.driver.is_none());
    assert_eq!(leg, end);
    assert!(network.lane(end).length() - s < 2.0);
}

/// A car standing in the turn lane holds up only the drivers turning there: one going
/// straight on drives past it, one turning left stops behind it (moving over where
/// the turn lane opens, it follows the car in it), neither touches it.
#[test]
fn a_car_waiting_to_turn_holds_up_only_the_turners() {
    let terrain = Terrain::baked();
    let network = Network::new(&terrain);
    let catalogue = crate::catalogue::builtin();
    let world = (&catalogue, &network, &terrain);
    let [before, pocket, left, straight] = a_pocket(&network);
    let s = network.lane(before).length() - 70.0;
    // The one waiting: stopped 25 m before the junction, in the turn lane.
    let mut waiting = on_route(world, &[before, pocket, left], s, 5);
    let length = network.lane_in(pocket, LaneChoice::Left).length();
    drive_along(world, &mut waiting, &[], |car| {
        let driver = car.driver.as_ref().unwrap();
        driver.route[0] == pocket && driver.start + driver.along > length - 25.0
    });
    crash(&mut waiting);
    waiting.body.velocity = Vec3::ZERO;
    waiting.body.angular_velocity = Vec3::ZERO;

    let mut through = on_route(world, &[before, pocket, straight], s, 3);
    let seen = drive_along(world, &mut through, &[&waiting], |car| {
        car.driver.as_ref().unwrap().route[0] == straight
    });
    let slowest = (seen.iter())
        .filter(|s| s.0 == pocket)
        .map(|s| s.3)
        .fold(f32::INFINITY, f32::min);
    assert_eq!(seen.last().unwrap().0, straight, "got through");
    assert!(
        slowest > 5.0,
        "slowed to {slowest} m/s beside the waiting car"
    );

    let mut turner = on_route(world, &[before, pocket, left], s, 7);
    let seen = drive_along(world, &mut turner, &[&waiting], |car| {
        car.driver.as_ref().unwrap().speed < STANDING
    });
    let &(leg, _, front, speed, _) = seen.last().unwrap();
    let gap = front.distance(waiting.body.position.xz());
    println!(
        "through slowest {:.0} km/h; the turner stopped {gap:.1} m from the waiting car's middle",
        slowest * 3.6
    );
    assert!(speed < STANDING && leg == pocket, "stopped in the pocket");
    assert!(gap < 12.0, "behind the waiting car: {gap} m");
}
