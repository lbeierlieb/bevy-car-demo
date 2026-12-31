//! The look ahead by itself, on Gerach's roads.

use std::time::Instant;

use super::super::Turns;
use super::super::manoeuvre::{Shape, touches};
use super::super::roam::tests::{Dice, gerach, place};
use super::*;
use crate::car::CarSetup;

/// A look at a car on a road: the chaser comes at it `along` metres on, at `speed` the way `ahead` or back.
fn look(net: &Net, on: OnRoad, (along, speed, ahead): (f32, f32, bool), others: usize) -> Look {
    let setup = CarSetup::named("vireo.2-0");
    let pace = super::super::Grip::of(&setup);
    let half = Vec2::new(setup.hull.half.z, setup.hull.half.x);
    let able = Able {
        lateral: pace.lateral * PUSH,
        braking: pace.braking * PUSH,
        accel: pace.accel,
        power: 90.0,
        tightest: Turns::of(&setup).tightest,
        half,
    };
    let stretch = &net.graph.stretches[on.stretch as usize];
    let body = |s: f32, forward: Vec2| Body {
        at: stretch.point(s),
        forward,
        speed,
        bend: 0.0,
    };
    let height = net.height(on);
    let way = stretch.way(on.s);
    let there = stretch.way(on.s + along);
    let mut dice = Dice(5);
    Look {
        me: (
            body(on.s + along, if ahead { there } else { -there }),
            able,
            height,
        ),
        him: (body(on.s, way), able, height),
        gains: 0.0,
        open: 0.0,
        aim: Aim::Touch,
        others: (0..others)
            .map(|_| Other {
                at: stretch.point(on.s) + Vec2::new(dice.roll(), dice.roll()) * 60.0,
                velocity: way * 10.0,
                forward: way,
                half_length: 2.2,
                half_width: 0.9,
            })
            .collect(),
        was: None,
    }
}

/// What a look costs, in a village and outside: about the same everywhere.
#[test]
#[ignore = "measures"]
fn measure_a_look() {
    let (_, net) = gerach();
    let mut dice = Dice(3);
    let mut all = Vec::new();
    for _ in 0..400 {
        let on = place(&net, &mut dice, |on, road| {
            let length = net.graph.stretches[on.stretch as usize].length();
            road.for_cars() && on.s > 5.0 && on.s + 50.0 < length
        });
        for scene in [(40.0, 15.0, false), (-15.0, 20.0, true)] {
            if on.s + scene.0 < 0.0 {
                continue;
            }
            let look = look(&net, on, scene, 4);
            let start = Instant::now();
            let choice = look.choose(&net);
            all.push(start.elapsed());
            assert!(choice.hits >= 0.0);
        }
    }
    // What it's made of.
    let mut dice = Dice(3);
    let setup = CarSetup::named("vireo.2-0");
    let shape = Shape::of(&setup, 0.0);
    let (mut ground, mut stands, mut gathers) = (0.0, 0.0, 0.0);
    let mut boxes = 0;
    const EACH: usize = 200;
    for _ in 0..200 {
        let on = place(&net, &mut dice, |_, road| road.for_cars());
        let (at, height) = (net.point(on), net.height(on));
        let points: Vec<Vec2> = (0..EACH)
            .map(|_| at + Vec2::new(dice.roll() - 0.5, dice.roll() - 0.5) * 60.0)
            .collect();
        let time = |sum: &mut f64, of: &mut dyn FnMut(Vec2) -> bool| {
            let start = Instant::now();
            let count = points.iter().filter(|p| of(**p)).count();
            *sum += start.elapsed().as_secs_f64() * 1e9 / (200 * EACH) as f64;
            count
        };
        time(&mut ground, &mut |p| {
            net.terrain.ground(p.x, p.y, height + 0.5).height > 0.0
        });
        time(&mut stands, &mut |p| {
            touches(&net, &shape, (p, Vec2::Y), height + 0.5)
        });
        let start = Instant::now();
        boxes += net.terrain.obstacles.near(at, 50.0).count();
        gathers += start.elapsed().as_secs_f64() * 1e6 / 200.0;
    }
    println!(
        "a look at the ground {ground:.0} ns, at what stands there {stands:.0} ns; the {} boxes in 50 m \
         {gathers:.1} µs",
        boxes / 200
    );
    all.sort();
    println!(
        "a look: median {:?}, 90 % {:?}, 99 % {:?}, most {:?}",
        all[all.len() / 2],
        all[all.len() * 9 / 10],
        all[all.len() * 99 / 100],
        all[all.len() - 1]
    );
}

/// What drives beside the other takes that way out from it; without that it has both.
#[test]
fn a_car_beside_it_leaves_it_no_way_out_there() {
    let (_, net) = gerach();
    let mut dice = Dice(11);
    for _ in 0..6 {
        let on = place(&net, &mut dice, |on, road| {
            let stretch = &net.graph.stretches[on.stretch as usize];
            let straight = |s: f32| stretch.way(s).dot(stretch.way(on.s)) > 0.999;
            road.for_cars()
                && road.width > 7.0
                && on.s > 5.0
                && on.s + 60.0 < stretch.length()
                && (1..=6).all(|i| straight(on.s + i as f32 * 10.0))
        });
        let mut look = look(&net, on, (-15.0, 15.0, true), 0);
        let (him, able, height) = look.him;
        let left = left_of(him.forward);
        // How far to its left and right it could be in a second.
        let reaches = |look: &Look| {
            let ways = Ways {
                net: &net,
                standing: Standing::about(&net, him.at, STANDS_ABOUT, 3.0),
                others: &look.others,
            };
            (theirs(&ways, &able, (him, height), 0.0).iter())
                .map(|could| (could.bodies[10].at - him.at).dot(left))
                .fold((0.0f32, 0.0f32), |(l, r), x| (l.max(x), r.max(-x)))
        };
        let free = reaches(&look);
        look.others.push(Other {
            at: him.at + left * 2.4,
            velocity: him.velocity(),
            forward: him.forward,
            half_length: 2.2,
            half_width: 0.9,
        });
        let beside = reaches(&look);
        assert!(free.0 > 1.0 && free.1 > 1.0, "{free:?}");
        assert!(beside.0 < 0.5 * free.0, "{beside:?}, {free:?}");
        assert!(beside.1 > 1.0, "{beside:?}");
    }
}
