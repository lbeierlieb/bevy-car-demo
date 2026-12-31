//! Hunts on the whole map by the hunt's own rules, driven as the server does.

use super::super::STEP;
use super::super::chase::tests::{Driven, Field, One, summary};
use super::super::roam::tests::{Dice, gerach, in_parallel, place};
use super::super::roam::{Desk, Driver, Want};
use super::*;
use crate::events::EventKind;
use crate::events::hunt::{CAUGHT_SPEED, CAUGHT_TIME};
use crate::events::list::lot_starts;

mod lot;
pub mod near;

/// A hunt from a parking lot, the first car the hunted.
pub struct Hunt {
    pub field: Field,
    tag: bool,
    head_start: f32,
    pub slow: f32,
    /// How far the nearest hunter was as it became slow, and how long it's been slow in all (s).
    pub slow_from: f32,
    pub slowly: f32,
    /// Every second: how far the nearest hunter is, how many are within 100 m.
    pub far: Vec<(f32, usize)>,
    pub watch: near::Watch,
}

/// The repo's hunt's marker.
pub fn marker() -> Vec2 {
    let events = crate::events::parse(crate::events::LIST).unwrap();
    let hunt = events.iter().find(|event| event.kind == EventKind::Hunt);
    hunt.unwrap().at
}

impl Hunt {
    pub fn new(trims: &[&str], at: Vec2, tag: bool, head_start: f32, seed: u64) -> Self {
        let (terrain, net) = gerach();
        let starts = lot_starts(&terrain, at, |_| true).unwrap();
        let spots = starts.clone();
        let roads = net.clone();
        // (On R: the nearest road, as the game's.)
        let spot = move |p: Vec2| match net.nearest(p) {
            Some(beside) => {
                let way = net.graph.stretches[beside.on.stretch as usize].way(beside.on.s);
                (net.point(beside.on), maths::atan2(-way.x, -way.y))
            }
            None => spots[0],
        };
        let mut field = Field::new(
            terrain,
            Ground::of(roads),
            Rule::Hunt { tag, head_start },
            (trims, &starts),
            seed,
            Box::new(spot),
        );
        for one in &mut field.all[1..] {
            one.chases = Some(0.0);
            one.car.hold = head_start;
        }
        Self {
            field,
            tag,
            head_start,
            slow: 0.0,
            slow_from: 0.0,
            slowly: 0.0,
            far: Vec::new(),
            watch: default(),
        }
    }

    /// Plays until the hunted's caught or for `most` seconds after the head start; how long after
    /// that it was caught.
    pub fn play(&mut self, most: f32) -> Option<f32> {
        while self.field.time < self.head_start + most {
            let touched = self.field.step();
            let on = self.field.time - self.head_start;
            let prey = &self.field.all[0];
            let at = prey.car.body.position;
            if self.field.steps.is_multiple_of(120) && on > 0.0 {
                let far: Vec<f32> = (self.field.all[1..].iter())
                    .map(|one| one.car.body.position.distance(at))
                    .collect();
                let near = far.iter().filter(|&&far| far < 100.0).count();
                self.far
                    .push((far.into_iter().fold(f32::INFINITY, f32::min), near));
            }
            if on <= 0.0 {
                continue;
            }
            self.watch.step(&self.field, on, false);
            let prey = &self.field.all[0];
            if self.tag && touched.iter().any(|&(i, _)| i == 0) {
                self.watch.step(&self.field, on, true);
                return Some(on);
            }
            let speed = prey.car.body.velocity.length();
            self.slow = if speed < CAUGHT_SPEED && !prey.rescue.has_car() {
                if self.slow == 0.0 {
                    self.slow_from = (self.field.all[1..].iter())
                        .map(|one| one.car.body.position.distance(at))
                        .fold(f32::INFINITY, f32::min);
                }
                self.slowly += STEP;
                self.slow + STEP
            } else {
                0.0
            };
            if self.slow >= CAUGHT_TIME as f32 && (!self.tag || !prey.still) {
                self.watch.step(&self.field, on, true);
                return Some(on);
            }
        }
        None
    }

    /// How often a hunter came near it (within 25 m), and how often it got away from that (60 m).
    pub fn met(&self) -> (u32, u32) {
        let (mut met, mut away, mut near) = (0, 0, false);
        for &(far, _) in &self.far {
            if !near && far < 25.0 {
                (met, near) = (met + 1, true);
            } else if near && far > 60.0 {
                (away, near) = (away + 1, false);
            }
        }
        (met, away)
    }

    /// The nearest a hunter was, how far that was every half minute, and how often at least two
    /// were within 100 m.
    pub fn summary(&self) -> String {
        let least = self.far.iter().map(|f| f.0).fold(f32::INFINITY, f32::min);
        let over: Vec<f32> = self.far.iter().step_by(20).map(|f| f.0).collect();
        let two = self.far.iter().filter(|f| f.1 >= 2).count();
        format!(
            "nearest {least:.0} m, each 20 s {over:.0?}, two near for {two} s, {}",
            summary(&self.field)
        )
    }
}

/// Drives a long way at speed: from place to place, each far from where it is.
fn far_away(seed: u64) -> Driven {
    let (_, net) = gerach();
    let mut driver = Driver::new(net.clone(), Desk::here(), 0.95);
    let mut dice = Dice(seed);
    let mut goal: Option<Vec2> = None;
    Box::new(move |car: &mut Car, sense: &crate::events::ai::Sense| {
        if goal.is_none() || driver.arrived() {
            let at = car.body.position.xz();
            let to = place(&net, &mut dice, |on, road| {
                road.width > 5.0 && net.core(on.stretch) && net.point(on).distance(at) > 3000.0
            });
            goal = Some(net.point(to));
        }
        driver.want(goal.map(|at| Want::To { at, stop: false }));
        driver.drive(car, sense)
    })
}

/// `count` parking lots all over the map with room for a full round, the marker's first.
pub fn lots(count: usize) -> Vec<Vec2> {
    let (terrain, net) = gerach();
    let mut found = vec![marker()];
    while found.len() < count {
        let next = (terrain.lots.iter())
            .map(|lot| lot.rings[0][0])
            .filter_map(|at| {
                let starts = lot_starts(&terrain, at, |_| true).ok()?;
                (starts.len() >= 10).then_some(starts[0].0)
            })
            .filter(|at| terrain.lot_at(*at).is_some())
            // (By a road for cars, not out in the woods.)
            .filter(|&at| {
                let near = net.near(at, 60.0);
                near.iter().any(|b| net.core(b.on.stretch) && b.width > 5.0)
            })
            .map(|at| {
                (
                    found
                        .iter()
                        .map(|f| f.distance(at))
                        .fold(f32::INFINITY, f32::min),
                    at,
                )
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        found.push(next.unwrap().1);
    }
    found
}

/// Whole hunts: how they come out. (`HUNT_CARS=n` hunters, `HUNT_PREY=flees|far|stands`: flees as
/// Infected's clean cars do,
/// `HUNT_RULE=tag|stop`, `HUNT_PACE=equal|quicker|slower`, `HUNT_PLACE=k` only those,
/// `HUNT_ROUNDS=n` of each,
/// `HUNT_LINES=1` a line each, `TAG_TRACE=steps` what each does so often.)
#[test]
#[ignore = "measures whole hunts: many minutes"]
fn measure_hunts() {
    let only = |name: &str, what: &str| std::env::var(name).is_ok_and(|v| v != what);
    let lots = lots(8);
    println!("from {lots:.0?}");
    let (_, net) = gerach();
    let rounds = std::env::var("HUNT_ROUNDS").map_or(lots.len(), |v| v.parse().unwrap());
    let mut jobs = Vec::new();
    for tag in [true, false] {
        for count in [1usize, 3, 7] {
            for prey in ["flees", "far", "stands"] {
                for pace in ["equal", "quicker", "slower"] {
                    for place in 0..rounds {
                        if only("HUNT_RULE", if tag { "tag" } else { "stop" })
                            || only("HUNT_CARS", &count.to_string())
                            || only("HUNT_PREY", prey)
                            || only("HUNT_PACE", pace)
                            || only("HUNT_PLACE", &place.to_string())
                            || prey == "stands" && (pace != "equal" || !tag)
                        {
                            continue;
                        }
                        jobs.push((tag, count, prey, pace, place));
                    }
                }
            }
        }
    }
    let done = in_parallel(&jobs, |&(tag, count, prey, pace, place)| {
        let (hunted, hunter) = match pace {
            "equal" => ("vireo.2-0", "vireo.2-0"),
            "quicker" => ("vireo.2-0", "shrike.3-7-tt"),
            _ => ("shrike.3-7-tt", "vireo.2-0"),
        };
        let mut trims = vec![hunted];
        trims.resize(1 + count, hunter);
        // (More rounds than lots: from the same with the hunted elsewhere.)
        let lot = lots[place % lots.len()];
        let mut hunt = Hunt::new(&trims, lot, tag, 10.0, place as u64);
        hunt.field.mind.lock().unwrap().simple = true;
        match prey {
            "far" => hunt.field.all[0].driven = Some(far_away(place as u64)),
            "stands" => {
                // Beside a road some way off, on it, or hidden off it.
                let mut dice = Dice(place as u64 + 7);
                let on = super::super::roam::tests::place(&net, &mut dice, |on, _| {
                    let far = net.point(on).distance(lot);
                    net.core(on.stretch) && (400.0..900.0).contains(&far)
                });
                let way = net.graph.stretches[on.stretch as usize].way(on.s);
                let off = [0.0, 5.0, 8.0, 5.0, 30.0][place % 5];
                let at = net.point(on) + way.perp() * off;
                hunt.field.stands(0, (at, maths::atan2(-way.x, -way.y)));
            }
            _ => {}
        }
        // (Off the lot already, as soon as a player is.)
        if prey != "stands" {
            let mut dice = Dice(place as u64 + 3);
            let on = super::super::roam::tests::place(&net, &mut dice, |on, _| {
                let far = net.point(on).distance(lot);
                net.core(on.stretch) && (60.0..250.0).contains(&far)
            });
            let way = net.graph.stretches[on.stretch as usize].way(on.s);
            let at = (net.point(on), maths::atan2(-way.x, -way.y));
            hunt.field.puts(0, at);
            hunt.field.all[0].car.hold = 6.0;
        }
        let over = hunt.play(300.0);
        let cost = hunt.field.thought.clone();
        if std::env::var("HUNT_LINES").is_ok() {
            let rule = if tag { "tag" } else { "stop" };
            println!(
                "   {rule} {count} {prey} {pace} at {place}: {over:.0?} {}",
                hunt.summary()
            );
        }
        let near = hunt.far.iter().map(|far| far.0).sum::<f32>() / hunt.far.len().max(1) as f32;
        (over, counts(&hunt.field), cost, near)
    });
    let mut costs = Vec::new();
    for tag in [true, false] {
        for count in [1usize, 3, 7] {
            for prey in ["flees", "far", "stands"] {
                for pace in ["equal", "quicker", "slower"] {
                    let these: Vec<_> = (jobs.iter().zip(&done))
                        .filter(|(j, _)| (j.0, j.1, j.2, j.3) == (tag, count, prey, pace))
                        .collect();
                    if these.is_empty() {
                        continue;
                    }
                    let over: Vec<Option<i32>> =
                        these.iter().map(|(_, d)| d.0.map(|t| t as i32)).collect();
                    let sum = |k: usize| these.iter().map(|(_, d)| d.1[k]).sum::<u32>();
                    println!(
                        "== {} {count} {prey} {pace}: {over:?} stuck {} rescues {} cuts {} \
                         touches {}, the nearest {:.0} m off on average",
                        if tag { "tag" } else { "stop" },
                        sum(0),
                        sum(1),
                        sum(2),
                        sum(3),
                        these.iter().map(|(_, d)| d.3).sum::<f32>() / these.len() as f32
                    );
                }
            }
        }
    }
    for (.., cost, _) in done {
        costs.extend(cost);
    }
    costs.sort();
    println!(
        "a step's thinking (with what the desk does): median {:?}, 99 % {:?}, most {:?}",
        costs[costs.len() / 2],
        costs[costs.len() * 99 / 100],
        costs.last().unwrap()
    );
}

/// A place `off` metres beside the edge of a road 200 to 700 m from the marker, a car standing
/// there clear on open ground, and the way it faces.
fn beside_a_road(off: f32) -> (Vec2, f32) {
    let (terrain, net) = gerach();
    let mut dice = Dice(5);
    loop {
        let on = place(&net, &mut dice, |on, _| {
            net.core(on.stretch) && (200.0..700.0).contains(&net.point(on).distance(marker()))
        });
        let way = net.graph.stretches[on.stretch as usize].way(on.s);
        let from = net.point(on);
        let at = from + way.perp() * (net.width(on) / 2.0 + off);
        let height = net.height(on);
        let count = (off / 1.5) as usize;
        let open = (0..=count).all(|k| {
            let p = from.lerp(at, k as f32 / count as f32);
            let ground = terrain.ground(p.x, p.y, height + 1.0);
            super::super::verge::drivable(ground.surface)
                && (ground.height - height).abs() < 0.8
                && terrain.obstacles.near(p, 3.0).next().is_none()
        });
        // (No other road nearer.)
        let alone =
            (net.near(at, off).iter()).all(|beside| beside.off - beside.width / 2.0 > off - 1.0);
        if open && alone && terrain.lot_at(at).is_none() {
            return (at, maths::atan2(-way.x, -way.y));
        }
    }
}

const FAST: &str = "shrike.3-7-tt";

/// A hunted standing some metres off the road is come to and touched.
#[test]
fn a_car_standing_beside_the_road_is_tagged() {
    let mut hunt = Hunt::new(&["vireo.1-6", FAST], marker(), true, 0.0, 1);
    hunt.field.stands(0, beside_a_road(6.0));
    let over = hunt.play(90.0);
    println!("{over:?} {}", hunt.summary());
    assert!(over.is_some());
    assert_eq!(hunt.field.all[1].cuts, 0, "it wrecked itself");
}

/// Too far off the road, it isn't come to: they wait on the road near it, each at a place of its
/// own, and don't drive about.
#[test]
fn a_car_out_of_reach_is_waited_for() {
    let (terrain, net) = gerach();
    let mut hunt = Hunt::new(&["vireo.1-6", FAST, FAST], marker(), true, 0.0, 1);
    let (at, yaw) = beside_a_road(28.0);
    hunt.field.stands(0, (at, yaw));
    let mut waited = [Vec2::ZERO; 2];
    for part in [100.0, 130.0] {
        assert_eq!(hunt.play(part), None);
        let now = [1, 2].map(|i| hunt.field.all[i].car.body.position.xz());
        println!("{at:.0}: {now:.0?} {}", hunt.summary());
        for (p, one) in now.iter().zip(&hunt.field.all[1..]) {
            assert!(p.distance(at) < 150.0, "{p} is far from {at}");
            assert!(one.car.body.velocity.length() < 0.5, "it drives about");
            let beside = net.nearest(*p).unwrap();
            let off = beside.off - beside.width / 2.0;
            assert!(
                off < 3.0 || terrain.lot_at(*p).is_some(),
                "{off} m off the road"
            );
        }
        assert!(now[0].distance(now[1]) > 20.0);
        if part > 100.0 {
            assert!(now[0].distance(waited[0]) < 1.0 && now[1].distance(waited[1]) < 1.0);
        }
        waited = now;
    }
}

/// A car that flees the simple way (`Mind::simple`) from beside the marker's lot, three hunters after it `head_start` seconds
/// later.
fn fleeing(hunter: &str, head_start: f32) -> Hunt {
    let trims = ["vireo.2-0", hunter, hunter, hunter];
    let mut hunt = Hunt::new(&trims, marker(), false, head_start, 3);
    hunt.field.mind.lock().unwrap().simple = true;
    let (_, net) = gerach();
    let on = place(&net, &mut Dice(3), |on, _| {
        net.core(on.stretch) && (60.0..250.0).contains(&net.point(on).distance(marker()))
    });
    let way = net.graph.stretches[on.stretch as usize].way(on.s);
    hunt.field
        .puts(0, (net.point(on), maths::atan2(-way.x, -way.y)));
    hunt.field.all[0].car.hold = 4.0;
    hunt
}

/// Three hunters after one that has got away some way go for places far from each other.
#[test]
fn hunters_come_from_several_sides() {
    let mut hunt = fleeing("vireo.2-0", 15.0);
    let mut apart = 0.0f32;
    while apart < 150.0 && hunt.field.time < 60.0 {
        assert_eq!(hunt.play(hunt.field.time - hunt.head_start + 1.0), None);
        let goes: Vec<Vec2> = (hunt.field.all[1..].iter())
            .filter_map(|one| match one.player.plan()? {
                Plan::Chase { by, .. } | Plan::Press { by, .. } => Some(*by),
                _ => None,
            })
            .collect();
        if let [a, b, c] = goes[..] {
            apart = apart.max(a.distance(b).min(b.distance(c)).min(c.distance(a)));
        }
    }
    println!("{apart:.0} m apart after {:.0} s", hunt.field.time);
    assert!(apart > 150.0, "they all go the same way");
}

/// One that flees is boxed in, one ahead of it and one behind, until it stands for long enough.
#[test]
fn a_fleeing_car_is_boxed_in() {
    let mut hunt = fleeing(FAST, 6.0);
    let (mut over, mut boxed) = (None, false);
    while over.is_none() && hunt.field.time < 200.0 {
        over = hunt.play(hunt.field.time - hunt.head_start + 1.0);
        let at = |station| {
            (hunt.field.all[1..].iter()).any(|one| {
                matches!(one.player.plan(), Some(Plan::Press { station: s, .. }) if *s == station)
            })
        };
        boxed |= at(Station::Front) && at(Station::Rear);
    }
    println!("{over:?}, {}", hunt.summary());
    assert!(over.is_some(), "it got away");
    assert!(boxed);
}

/// How often the hunters were stuck, called the helicopter, lost their engine and touched things.
fn counts(field: &Field) -> [u32; 4] {
    let sum = |of: fn(&One) -> u32| field.all[1..].iter().map(of).sum();
    [
        sum(|one| one.player.roam.stuck),
        sum(|one| one.rescues),
        sum(|one| one.cuts),
        sum(|one| one.touches),
    ]
}
