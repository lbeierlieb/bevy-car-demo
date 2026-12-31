//! Stopping a car, measured ("Stop them"): many short scenes of one or more hunters near one that drives, on roads of
//! all kinds. How often and how soon it's slow enough to be caught, how long it's held, how it gets
//! out and what it costs the hunters.

use super::super::super::hunt::tests::{Hunt, marker};
use super::super::super::hunt::{Station, between};
use super::super::super::hunted::tests::rival;
use super::super::super::roam::tests::in_parallel;
use super::attack::{BEGINS, Dodges, STANDS, dodging, run_up};
use super::*;
use crate::events::hunt::{CAUGHT_SPEED, CAUGHT_TIME};
use crate::maths;

/// Where it happens.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Where {
    /// A road of a width between these (m), in the country.
    Road(f32, f32),
    /// Houses close by on both sides.
    Village,
    /// Something along the road's edge on one side at least.
    Walls,
    /// A road with nothing beside it but grass and fields.
    Open,
}

/// A place's name, what it's like and how fast they go there (m/s).
const PLACES: [(&str, Where, f32); 6] = [
    ("narrow", Where::Road(3.5, 5.0), 14.0),
    ("wide", Where::Road(6.0, 12.0), 20.0),
    ("fast", Where::Road(6.0, 12.0), 30.0),
    ("village", Where::Village, 12.0),
    ("walls", Where::Walls, 15.0),
    ("open", Where::Open, 18.0),
];
const HUNTERS: [usize; 4] = [1, 2, 3, 5];

/// What the one that's to be stopped does about it: all pick their way and brake and swerve as they're come up
/// to (`rival`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    Drives,
    /// Steers out of their way late.
    Dodges,
    /// That, and pushes its way out, forwards and back, wherever there's the most room.
    Pushes,
}

const DOES: [Does; 3] = [Does::Drives, Does::Dodges, Does::Pushes];

/// How long a scene lasts (s).
const LASTS: f32 = 30.0;
/// Held at least for so long (s) it was stopped.
const HELD: f32 = 2.0;
/// A hunter within this (m, between them) has a part in it.
const BY: f32 = 6.0;

/// How it came out of being slow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Out {
    /// It was slow with nobody by it.
    Alone,
    /// Nobody was by it any more.
    LetGo,
    /// Past those by it, all of them with their engine off.
    Dead,
    Forwards,
    Back,
}

const OUTS: [Out; 5] = [Out::Alone, Out::LetGo, Out::Dead, Out::Forwards, Out::Back];

#[derive(Clone, Debug, Default)]
struct Went {
    /// A hunter was within a metre so soon (s).
    reached: Option<f32>,
    /// It was slow for `HELD` with a hunter by it so soon, and by the game's rule (s).
    stopped: Option<f32>,
    caught: Option<f32>,
    /// The longest it was slow with one by it, and in all (s).
    longest: f32,
    slow: f32,
    outs: Vec<Out>,
    /// How far it came (m), how fast on average until the end (m/s).
    came: f32,
    lasted: f32,
    /// Engines cut: the hunters', its own; hunters' touches with what stands there and leaving the road.
    cuts: u32,
    own_cuts: u32,
    touches: u32,
    /// How fast it was a moment before it lost the most speed at a touch, and how much that was (m/s).
    knocked: f32,
    /// How far the nearest hunter is at the end (m).
    far: f32,
    cost: Vec<f32>,
}

/// On the road, `s` metres along from the beginning of `leg` (on straight ahead, or back): where, the way it goes there,
/// and the leg.
pub fn along(net: &Net, mut leg: Leg, mut s: f32) -> (Vec2, Vec2, Leg) {
    let length = |leg: Leg| net.graph.stretches[leg.stretch as usize].length();
    for _ in 0..40 {
        if s > length(leg) {
            let Some(next) = net.straight_on(leg) else {
                break;
            };
            s -= length(leg);
            leg = next;
        } else if s < 0.0 {
            let Some(before) = net.straight_on(back(leg)) else {
                break;
            };
            leg = back(before);
            s += length(leg);
        }
    }
    let s = s.clamp(0.5, (length(leg) - 0.5).max(0.5));
    let on = OnRoad {
        stretch: leg.stretch,
        s: if leg.forward { s } else { length(leg) - s },
    };
    (net.point(on), net.way(leg, on.s), leg)
}

/// Where on such a place it drives, and its leg.
fn spot(net: &Net, kind: Where, dice: &mut Dice) -> (Leg, f32) {
    let near = |p: Vec2, reach: f32| net.terrain.obstacles.near(p, reach).count();
    let on = place(net, dice, |on, road| {
        let leg = Leg {
            stretch: on.stretch,
            forward: true,
        };
        let points =
            |from: i32, to: i32| (from..=to).map(move |i| along(net, leg, on.s + 10.0 * i as f32));
        if !road.for_cars() || net.wrong_way(back(leg)) || road.bridge {
            return false;
        }
        // (The first hundred metres nearly straight.)
        let way = along(net, leg, on.s).1;
        if !points(-4, 8).all(|(_, other, _)| other.dot(way) > 0.85) {
            return false;
        }
        match kind {
            Where::Road(from, to) => {
                (from..to).contains(&road.width) && points(0, 8).all(|(p, ..)| near(p, 14.0) < 6)
            }
            Where::Village => {
                road.width < 8.0 && points(0, 8).filter(|(p, ..)| near(*p, 14.0) >= 5).count() >= 7
            }
            Where::Walls => {
                let edge = road.width / 2.0 + 1.5;
                let beside = |side: f32| {
                    (points(1, 8))
                        .filter(|(p, way, _)| near(*p + way.perp() * side * edge, 0.5) > 0)
                        .count()
                };
                road.width < 8.0 && (beside(1.0) >= 6 || beside(-1.0) >= 6)
            }
            Where::Open => {
                road.width < 8.0
                    && points(0, 8).all(|(p, way, _)| {
                        near(p, 16.0) == 0
                            && [-12.0, -7.0, 7.0, 12.0].into_iter().all(|off| {
                                let q = p + way.perp() * off;
                                let ground = net.terrain.ground(q.x, q.y, f32::INFINITY);
                                let road = net.terrain.ground(p.x, p.y, f32::INFINITY);
                                drivable(ground.surface)
                                    && (ground.height - road.height).abs() < 1.5
                            })
                    })
            }
        }
    });
    let forward = dice.below(2) == 0;
    let leg = Leg {
        stretch: on.stretch,
        forward,
    };
    let length = net.graph.stretches[on.stretch as usize].length();
    (leg, if forward { on.s } else { length - on.s })
}

/// Where the hunters are: so far ahead of it along the road (m), coming at it or going its way.
fn hunters(count: usize, k: u64) -> Vec<(f32, bool)> {
    let mut all = vec![(-16.0, false), (-36.0, false), (130.0, true)];
    if k % 2 == 1 {
        all.swap(1, 2);
    }
    all.extend([(-56.0, false), (170.0, true)]);
    all.truncate(count);
    all
}

/// Out of a box by itself, else as `drives` says.
pub fn pushing(mind: Shared, mut drives: Driven) -> Driven {
    let (_, net) = gerach();
    let mut player = Player::new(0, mind.clone(), 0.95);
    player.roam = roam::Driver::new(net, Desk::here(), 0.95);
    Box::new(move |car: &mut Car, sense: &Sense| {
        player.step += 1;
        player.others.clear();
        let at = car.body.position.xz();
        player.others.extend(
            (mind.lock().unwrap().seen.iter())
                .filter(|seen| seen.chases && seen.car.at.distance(at) < SEE)
                .map(|seen| seen.car),
        );
        let mut input = drives(car, sense);
        if !sense.taken {
            player.break_out(car, &Desk::here(), &mut input);
        }
        input
    })
}

/// Plays the scene `k` of a kind.
fn scene(kind: (usize, usize, Does), k: u64) -> Went {
    // (Where an engine is blown by the run-up on the spot, elsewhere.)
    (0..)
        .find_map(|again| play(kind, k + 1000 * again))
        .unwrap()
}

/// The scene `k` of a kind as it begins, if every engine runs.
fn set_up((place, count, does): (usize, usize, Does), k: u64) -> Option<Field> {
    let (_, net) = gerach();
    let (_, kind, speed) = PLACES[place];
    let mut dice = Dice(k * 104_729 + 31 * place as u64 + 5);
    let mine = ["vireo.2-0", "vireo.2-0", "merrow.r80", "shrike.3-7-tt"][k as usize % 4];
    let theirs = ["vireo.2-0", "shrike.3-7-tt", "vireo.2-0", "bothy.2-4-awd"][k as usize % 4];
    let begins = loop {
        let (leg, s) = spot(&net, kind, &mut dice);
        let all = [(0.0, false)].into_iter().chain(hunters(count, k));
        let begins: Vec<(Vec2, Vec2)> = (all)
            .map(|(on, comes)| {
                let (at, way, _) = along(&net, leg, s + on);
                let way = if comes { -way } else { way };
                // (Those that meet at speed keep to their right.)
                let right = Vec2::new(-way.y, way.x) * if comes { 1.0 } else { 0.0 };
                (at + right, way)
            })
            .collect();
        // (Clear of what stands there; and the road may end before the last of them.)
        let room = |&(at, way): &(Vec2, Vec2)| {
            let height = net.terrain.ground(at.x, at.y, f32::INFINITY).height;
            let shape = Shape {
                half: Vec2::new(2.6, 1.2),
                ..Shape::of(&CarSetup::named(mine), 0.0)
            };
            !touches(&net, &shape, (at - way * shape.ahead, way), height + 0.5)
        };
        let apart = |i: usize| (0..i).all(|j| begins[i].0.distance(begins[j].0) > 9.0);
        if (0..begins.len()).all(apart) && begins.iter().all(room) {
            break begins;
        }
    };
    let mut trims = vec![mine];
    trims.resize(1 + count, theirs);
    let mut hunt = Hunt::new(&trims, marker(), false, 0.0, k);
    let field = &mut hunt.field;
    for (i, &(at, way)) in begins.iter().enumerate() {
        field.puts(i, (at, maths::atan2(-way.x, -way.y)));
        field.all[i].car.hold = STANDS;
    }
    let speeds: Vec<f32> = (0..=count)
        .map(|i| if i == 0 { speed } else { speed + 2.0 })
        .collect();
    let mind = field.mind.clone();
    let mut driven = rival::hunted(mind.clone(), 0, (k, 0.0));
    if does != Does::Drives {
        driven = dodging(mind.clone(), Dodges::Away, BEGINS, driven);
    }
    if does == Does::Pushes {
        driven = pushing(mind, driven);
    }
    field.all[0].driven = Some(driven);
    run_up(field, &speeds).then_some(hunt.field)
}

fn play(kind: (usize, usize, Does), k: u64) -> Option<Went> {
    let mut field = set_up(kind, k)?;
    let field = &mut field;
    let speed = PLACES[kind.0].2;
    let mut went = Went::default();
    let trace: Option<u64> = std::env::var("STOP_TRACE").ok().map(|v| v.parse().unwrap());
    let thought = field.thought.len();
    // For how long it's been slow with one by it, by the rule, and one within `BY` last (s).
    let (mut held, mut slow) = (0.0, 0.0);
    let mut speeds = [speed; 24];
    let mut touched = -10.0;
    let mut leaves: Option<f32> = None;
    while field.time < BEGINS + LASTS && went.caught.is_none() {
        let touches = field.step();
        let on = field.time - BEGINS;
        let one = &field.all[0];
        let me = Other::of(&one.car.body, &one.car.setup.hull);
        let by: Vec<(f32, bool)> = (field.all[1..].iter())
            .map(|other| {
                let shape = Shape::of(&other.car.setup, 0.0);
                let gap = between(&Pose::of(&other.car), &shape, &me);
                (gap, other.car.drivetrain.running)
            })
            .collect();
        let gap = by.iter().map(|by| by.0).fold(f32::INFINITY, f32::min);
        let now = me.velocity.length();
        went.far = gap;
        went.lasted = on;
        went.came += now * STEP;
        if gap < 1.0 {
            went.reached.get_or_insert(on);
        }
        if touches.iter().any(|&(i, _)| i == 0) {
            touched = on;
        }
        let slot = (field.steps % 24) as usize;
        if on - touched < 0.2 {
            went.knocked = went.knocked.max(speeds[slot] - now);
        }
        speeds[slot] = now;
        if now < CAUGHT_SPEED {
            slow += STEP;
            went.slow += STEP;
            held += STEP;
            went.longest = went.longest.max(held);
            leaves = None;
            if held > HELD && gap < BY {
                went.stopped.get_or_insert(on);
            }
            if slow >= CAUGHT_TIME as f32 {
                went.caught = Some(on);
            }
        } else {
            slow = 0.0;
            // (How it's out shows once it moves.)
            if held > 0.0 {
                if held > 1.0 && now > 4.0 {
                    let beside: Vec<&(f32, bool)> = by.iter().filter(|by| by.0 < BY).collect();
                    let out = match () {
                        _ if beside.is_empty() && gap > 25.0 => Out::Alone,
                        _ if beside.is_empty() => Out::LetGo,
                        _ if beside.iter().all(|by| !by.1) => Out::Dead,
                        _ if me.velocity.dot(me.forward) < 0.0 => Out::Back,
                        _ => Out::Forwards,
                    };
                    went.outs.push(out);
                    held = 0.0;
                }
                let left = *leaves.get_or_insert(on);
                if held <= 1.0 || on - left > 2.0 {
                    held = 0.0;
                }
            }
        }
        if let Some(every) = trace
            && field.steps.is_multiple_of(every)
        {
            let to = |p: Vec2| {
                let to = p - me.at;
                (to.dot(me.forward), to.perp_dot(me.forward))
            };
            print!(
                "  {on:.1} v {:.1} {}{}",
                one.car.forward_speed(),
                if held > 0.0 { "SLOW " } else { "" },
                one.car.controls.steer
            );
            for (i, other) in field.all[1..].iter().enumerate() {
                let (x, y) = to(other.car.body.position.xz());
                print!(
                    " | {} {}{} ({x:.0}, {y:.1}) gap {:.1} v {:.1} gas {:.1} brake {:.1} steer {:.1} g{}{}",
                    match other.player.plan() {
                        Some(Plan::Press { station, .. }) => format!("{station:?}"),
                        Some(Plan::Chase { .. }) => "after".into(),
                        _ => "?".into(),
                    },
                    if other.player.ramming { "RAM" } else { "" },
                    if other.player.roam.moves() {
                        " moves"
                    } else {
                        ""
                    },
                    by[i].0,
                    other.car.forward_speed(),
                    other.car.controls.throttle,
                    other.car.controls.brake,
                    other.car.controls.steer,
                    other.car.drivetrain.selected_gear(),
                    if other.car.drivetrain.running {
                        ""
                    } else {
                        " OFF"
                    },
                );
            }
            println!();
        }
    }
    went.own_cuts = field.all[0].cuts;
    went.cuts = field.all[1..].iter().map(|one| one.cuts).sum();
    went.touches = field.all[1..].iter().map(|one| one.touches).sum();
    let cost = |time: &Duration| time.as_secs_f32() * 1e6;
    went.cost = field.thought[thought..].iter().map(cost).collect();
    Some(went)
}

/// How often, how soon and for how long hunters near a car stop it, how it gets out, and what that costs them.
/// (`STOP_PLACES=n` of each, `STOP_PLACE=k`, `STOP_WHERE` and `STOP_DOES` parts of their names,
/// `STOP_CARS` how many hunters; `STOP_LINES=1` a line each, `STOP_TRACE=steps` what all do so often;
/// `TAG_TRAFFIC=30` with traffic.)
#[test]
#[ignore = "measures: many minutes"]
fn measure_stopping() {
    let var = |name: &str| std::env::var(name).ok();
    let places: u64 = var("STOP_PLACES").map_or(12, |v| v.parse().unwrap());
    let only: Option<u64> = var("STOP_PLACE").map(|v| v.parse().unwrap());
    let cars: Option<usize> = var("STOP_CARS").map(|v| v.parse().unwrap());
    let (which, how) = (var("STOP_WHERE"), var("STOP_DOES"));
    let mut jobs: Vec<((usize, usize, Does), u64)> = Vec::new();
    for (p, (name, ..)) in PLACES.iter().enumerate() {
        for count in HUNTERS {
            for does in DOES {
                let left_out = which.as_ref().is_some_and(|which| !name.contains(which))
                    || how
                        .as_ref()
                        .is_some_and(|how| !format!("{does:?}").contains(how))
                    || cars.is_some_and(|cars| cars != count);
                if !left_out {
                    let these = (0..places).filter(|k| only.is_none_or(|only| only == *k));
                    jobs.extend(these.map(|k| ((p, count, does), k)));
                }
            }
        }
    }
    let done = in_parallel(&jobs, |&(kind, k)| scene(kind, k));
    if var("STOP_LINES").is_some() {
        for (((p, count, does), k), went) in jobs.iter().zip(&done) {
            println!(
                "  {} {count} {does:?} {k}: reached {:.1?} stopped {:.1?} caught {:.1?} longest {:.1} slow {:.1} came {:.0} in {:.1} \
                 knocked {:.1} cuts {} own {} touches {} far {:.0} outs {:?}",
                PLACES[*p].0,
                went.reached,
                went.stopped,
                went.caught,
                went.longest,
                went.slow,
                went.came,
                went.lasted,
                went.knocked,
                went.cuts,
                went.own_cuts,
                went.touches,
                went.far,
                went.outs,
            );
        }
    }
    let line = |what: String, keep: &dyn Fn(usize, usize, Does) -> bool| {
        let these: Vec<&Went> = (jobs.iter().zip(&done))
            .filter(|(((p, count, does), _), _)| keep(*p, *count, *does))
            .map(|(_, went)| went)
            .collect();
        if these.is_empty() {
            return;
        }
        let many = these.len() as f32;
        let share = |of: &dyn Fn(&Went) -> bool| {
            100.0 * these.iter().filter(|went| of(went)).count() as f32 / many
        };
        let mean =
            |of: &dyn Fn(&Went) -> f32| these.iter().map(|went| of(went)).sum::<f32>() / many;
        let median = |of: &dyn Fn(&Went) -> Option<f32>| {
            let mut all: Vec<f32> = these.iter().filter_map(|went| of(went)).collect();
            all.sort_by(f32::total_cmp);
            all.get(all.len() / 2).copied().unwrap_or(f32::NAN)
        };
        let outs = OUTS.map(|out| {
            let count = |went: &Went| went.outs.iter().filter(|&&o| o == out).count() as u32;
            these.iter().map(|went| count(went)).sum::<u32>()
        });
        println!(
            "{what:<16} {:3}: reached {:3.0} %, stopped {:3.0} % (median {:.1} s), caught {:3.0} % ({:.1} s), longest hold {:.1} s, \
             {:.1} m/s, cuts {:.2} (own {:.2}), touches {:.2}, away {:3.0} %, outs {outs:?}",
            these.len(),
            share(&|went| went.reached.is_some()),
            share(&|went| went.stopped.is_some()),
            median(&|went| went.stopped),
            share(&|went| went.caught.is_some()),
            median(&|went| went.caught),
            mean(&|went| went.longest),
            mean(&|went| went.came / went.lasted),
            mean(&|went| went.cuts as f32),
            mean(&|went| went.own_cuts as f32),
            mean(&|went| went.touches as f32),
            share(&|went| went.caught.is_none() && went.far > 60.0),
        );
    };
    println!("outs: {OUTS:?}");
    for (p, (name, ..)) in PLACES.iter().enumerate() {
        for count in HUNTERS {
            line(format!("{name} {count}"), &|q, c, _| (q, c) == (p, count));
        }
    }
    for (p, (name, ..)) in PLACES.iter().enumerate() {
        line(format!("== {name}"), &|q, _, _| q == p);
    }
    for does in DOES {
        for count in HUNTERS {
            line(format!("== {does:?} {count}"), &|_, c, d| {
                (c, d) == (count, does)
            });
        }
    }
    for count in HUNTERS {
        line(format!("== {count}"), &|_, c, _| c == count);
    }
    line("== all".into(), &|_, _, _| true);
    let mut cost: Vec<f32> = done.iter().flat_map(|went| went.cost.clone()).collect();
    cost.sort_by(f32::total_cmp);
    let at = |share: f32| cost[((cost.len() - 1) as f32 * share) as usize];
    println!(
        "a step's thinking (µs, the desk's in it): mean {:.0}, median {:.0}, 90 % {:.0}, 99 % {:.0}",
        cost.iter().sum::<f32>() / cost.len() as f32,
        at(0.5),
        at(0.9),
        at(0.99)
    );
}

/// Three of them hold one that pushes its way out till it's caught, on most roads.
#[test]
fn three_hold_one_that_pushes_its_way_out() {
    let jobs: Vec<(usize, u64)> = (0..2).flat_map(|p| (0..5).map(move |k| (p, k))).collect();
    let went = in_parallel(&jobs, |&(p, k)| scene((p, 3, Does::Pushes), k));
    let caught = went.iter().filter(|went| went.caught.is_some()).count();
    assert!(caught >= 6, "{caught} of 10: {went:?}");
}

/// Alone it holds back from the hard hit that'd cost it its engine; with others near one hits hard, and only
/// one at a time.
#[test]
fn only_with_others_near_one_hits_hard() {
    let hits = |count: usize| {
        let jobs: Vec<u64> = (0..4).collect();
        let done = in_parallel(&jobs, |&k| {
            let (mut most, mut field) = (0, set_up((1, count, Does::Drives), k).unwrap());
            while field.time < BEGINS + 8.0 {
                field.step();
                let at_it = |one: &One| {
                    let hits = Station::Hits;
                    matches!(one.player.plan(), Some(Plan::Press { station, .. }) if *station == hits)
                };
                most = most.max(field.all[1..].iter().filter(|one| at_it(one)).count());
            }
            (most, field.all[1..].iter().map(|one| one.cuts).sum::<u32>())
        });
        println!("{count}: {done:?}");
        done
    };
    let alone = hits(1);
    assert!(
        alone.iter().all(|&(most, cuts)| most == 0 && cuts == 0),
        "{alone:?}"
    );
    let three = hits(3);
    assert!(
        three.iter().filter(|(most, _)| *most > 0).count() >= 3,
        "{three:?}"
    );
}
