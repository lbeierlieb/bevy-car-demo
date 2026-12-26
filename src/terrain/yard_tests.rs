//! The old farmyards' closed fronts on the baked map (`FenceKind::yard`; the bake's
//! `closed_yards.rs`): out of the way, their open gates wide enough to drive in, their shut
//! ones hiding nobody's car.

use super::*;
use crate::fences::{Fence, Gate, gates};
use crate::maths;
use crate::physics::collision::Upright;
use crate::traffic::parked;

/// A car, a big one (m).
const CAR: Vec2 = Vec2::new(5.0, 2.0);

/// Points along a fence, at most `step` apart.
fn along(fence: &Fence, step: f32) -> impl Iterator<Item = Vec2> + '_ {
    fence.points.windows(2).flat_map(move |w| {
        let n = (w[0].distance(w[1]) / step).ceil().max(1.0) as usize;
        (0..=n).map(move |k| w[0].lerp(w[1], k as f32 / n as f32))
    })
}

/// Whether a car at `p` with its nose towards `way` touches a wall, tree or parked car.
fn blocked(terrain: &Terrain, p: Vec2, way: Vec2, size: Vec2) -> bool {
    let ground = terrain.land(p.x, p.y).0;
    let car = Upright {
        center: p,
        half: size / 2.0,
        bottom: ground + 0.3,
        top: ground + 1.4,
        angle: way.to_angle(),
    }
    .obb();
    (terrain.obstacles.near(p, size.length()))
        .any(|o| o.top > ground + 0.3 && o.obb().contact(&car).is_some())
}

/// The map with its parked cars, their places.
fn with_parked() -> (Terrain, Vec<parked::ParkedCar>) {
    let mut terrain = Terrain::baked();
    let spots = parked::spots(&terrain, &terrain.obstacles);
    let cars = parked::cars(&terrain, &spots, &crate::catalogue::builtin());
    let solids = cars.iter().map(|c| c.solid).collect();
    terrain.obstacles = terrain.obstacles.with_parked(solids);
    (terrain, cars)
}

/// Walls and gates keep off roads, lots, junctions' and the shops' and events' places, and
/// where the rescue sets cars down before them is free.
#[test]
fn closed_yards_keep_out_of_the_way() {
    let terrain = Terrain::baked();
    let gates = gates(&terrain.fences);
    let shut = gates.iter().filter(|g| g.shut).count();
    println!("{} gates, {shut} shut", gates.len());
    assert!(gates.len() >= 60, "{} gates", gates.len());
    assert!(shut >= 5 && 3 * shut < gates.len(), "{shut} gates shut");
    let places: Vec<Vec2> = [
        include_str!("../../assets/shops.cfg"),
        include_str!("../../assets/events.cfg"),
    ]
    .iter()
    .flat_map(|text| text.lines())
    .filter_map(|line| {
        let words: Vec<&str> = line.split('#').next()?.split_whitespace().collect();
        let number = |k: usize| words.get(k)?.parse::<f32>().ok();
        let first = usize::from(number(0).is_none());
        Some(Vec2::new(number(first)?, number(first + 1)?))
    })
    .collect();
    assert!(places.len() > 50);
    for fence in terrain.fences.iter().filter(|f| f.kind.yard()) {
        assert!(fence.home.is_some());
        for p in along(fence, 0.5) {
            let clear = terrain.road_clearance(p, 2.0);
            assert!(clear > 0.4, "{:?} at {p} {clear} m off a road", fence.kind);
            assert!(terrain.lot_at(p).is_none(), "{:?} at {p}", fence.kind);
            assert!(places.iter().all(|q| q.distance(p) > 8.0), "{p} by a shop");
        }
    }
    for gate in &gates {
        for heading in [gate.inward, gate.inward.perp()] {
            let Some((p, yaw)) = terrain.drive_spot(gate.at, heading) else {
                continue;
            };
            let way = Vec2::new(-maths::sin(yaw), -maths::cos(yaw));
            let on_car = |q: Vec2| {
                let from = q - p;
                from.dot(way).abs() < CAR.x / 2.0 + 0.3 && from.perp_dot(way).abs() < 1.3
            };
            assert!(
                !(terrain.fences.iter())
                    .filter(|f| f.kind.yard())
                    .any(|f| along(f, 0.3).any(on_car)),
                "the drive spot at {p} by the gate at {}",
                gate.at
            );
        }
    }
}

/// A car drives straight in from the street through every open gate, past its leaves.
#[test]
fn cars_get_through_the_open_gates() {
    let (terrain, _) = with_parked();
    let mut closed = Vec::new();
    for gate in gates(&terrain.fences).iter().filter(|g| !g.shut) {
        let way = |d: f32| gate.at + gate.inward * d;
        // From where its nose is before the posts to where its tail is past them.
        let steps = 0..=16;
        if let Some(d) = (steps.map(|k| -2.5 + 0.375 * k as f32))
            .find(|&d| blocked(&terrain, way(d), gate.inward, CAR))
        {
            closed.push((gate.at, d));
        }
    }
    assert!(closed.is_empty(), "{closed:?}");
}

/// No car is parked behind a shut gate with no other way out: from every car near one a
/// way as wide as a car leads to a street.
#[test]
fn shut_gates_hide_no_car() {
    const STEP: f32 = 0.5;
    const REACH: i32 = 90;
    let terrain = Terrain::baked();
    let (_, cars) = with_parked();
    let shut: Vec<Gate> = (gates(&terrain.fences).into_iter())
        .filter(|g| g.shut)
        .collect();
    let mut seen = 0;
    for car in &cars {
        let from = car.solid.center;
        if !(shut.iter()).any(|g| g.at.distance(from) < 30.0) {
            continue;
        }
        seen += 1;
        // (A round car as wide as a car.)
        let free = |p: Vec2| {
            let ground = terrain.land(p.x, p.y).0;
            (terrain.obstacles.near(p, 2.0)).all(|o| {
                let local = Vec2::from_angle(-o.angle).rotate(p - o.center).abs() - o.half;
                o.top < ground + 0.3 || local.max(Vec2::ZERO).length() > 1.0
            })
        };
        let mut found = std::collections::HashSet::from([(0, 0)]);
        let mut next = vec![(0i32, 0i32)];
        let mut out = false;
        while let Some((i, j)) = next.pop() {
            let p = from + Vec2::new(i as f32, j as f32) * STEP;
            if terrain.road_clearance(p, 1.0) < 0.1 {
                out = true;
                break;
            }
            for d in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let c = (i + d.0, j + d.1);
                let q = from + Vec2::new(c.0 as f32, c.1 as f32) * STEP;
                if c.0.abs() < REACH && c.1.abs() < REACH && free(q) && found.insert(c) {
                    next.push(c);
                }
            }
        }
        assert!(out, "the car at {from} is shut in");
    }
    println!("{} shut gates, {seen} parked cars near them", shut.len());
    assert!(seen > 0, "no parked car near a shut gate to look at");
}
