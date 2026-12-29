//! An AI car on a road with traffic made for it.

use super::super::chase::tests::{Field, One};
use super::super::chase::{Ground, Rule};
use super::super::net::{Net, back};
use super::super::roam::tests::{Dice, gerach, place};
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
