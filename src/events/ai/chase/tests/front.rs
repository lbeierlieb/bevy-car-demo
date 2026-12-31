//! Hunters coming at a car from the front, measured in short scenes: one, and two at once.

use super::super::super::hunt::between;
use super::super::super::hunt::tests::{Hunt, marker};
use super::super::super::roam::tests::in_parallel;
use super::attack::{BEGINS, Dodges, STANDS, dodger, run_up};
use super::stop::along;
use super::*;
use crate::events::hunt::{CAUGHT_SPEED, CAUGHT_TIME};
use crate::maths;

/// How the hunters come: how far off each is and how far to the road's side (m).
#[derive(Clone, Copy, Debug, PartialEq)]
enum From {
    One,
    /// Two beside each other.
    Two,
}

impl From {
    fn hunters(self) -> &'static [(f32, f32)] {
        match self {
            From::One => &[(330.0, 1.0)],
            From::Two => &[(230.0, 1.6), (232.0, -1.6)],
        }
    }
}

const CASES: [(From, bool); 4] = [
    (From::One, false),
    (From::One, true),
    (From::Two, false),
    (From::Two, true),
];
const DODGES: [Dodges; 3] = [Dodges::Not, Dodges::Away, Dodges::Late];
/// How fast they go (m/s).
const SPEEDS: [f32; 3] = [14.0, 20.0, 28.0];
/// A scene lasts so long (s); this near one is at it (m, between them).
const LASTS: f32 = 40.0;
const AT_IT: f32 = 6.0;

#[derive(Debug, Default)]
struct Went {
    /// When they first met (s): the nearest hunter from in front of it to behind it; touched; caught.
    met: Option<f32>,
    touched: Option<f32>,
    caught: Option<f32>,
    /// Touched by the second only, the first having missed.
    by_second: bool,
    /// How far behind it the nearest was 5 and 15 s after they met (m).
    behind: [Option<f32>; 2],
    /// For how long one was at it (s), and it was slow with one there.
    at_it: f32,
    slow: f32,
    /// How far apart the two were along its way as the first was all but there (m).
    apart: Option<(f32, f32)>,
    cuts: u32,
    /// How wide the road is there (m), how fast it drove as it met them (m/s).
    wide: f32,
    fast: f32,
}

fn scene(from: From, tag: bool, dodges: Dodges, k: u64) -> Went {
    (0..)
        .find_map(|again| play((from, tag, dodges), k + 1000 * again))
        .unwrap()
}

fn play((from, tag, dodges): (From, bool, Dodges), k: u64) -> Option<Went> {
    let (_, net) = gerach();
    let mut dice = Dice(k * 7919 + 77);
    let speed = SPEEDS[k as usize % 3];
    let hunters = from.hunters();
    // A road that goes on for as long as they need, wide enough to pass.
    let far = hunters[0].0 as usize / 10 + 2;
    let on = place(&net, &mut dice, |on, road| {
        let leg = Leg {
            stretch: on.stretch,
            forward: true,
        };
        let ways = |leg: Leg| {
            (0..far)
                .map(move |i| i as f32 * 10.0)
                .map(move |ahead| (leg, ahead))
        };
        road.for_cars()
            && road.width > 5.8
            && !net.wrong_way(back(leg))
            && ways(leg).all(|(leg, ahead)| {
                let (at, way, there) = along(&net, leg, on.s + ahead);
                let (_, on_from_there, _) = along(&net, leg, on.s + ahead + 20.0);
                let wide = net.nearest(at).is_some_and(|b| b.width > 5.5);
                wide && way.dot(on_from_there) > 0.9 && !net.wrong_way(back(there))
            })
    });
    let (leg, s) = (
        Leg {
            stretch: on.stretch,
            forward: true,
        },
        on.s,
    );
    let mut route = vec![leg];
    let mut long = 0.0;
    while long < 2500.0
        && let Some(next) = net.straight_on(*route.last().unwrap())
        && !route.contains(&next)
    {
        long += net.graph.stretches[next.stretch as usize].length();
        route.push(next);
    }
    let trims = [
        ["vireo.2-0", "vireo.2-0"],
        ["merrow.r80", "vireo.2-0"],
        ["vireo.2-0", "shrike.3-7-tt"],
    ][(k / 3) as usize % 3];
    let mut names = vec![trims[0]];
    names.resize(1 + hunters.len(), trims[1]);
    let mut hunt = Hunt::new(&names, marker(), tag, 0.0, k);
    let field = &mut hunt.field;
    let begins = [(0.0, 0.0)].iter().chain(hunters);
    for (i, &(ahead, aside)) in begins.enumerate() {
        let (at, way, _) = along(&net, leg, s + ahead);
        let way = if i == 0 { way } else { -way };
        let right = Vec2::new(-way.y, way.x);
        let aside = if i == 0 { 1.0 } else { aside };
        field.puts(i, (at + right * aside, maths::atan2(-way.x, -way.y)));
        field.all[i].car.hold = STANDS;
    }
    let mind = field.mind.clone();
    field.all[0].driven = Some(dodger(mind, dodges, route));
    if !run_up(field, &vec![speed; 1 + hunters.len()]) {
        return None;
    }
    let mut went = Went::default();
    let mut still = 0.0;
    let trace: Option<u64> = std::env::var("FRONT_TRACE")
        .ok()
        .map(|v| v.parse().unwrap());
    let mut passed = vec![false; hunters.len()];
    while field.time < BEGINS + LASTS && went.caught.is_none() {
        let touches = field.step();
        let on = field.time - BEGINS;
        let one = &field.all[0];
        let me = Other::of(&one.car.body, &one.car.setup.hull);
        let way = me.velocity.normalize_or(me.forward);
        let place = |i: usize| {
            let to = field.all[i].car.body.position.xz() - me.at;
            (to.dot(way), to.perp_dot(way))
        };
        let gap = (field.all[1..].iter())
            .map(|other| {
                between(
                    &Pose::of(&other.car),
                    &Shape::of(&other.car.setup, 0.0),
                    &me,
                )
            })
            .fold(f32::INFINITY, f32::min);
        if hunters.len() == 2 && went.apart.is_none() {
            let (a, b) = (place(1), place(2));
            if a.0.min(b.0) < 25.0 {
                went.apart = Some(((a.0 - b.0).abs(), (a.1 - b.1).abs()));
            }
        }
        for i in 0..hunters.len() {
            let (x, _) = place(i + 1);
            let near = field.all[i + 1].car.body.position.xz().distance(me.at) < 30.0;
            if !passed[i] && near && x < 0.0 {
                passed[i] = true;
                if went.met.is_none() {
                    went.met = Some(on);
                    went.fast = me.velocity.length();
                    went.wide = net.nearest(me.at).map_or(0.0, |b| b.width);
                }
            }
        }
        if let Some(&(_, by)) = touches.iter().find(|touch| touch.0 == 0)
            && went.touched.is_none()
        {
            went.touched = Some(on);
            went.by_second = hunters.len() == 2 && passed[2 - by];
        }
        if let Some(met) = went.met {
            for (k, after) in [5.0, 15.0].into_iter().enumerate() {
                if on >= met + after {
                    went.behind[k].get_or_insert(gap);
                }
            }
        }
        if gap < AT_IT {
            went.at_it += STEP;
        }
        let slow = me.velocity.length() < CAUGHT_SPEED;
        if slow && gap < AT_IT {
            went.slow += STEP;
        }
        still = if slow { still + STEP } else { 0.0 };
        if tag && went.touched.is_some() || still >= CAUGHT_TIME as f32 {
            went.caught = Some(on);
        }
        if let Some(every) = trace
            && field.steps.is_multiple_of(every)
        {
            print!("  {on:.1} v {:.1}", me.velocity.length());
            for (i, other) in field.all.iter().enumerate().skip(1) {
                let (x, y) = place(i);
                print!(
                    " | ({x:.0}, {y:.1}) v {:.1}{} {}{}",
                    other.car.forward_speed(),
                    if other.player.ramming { " RAM" } else { "" },
                    other
                        .player
                        .roam
                        .does()
                        .chars()
                        .take(28)
                        .collect::<String>(),
                    match other.player.plan() {
                        Some(Plan::Press { station, by, .. }) =>
                            format!(" {station:?} {:.0} m", by.distance(me.at)),
                        Some(Plan::Chase { by, .. }) =>
                            format!(" after {:.0} m", by.distance(me.at)),
                        _ => String::new(),
                    }
                );
            }
            println!();
        }
    }
    went.cuts = field.all[1..].iter().map(|one| one.cuts).sum();
    Some(went)
}

/// How hunters from the front do: how often it's touched or stopped, and how far behind it they are once it's past them.
/// (`FRONT_PLACES=n` of each, `FRONT_PLACE=k`, `FRONT_TRACE=steps` what they do, `FRONT_LINES=1`.)
#[test]
#[ignore = "measures: minutes"]
fn measure_from_the_front() {
    let var = |name: &str| std::env::var(name).ok();
    let places: u64 = var("FRONT_PLACES").map_or(24, |v| v.parse().unwrap());
    let only: Option<u64> = var("FRONT_PLACE").map(|v| v.parse().unwrap());
    let mut jobs = Vec::new();
    for (from, tag) in CASES {
        if var("FRONT_FROM").is_some_and(|only| only != format!("{from:?} {tag}")) {
            continue;
        }
        for dodges in DODGES {
            if var("FRONT_DODGE").is_some_and(|only| only != format!("{dodges:?}")) {
                continue;
            }
            let these = (0..places).filter(|k| only.is_none_or(|only| only == *k));
            jobs.extend(these.map(|k| (from, tag, dodges, k)));
        }
    }
    let done = in_parallel(&jobs, |&(from, tag, dodges, k)| scene(from, tag, dodges, k));
    if var("FRONT_LINES").is_some() {
        for (job, went) in jobs.iter().zip(&done) {
            println!("  {job:?}: {went:.1?}");
        }
    }
    for (from, tag) in CASES {
        for dodges in DODGES.map(Some).into_iter().chain([None]) {
            let these: Vec<&Went> = (jobs.iter().zip(&done))
                .filter(|(job, _)| {
                    (job.0, job.1) == (from, tag) && dodges.is_none_or(|d| d == job.2)
                })
                .map(|(_, went)| went)
                .collect();
            if these.is_empty() {
                continue;
            }
            let share = |of: &dyn Fn(&Went) -> bool| {
                100 * these.iter().filter(|went| of(went)).count() / these.len()
            };
            let median = |of: &dyn Fn(&Went) -> Option<f32>| {
                let mut all: Vec<f32> = these.iter().filter_map(|went| of(went)).collect();
                all.sort_by(f32::total_cmp);
                all.get(all.len() / 2).copied().unwrap_or(f32::NAN)
            };
            let mean = |of: &dyn Fn(&Went) -> f32| {
                these.iter().map(|went| of(went)).sum::<f32>() / these.len() as f32
            };
            println!(
                "{} {from:?} {}: {}, touched {} % (by the second {}), caught {} %, met after {:.0} s, then {:.0} and {:.0} m behind, at it for \
                 {:.1} s, slow {:.1} s, apart {:.0} m along and {:.1} m across, cuts {:.2}",
                if tag { "tag" } else { "stop" },
                dodges.map_or("all".into(), |d| format!("{d:?}")),
                these.len(),
                share(&|w| w.touched.is_some()),
                share(&|w| w.by_second),
                share(&|w| w.caught.is_some()),
                median(&|w| w.met),
                median(&|w| w.behind[0]),
                median(&|w| w.behind[1]),
                mean(&|w| w.at_it),
                mean(&|w| w.slow),
                median(&|w| w.apart.map(|a| a.0)),
                median(&|w| w.apart.map(|a| a.1)),
                mean(&|w| w.cuts as f32),
            );
        }
    }
}

/// Two that come at it beside each other come one behind the other in the end, on different sides, and hardly one gets
/// by them.
#[test]
fn two_from_the_front_come_one_behind_the_other() {
    let jobs: Vec<u64> = (0..9).collect();
    let went = in_parallel(&jobs, |&k| scene(From::Two, false, Dodges::Away, k));
    let met: Vec<(f32, f32)> = went.iter().filter_map(|went| went.apart).collect();
    println!("{met:.1?}");
    let one_by_one = met.iter().filter(|apart| apart.0 > 10.0).count();
    assert!(
        met.len() >= 3 && 3 * one_by_one >= 2 * met.len(),
        "{met:.1?}"
    );
}
