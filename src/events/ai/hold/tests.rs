//! The look by itself, by a car standing on a road of Gerach's.

use super::super::roam::tests::{Dice, gerach, place};
use super::*;
use crate::car::CarSetup;

/// A car on an open road, one by it `x` ahead and `y` to its left (m) facing the way it does (`along`) or it, and what
/// that one does with the others there.
fn goes(k: u64, (x, y, along): (f32, f32, bool), others: &[(f32, f32)]) -> (Go, f32) {
    let (_, net) = gerach();
    let on = place(&net, &mut Dice(k), |on, road| {
        let near = net.terrain.obstacles.near(net.point(on), 20.0).count();
        road.for_cars() && !road.bridge && road.width > 5.0 && near == 0
    });
    let (at, height) = (net.point(on), net.height(on));
    let way = net.graph.stretches[on.stretch as usize].way(on.s);
    let left = Vec2::new(way.y, -way.x);
    let shape = Shape::of(&CarSetup::named("vireo.2-0"), 0.0);
    let car = |(x, y): (f32, f32), forward: Vec2| Other {
        at: at + way * x + left * y,
        velocity: Vec2::ZERO,
        forward,
        half_length: shape.half.x,
        half_width: shape.half.y,
    };
    let forward = if along { way } else { -way };
    let middle = car((x, y), forward).at;
    let look = Look {
        me: (
            Pose {
                rear: middle - forward * shape.ahead,
                forward,
                height,
            },
            shape,
        ),
        him: (car((0.0, 0.0), way), height),
        others: others.iter().map(|&at| car(at, way)).collect(),
        was: None,
    };
    let began = std::time::Instant::now();
    (look.choose(&net), began.elapsed().as_secs_f32() * 1e3)
}

/// One that shuts it in stays; one pushed off it goes back against it, in reverse where it faces away.
#[test]
fn it_keeps_a_car_shut_in() {
    let long = 2.0 * Shape::of(&CarSetup::named("vireo.2-0"), 0.0).half.x;
    for k in 1..=4 {
        let behind = [(-long - 0.1, 0.0)];
        let (go, _) = goes(k, (long + 0.1, 0.0, true), &behind);
        assert_eq!(go.far, 0.0, "{k}: it's against it: {go:?}");
        let (go, _) = goes(k, (long + 2.5, 0.0, true), &behind);
        assert!(go.back && go.far > 1.0, "{k}: facing away: {go:?}");
        let (go, _) = goes(k, (long + 2.5, 0.0, false), &behind);
        assert!(!go.back && go.far > 1.0, "{k}: facing it: {go:?}");
    }
}

/// With its tail and its nose shut already, one more doesn't pile onto it.
#[test]
fn it_doesnt_crowd_a_car_thats_shut_in() {
    let long = 2.0 * Shape::of(&CarSetup::named("vireo.2-0"), 0.0).half.x;
    let shut = [(long + 0.1, 0.0), (-long - 0.1, 0.0)];
    for k in 1..=4 {
        let (go, _) = goes(k, (-2.0 * long - 1.0, 0.0, true), &shut);
        assert_eq!(go.far, 0.0, "{k}: {go:?}");
    }
}

/// What a look costs.
#[test]
#[ignore = "measures"]
fn measure_a_look() {
    let mut took: Vec<f32> = (1..200)
        .map(|k| {
            goes(
                k,
                (-8.0, 1.0, true),
                &[(5.0, 0.0), (-5.0, -3.0), (9.0, 2.0)],
            )
            .1
        })
        .collect();
    took.sort_by(f32::total_cmp);
    println!(
        "a look (ms): median {:.2}, most {:.2}",
        took[took.len() / 2],
        took[took.len() - 1]
    );
}
