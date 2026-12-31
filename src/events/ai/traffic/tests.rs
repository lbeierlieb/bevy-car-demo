//! An AI car on a road with traffic made for it.

use super::super::chase::tests::{Field, One};
use super::super::chase::{Ground, Rule};
use super::super::net::{Net, back};
use super::super::roam::tests::{Dice, gerach, in_parallel, place};
use super::super::roam::{Desk, Driver, Want};
use super::*;
use crate::maths;
use crate::road_graph::{Leg, OnRoad};

/// A straight stretch of road with a lane each way and no side roads for `length` m, the way
/// along it.
fn straight(net: &Net, length: f32, seed: u64) -> Leg {
    let on = place(net, &mut Dice(seed), |on, road| {
        let stretch = &net.graph.stretches[on.stretch as usize];
        let way = stretch.way(on.s);
        (5.5..7.5).contains(&road.width)
            && road.for_cars()
            && road.oneway == 0
            && stretch.length() > length
            && (0..=20).all(|i| {
                let s = stretch.length() * i as f32 / 20.0;
                stretch.way(s).dot(way) > 0.93
            })
    });
    Leg {
        stretch: on.stretch,
        forward: true,
    }
}

/// Where a car stands `s` metres along `leg` on its right side, and which way it faces.
fn lane(net: &Net, leg: Leg, s: f32) -> (Vec2, Vec2) {
    let length = net.graph.stretches[leg.stretch as usize].length();
    let on = OnRoad {
        stretch: leg.stretch,
        s: if leg.forward { s } else { length - s },
    };
    let way = net.way(leg, on.s);
    let left = Vec2::new(way.y, -way.x);
    (net.point(on) - left * net.width(on) / 4.0, way)
}

/// One AI car `from` metres along `leg`, going to `to` metres along it, among `traffic`.
fn on_the_road(net: &std::sync::Arc<Net>, leg: Leg, (from, to): (f32, f32)) -> Field {
    let (terrain, _) = gerach();
    let (at, way) = lane(net, leg, from);
    let start = (at, maths::atan2(-way.x, -way.y));
    let rule = Rule::Hunt {
        tag: true,
        head_start: 0.0,
    };
    let mut field = Field::new(
        terrain,
        Ground::of(net.clone()),
        rule,
        (&["vireo.2-0"], &[start]),
        1,
        Box::new(move |_| start),
    );
    field.resets = false;
    let mut driver = Driver::new(net.clone(), Desk::here(), 0.95);
    driver.want(Some(Want::To {
        at: lane(net, leg, to).0,
        stop: false,
    }));
    field.all[0].driven = Some(Box::new(move |car, sense| driver.drive(car, sense)));
    field
}

/// How far along `leg` a place is (m).
fn along(net: &Net, leg: Leg, p: Vec2) -> f32 {
    let stretch = &net.graph.stretches[leg.stretch as usize];
    let s = (net.near(p, 30.0).iter())
        .find(|beside| beside.on.stretch == leg.stretch)
        .map_or(-1.0, |beside| beside.on.s);
    if leg.forward { s } else { stretch.length() - s }
}

fn unhurt(one: &One) {
    assert_eq!((one.hits, one.wrecks), (0, 0), "it hit something");
}

/// A tractor on a free road is overtaken, soon and without touching it.
#[test]
fn a_slow_car_is_overtaken() {
    let (_, net) = gerach();
    let leg = straight(&net, 600.0, 4);
    let mut field = on_the_road(&net, leg, (20.0, 590.0));
    let (at, way) = lane(&net, leg, 110.0);
    field.only(&[(at, way * 8.0)]);
    while field.time < 25.0 {
        field.step();
        let mine = along(&net, leg, field.all[0].car.body.position.xz());
        let theirs = field.traffic.as_ref().unwrap().cars[0].body.position.xz();
        let theirs = along(&net, leg, theirs);
        if mine > theirs + 15.0 {
            println!("past it after {:.1} s, {mine:.0} m along", field.time);
            unhurt(&field.all[0]);
            return;
        }
    }
    panic!("still behind it");
}

/// With cars coming the other way it stays behind, close and as fast, and goes past after them.
#[test]
fn a_gap_is_waited_for() {
    let (_, net) = gerach();
    let leg = straight(&net, 600.0, 4);
    let length = net.graph.stretches[leg.stretch as usize].length();
    let mut field = on_the_road(&net, leg, (20.0, 590.0));
    let (at, way) = lane(&net, leg, 80.0);
    let mut cars = vec![(at, way * 8.0)];
    let other = back(leg);
    for i in 0..4 {
        let (at, way) = lane(&net, other, length - 230.0 - 40.0 * i as f32);
        cars.push((at, way * 14.0));
    }
    field.only(&cars);
    let (mut met, mut close) = (0, false);
    while field.time < 40.0 {
        field.step();
        let of = |p: Vec3| along(&net, leg, p.xz());
        let mine = of(field.all[0].car.body.position);
        let cars = &field.traffic.as_ref().unwrap().cars;
        let slow = of(cars[0].body.position);
        met = cars[1..]
            .iter()
            .filter(|car| of(car.body.position) < mine)
            .count();
        close |= met < 4 && (0.0..25.0).contains(&(slow - mine));
        if mine > slow + 15.0 {
            println!("past it after {:.1} s, {met} met", field.time);
            unhurt(&field.all[0]);
            assert_eq!(met, 4, "it went past in between");
            assert!(close, "it hung back");
            return;
        }
    }
    panic!("still behind it, {met} met");
}

/// One broken down in its lane is passed.
#[test]
fn a_standing_car_is_passed() {
    let (_, net) = gerach();
    let leg = straight(&net, 600.0, 4);
    let mut field = on_the_road(&net, leg, (20.0, 590.0));
    let (at, way) = lane(&net, leg, 140.0);
    field.only(&[(at, way * 0.1)]);
    while field.time < 20.0 {
        field.step();
        if along(&net, leg, field.all[0].car.body.position.xz()) > 160.0 {
            println!("past it after {:.1} s", field.time);
            return unhurt(&field.all[0]);
        }
    }
    panic!("still behind it");
}

/// Two side by side shut the road: it doesn't wait for them, but gets where it wants round them or
/// by another way.
#[test]
fn a_shut_road_is_got_round() {
    let (_, net) = gerach();
    let leg = straight(&net, 600.0, 5);
    let mut field = on_the_road(&net, leg, (20.0, 300.0));
    let (at, way) = lane(&net, leg, 140.0);
    let (beside, _) = lane(
        &net,
        back(leg),
        net.graph.stretches[leg.stretch as usize].length() - 140.0,
    );
    field.only(&[(at, way * 0.1), (beside, way * -0.1)]);
    while field.time < 180.0 {
        field.step();
        if along(&net, leg, field.all[0].car.body.position.xz()) > 160.0 {
            println!("past them after {:.1} s", field.time);
            return unhurt(&field.all[0]);
        }
    }
    panic!("at {:.0}", field.all[0].car.body.position.xz());
}

/// Turning off tightly at junctions with one coming towards it round the corner and one slow ahead there,
/// it stays on the road: nothing beside it is touched.
#[test]
fn it_keeps_off_the_corners_in_tight_turns() {
    let (_, net) = gerach();
    let mut dice = Dice(21);
    let length = |leg: Leg| net.graph.stretches[leg.stretch as usize].length();
    let mut turns: Vec<(Leg, Leg)> = Vec::new();
    while turns.len() < 48 {
        let on = place(&net, &mut dice, |on, road| {
            let length = net.graph.stretches[on.stretch as usize].length();
            road.for_cars() && road.oneway == 0 && road.width > 4.5 && length > 60.0
        });
        let leg = Leg {
            stretch: on.stretch,
            forward: on.s > net.graph.stretches[on.stretch as usize].length() / 2.0,
        };
        let end = if leg.forward { length(leg) } else { 0.0 };
        let turn = net.onwards(leg).find(|&next| {
            let begin = if next.forward { 0.0 } else { length(next) };
            next.stretch != leg.stretch
                && length(next) > 60.0
                && net.width(OnRoad {
                    stretch: next.stretch,
                    s: begin,
                }) > 4.5
                && net.way(leg, end).dot(net.way(next, begin)) < 0.3
        });
        turns.extend(turn.map(|next| (leg, next)));
    }
    let went = in_parallel(&turns, |&(leg, next)| {
        let mut field = on_the_road(&net, leg, (length(leg) - 55.0, length(leg)));
        let (at, way) = lane(&net, next, 25.0);
        let (coming, back_way) = lane(&net, back(next), length(next) - 45.0);
        field.only(&[(at, way * 5.0), (coming, back_way * 7.0)]);
        let mut driver = Driver::new(net.clone(), Desk::here(), 0.95);
        driver.want(Some(Want::Along(vec![leg, next])));
        field.all[0].driven = Some(Box::new(move |car, sense| driver.drive(car, sense)));
        while field.time < 14.0 {
            field.step();
        }
        let one = &field.all[0];
        (one.touches, one.hits, one.car.body.position.xz())
    });
    let mut bad = 0;
    for ((leg, next), (touches, hits, at)) in turns.iter().zip(went) {
        if touches + hits > 0 {
            bad += 1;
            println!("{leg:?} to {next:?}: {touches} touches, {hits} hits, at {at}");
        }
    }
    println!("{bad} of {} bad", turns.len());
    assert_eq!(bad, 0);
}

/// What a car does that's slower than without traffic.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Does {
    /// No traffic matters to it.
    Drives,
    /// It keeps a lane for it, nobody right ahead there, at what its line allows.
    Keeps,
    /// The same, slower for a bend (`IN_BENDS`).
    Bends,
    /// Slower for one it meets.
    Meets,
    /// Nothing holds it: it's gaining the speed it lost.
    Gains,
    /// Slower for getting back to its place across the road, or for the corners ahead off its line.
    Turn,
    Corner,
    Follows,
    Passes,
    Waits,
    Moves,
    Broken,
}

/// Where a car was each step, how fast and doing what.
type Track = Vec<(Vec2, f32, Does)>;

/// Whether what it does (`Among::what`) has some of the traffic close ahead where it drives, not
/// coming at it.
fn someone_ahead(what: &str) -> bool {
    let numbers = |text: &str| -> Vec<f32> {
        (text.split([' ', ',', ']', ':']))
            .filter_map(|word| word.parse().ok())
            .collect()
    };
    let mut parts = what.split(" [");
    let here = parts.next().and_then(|text| numbers(text).last().copied());
    parts.any(|met| {
        let (Some(here), &[ahead, lane, speed, ..]) = (here, &numbers(met)[..]) else {
            return false;
        };
        (0.0..50.0).contains(&ahead) && (lane - here).abs() < 2.0 && speed > -1.0
    })
}

/// Its way from `start` to `to` by itself (`after` somebody or not), with so much traffic about: where it was each step, how
/// fast and doing what, and how often it hit some. None: it wasn't there after ten minutes.
fn way_of(
    net: &std::sync::Arc<Net>,
    (start, to): ((Vec2, f32), Vec2),
    (trim, after): (&str, bool),
    traffic: Option<(usize, u64)>,
) -> Option<(Track, u32)> {
    /// The traffic is there first (s).
    const COMES: f32 = 15.0;
    let (terrain, _) = gerach();
    let rule = Rule::Hunt {
        tag: true,
        head_start: 0.0,
    };
    let ground = Ground::of(net.clone());
    let mut field = Field::new(
        terrain,
        ground,
        rule,
        (&[trim], &[start]),
        1,
        Box::new(move |_| start),
    );
    field.resets = false;
    if let Some((cars, seed)) = traffic {
        field.among(cars, seed);
    }
    let mut driver = Driver::new(net.clone(), Desk::here(), 0.95);
    driver.is_after(after);
    driver.want(Some(Want::To {
        at: to,
        stop: false,
    }));
    let does = std::sync::Arc::new(std::sync::Mutex::new(Does::Drives));
    let (said, mut steps) = (does.clone(), 0u32);
    field.all[0].driven = Some(Box::new(move |car, sense| {
        steps += 1;
        if steps as f32 * STEP < COMES {
            return crate::car::DriverInput {
                brake: 1.0,
                ..crate::car::DriverInput::for_car(car)
            };
        }
        let input = driver.drive(car, sense);
        let what = driver.among_what();
        if std::env::var("TRACE").is_ok() && steps % 12 == 0 && steps as f32 * STEP < 200.0 {
            println!(
                "{:.2} s at {:.1} v {:.1} : {} | {what}",
                steps as f32 * STEP,
                car.body.position.xz(),
                car.forward_speed(),
                driver.does()
            );
        }
        *said.lock().unwrap() = if !car.drivetrain.running {
            Does::Broken
        } else if what == "stands" || what == "moves" {
            Does::Moves
        } else if car.body.velocity.length() < 1.0 {
            Does::Waits
        } else if what.contains(" past") {
            Does::Passes
        } else if what.contains("free") {
            Does::Drives
        } else if someone_ahead(&what) {
            Does::Follows
        } else if what.contains("open ") && what.contains("gains ") {
            Does::Gains
        } else if what.contains("open ") && what.contains("turn ") {
            Does::Turn
        } else if what.contains("open ") && what.contains("corner ") {
            Does::Corner
        } else if what.contains("open ") {
            Does::Keeps
        } else if what.contains("bend ") {
            Does::Bends
        } else {
            Does::Meets
        };
        input
    }));
    let mut track = Vec::new();
    while field.time < COMES + 600.0 {
        field.step();
        let body = &field.all[0].car.body;
        let at = body.position.xz();
        if at.distance(to) < 20.0 {
            return Some((track, field.all[0].hits));
        }
        if field.time >= COMES {
            track.push((at, body.velocity.length(), *does.lock().unwrap()));
        }
    }
    let car = &field.all[0].car;
    println!(
        "still at {:.0} (to {to:.0}), doing {:?}, engine {}",
        car.body.position.xz(),
        does.lock().unwrap(),
        car.drivetrain.running
    );
    None
}

/// Measuring: what the traffic costs a car on its way: the same ways with and without it. Where the
/// time goes is reckoned against how fast it was at each place without. (`WAYS=n`, `CARS=n` round
/// it; `ONE=k`: only that way; `TRACE=1`: what it does five times a second.)
#[test]
#[ignore = "measures: minutes"]
fn measure_time_among_traffic() {
    let var = |name: &str, or: usize| std::env::var(name).map_or(or, |v| v.parse().unwrap());
    let (ways, cars) = (var("WAYS", 32) as u64, var("CARS", 30));
    let (_, net) = gerach();
    let jobs: Vec<u64> = match std::env::var("ONE") {
        Ok(one) => vec![one.parse().unwrap()],
        Err(_) => (0..ways).collect(),
    };
    let all = super::super::roam::tests::in_parallel(&jobs, |&seed| {
        let mut dice = Dice(100 + seed);
        let from = place(&net, &mut dice, |_, road| {
            road.for_cars() && road.oneway == 0
        });
        let at = net.point(from);
        let to = place(&net, &mut dice, |on, road| {
            road.for_cars() && (2000.0..5000.0).contains(&net.point(on).distance(at))
        });
        let leg = Leg {
            stretch: from.stretch,
            forward: seed % 2 == 0,
        };
        let way = net.way(leg, from.s);
        let start = (at, maths::atan2(-way.x, -way.y));
        let trim = ["vireo.2-0", "merrow.r80"][(seed / 2 % 2) as usize];
        let go = |traffic| way_of(&net, (start, net.point(to)), (trim, false), traffic);
        Some((go(None)?, go(Some((cars, seed)))))
    });
    const DOES: [Does; 12] = [
        Does::Drives,
        Does::Keeps,
        Does::Bends,
        Does::Meets,
        Does::Gains,
        Does::Turn,
        Does::Corner,
        Does::Follows,
        Does::Passes,
        Does::Waits,
        Does::Moves,
        Does::Broken,
    ];
    let (mut free, mut among, mut more) = (0.0, 0.0, Vec::new());
    let (mut lost, mut elsewhere, mut hits) = ([0.0f32; 12], 0.0, 0);
    for (seed, done) in all.iter().enumerate() {
        let Some(((alone, _), with)) = done else {
            println!("way {seed}: not even without");
            continue;
        };
        let Some((with, hit)) = with else {
            println!(
                "way {seed}: {:.0} s without, not there with",
                alone.len() as f32 * STEP
            );
            continue;
        };
        let (a, b) = (alone.len() as f32 * STEP, with.len() as f32 * STEP);
        let mut cells: std::collections::HashMap<IVec2, Vec<(Vec2, f32)>> = Default::default();
        let cell = |p: Vec2| (p / 20.0).floor().as_ivec2();
        for (at, speed, _) in alone.iter().step_by(6) {
            cells.entry(cell(*at)).or_default().push((*at, *speed));
        }
        let mut here = [0.0f32; 12];
        let mut away = 0.0;
        for (at, speed, does) in with {
            let c = cell(*at);
            let near = (-1..=1)
                .flat_map(|x| (-1..=1).map(move |y| c + IVec2::new(x, y)))
                .filter_map(|c| cells.get(&c))
                .flatten()
                .min_by(|a, b| a.0.distance(*at).total_cmp(&b.0.distance(*at)))
                .filter(|near| near.0.distance(*at) < 15.0);
            match near {
                Some((_, usual)) => {
                    let k = DOES.iter().position(|d| d == does).unwrap();
                    here[k] += STEP * (1.0 - speed / usual.max(1.0));
                }
                None => away += STEP,
            }
        }
        println!(
            "way {seed}: {a:.0} s without, {b:.0} s with ({:+.0} %), {hit} hits, lost {here:.0?}, {away:.0} s on other roads",
            (b / a - 1.0) * 100.0
        );
        free += a;
        among += b;
        hits += hit;
        elsewhere += away;
        more.push(b / a - 1.0);
        (lost.iter_mut().zip(here)).for_each(|(lost, here)| *lost += here);
    }
    more.sort_by(f32::total_cmp);
    println!(
        "== {} ways, {cars} cars: {free:.0} s without, {among:.0} s with, {:+.1} %, the median {:+.1} %, {hits} hits; lost {:?} {lost:.0?}, {elsewhere:.0} s on other roads",
        more.len(),
        (among / free - 1.0) * 100.0,
        more[more.len() / 2] * 100.0,
        DOES,
    );
}

/// Measuring: back to where it's after somebody a few hundred metres behind it on a one-way road, against
/// the traffic: how long, and how often it hits some. (`WAYS=n`, `CARS=n`.)
#[test]
#[ignore = "measures: minutes"]
fn measure_back_against_the_traffic() {
    let var = |name: &str, or: usize| std::env::var(name).map_or(or, |v| v.parse().unwrap());
    let (ways, cars) = (var("WAYS", 24) as u64, var("CARS", 30));
    let (_, net) = gerach();
    let jobs: Vec<u64> = (0..ways).collect();
    let all = super::super::roam::tests::in_parallel(&jobs, |&seed| {
        let mut dice = Dice(900 + seed);
        let from = place(&net, &mut dice, |on, road| {
            let length = net.graph.stretches[on.stretch as usize].length();
            road.oneway != 0
                && road.width > 6.0
                && length > 800.0
                && (350.0..length - 350.0).contains(&on.s)
        });
        let leg = [true, false]
            .map(|forward| Leg {
                stretch: from.stretch,
                forward,
            })
            .into_iter()
            .find(|&leg| !net.wrong_way(leg))
            .unwrap();
        let (at, way) = lane(&net, leg, from.s);
        let start = (at, maths::atan2(-way.x, -way.y));
        let behind = from.s - if leg.forward { 300.0 } else { -300.0 };
        let to = net.point(OnRoad { s: behind, ..from });
        let trim = ["vireo.2-0", "merrow.r80"][(seed % 2) as usize];
        way_of(&net, (start, to), (trim, true), Some((cars, seed)))
    });
    let there: Vec<(f32, u32)> = (all.iter().flatten())
        .map(|(track, hits)| (track.len() as f32 * STEP, *hits))
        .collect();
    for (seed, one) in all.iter().enumerate() {
        let one = one
            .as_ref()
            .map(|(track, hits)| (track.len() as f32 * STEP, *hits));
        println!("  {seed}: {one:.0?}");
    }
    println!(
        "== {} of {ways} back, after {:.0} s on average, {} hits",
        there.len(),
        there.iter().map(|one| one.0).sum::<f32>() / there.len().max(1) as f32,
        there.iter().map(|one| one.1).sum::<u32>(),
    );
}
