//! The last metres, measured: many short scenes of one chaser near the car it's after, which drives on
//! along its road or dodges as people do, late. (Whole hunts say little of it: a few attacks each,
//! by chance.)

use super::super::super::hunt::between;
use super::super::super::hunt::tests::{Hunt, lots, marker};
use super::super::super::hunted::tests::rival;
use super::super::super::roam::Driver;
use super::super::super::roam::tests::in_parallel;
use super::*;
use crate::maths;

/// How a chaser comes at the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Comes {
    /// So far behind it (m, between them), so much faster (m/s).
    Behind(f32, f32),
    Beside,
    /// On a road so wide (m, from and to), so far apart (m), both so fast (m/s).
    HeadOn(f32, f32, f32, f32),
    /// Out of another road, at a junction it comes to.
    Crossing,
    /// So far behind it, so much faster, a junction with other ways on ahead (`Behind`).
    Junction(f32, f32),
    /// On a parking lot.
    Lot,
}

pub const SCENES: [(&str, Comes); 8] = [
    ("close behind", Comes::Behind(6.0, 2.0)),
    ("behind", Comes::Behind(20.0, 6.0)),
    ("beside", Comes::Beside),
    ("head-on, narrow", Comes::HeadOn(3.5, 5.6, 100.0, 15.0)),
    ("head-on, wide", Comes::HeadOn(6.0, 12.0, 120.0, 20.0)),
    ("head-on, fast", Comes::HeadOn(5.6, 12.0, 180.0, 30.0)),
    ("crossing", Comes::Crossing),
    ("lot", Comes::Lot),
];

/// What the other does about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dodges {
    /// Nothing: it drives on along its road.
    Not,
    /// Swerves to its left or its right as it's about to be touched, and straight again.
    Left,
    Right,
    Brakes,
    /// Turns round.
    Round,
    /// Out of the way the chaser comes, to whichever side that is, only as hard as it takes to pass it
    /// with some room, watching it all the while: what a person does.
    Away,
    /// The same all at once, as late as it can.
    Late,
    /// To one side first, for all to see, then as late to the other.
    Feints,
    /// The test opponent (`rival`).
    Rival,
}

pub const DODGES: [Dodges; 9] = [
    Dodges::Not,
    Dodges::Left,
    Dodges::Right,
    Dodges::Brakes,
    Dodges::Round,
    Dodges::Away,
    Dodges::Late,
    Dodges::Feints,
    Dodges::Rival,
];

/// It dodges this long before it would be touched (s), or with the other this near (m); across for so long
/// (s) and as long straight again, and not again for so long (s).
const SOON: f32 = 1.0;
const CLOSE_BY: f32 = 3.0;
const FOR: f32 = 0.55;
const AGAIN: f32 = 0.7;
/// How hard it swerves at most (m/s²), out of the way with so much room (m) from so soon on (s).
const HARD: f32 = 7.0;
const ROOM: f32 = 1.4;
const SEES: f32 = 1.8;
const LATE: f32 = 0.7;
const FEINTS: f32 = 1.8;

/// A scene's cars are held for so long (s), till they have their ways, and run up through the gears on the
/// spot (s); then it lasts so long (s).
pub const STANDS: f32 = 1.0;
pub const BEGINS: f32 = STANDS + 5.0;
const LASTS: f32 = 12.0;
/// It has fallen behind so far off at the end (m).
const LEFT_BEHIND: f32 = 60.0;

/// The one the chaser's after, on its way along `route`, dodging.
pub fn dodger(mind: Shared, what: Dodges, route: Vec<Leg>) -> Driven {
    let (_, net) = gerach();
    let mut driver = Driver::new(net, Desk::here(), 0.95);
    if !route.is_empty() {
        driver.want(Some(Want::Along(route)));
    }
    let drives = Box::new(move |car: &mut Car, sense: &Sense| driver.drive(car, sense));
    dodging(mind, what, BEGINS, drives)
}

/// `drives`, but it dodges the chasers from `begins` (s) on.
pub fn dodging(mind: Shared, what: Dodges, begins: f32, mut drives: Driven) -> Driven {
    // Since when it dodges, to which side; when it last did.
    let mut dodge: Option<(f32, f32)> = None;
    let mut last = -10.0;
    let mut time = 0.0;
    Box::new(move |car: &mut Car, sense: &Sense| {
        time += STEP;
        let me = Other::of(&car.body, &car.setup.hull);
        let mut input = drives(car, sense);
        // (The one that would be there first.)
        let when = |there: &Other| {
            let to = there.at - me.at;
            let far = to.length().max(1e-3);
            let closing = -to.dot(there.velocity - me.velocity) / far;
            (far - 4.5).max(0.0) / closing.max(0.5)
        };
        let chaser = (mind.lock().unwrap().seen.iter())
            .filter(|seen| seen.chases)
            .map(|seen| seen.car)
            .min_by(|a, b| when(a).total_cmp(&when(b)));
        let Some(chaser) = chaser.filter(|_| time > begins && what != Dodges::Not) else {
            return input;
        };
        let left = Vec2::new(me.forward.y, -me.forward.x);
        let speed = car.forward_speed();
        let (to, towards) = (chaser.at - me.at, chaser.velocity - me.velocity);
        let far = to.length();
        let gap = (far - me.half_length - chaser.half_length).max(0.0);
        let closing = -to.dot(towards) / far.max(1e-3);
        let soon = match what {
            Dodges::Away => SEES,
            Dodges::Feints => FEINTS,
            Dodges::Late => LATE,
            _ => SOON,
        };
        let comes = gap < CLOSE_BY || closing > 1.0 && gap / closing < soon;
        if dodge.is_none() && comes && time - last > AGAIN {
            // (Where it'd pass it: to the other side.)
            let when = (-to.dot(towards) / towards.length_squared().max(1.0)).clamp(0.0, 1.5);
            let passes = (to + towards * when).dot(left);
            let side = match what {
                Dodges::Left => 1.0,
                Dodges::Right => -1.0,
                _ => -passes.signum(),
            };
            dodge = Some((time, side));
        }
        let Some((since, side)) = dodge else {
            return input;
        };
        let on = time - since;
        let steers = |hard: f32| {
            let wheelbase = car.setup.rear_z - car.setup.front_z;
            maths::atan(wheelbase * hard / (speed * speed).max(30.0)) / car.setup.max_steer
        };
        let lasts = match what {
            Dodges::Left | Dodges::Right => {
                // (Across, and straight again.)
                let way = if on < FOR { 1.0 } else { -1.0 };
                input.steer = steers(HARD) * side * way;
                input.throttle = 0.4;
                input.brake = 0.0;
                2.0 * FOR
            }
            Dodges::Feints if closing > 1.0 && gap / closing > LATE => {
                input.steer = steers(0.4 * HARD) * side;
                2.5
            }
            Dodges::Away | Dodges::Late | Dodges::Feints => {
                let side = if what == Dodges::Feints { -side } else { side };
                // (How far beside it they'd pass as both go now, and what's missing.)
                let when = (gap / closing.max(3.0)).max(0.15);
                let passes = -(to + towards * when).dot(left) * side;
                let wide = me.half_width
                    + chaser.half_width
                    + (chaser.half_length - chaser.half_width)
                        * chaser.forward.perp_dot(me.forward).abs();
                let hard = 2.0 * (wide + ROOM - passes) / (when * when);
                input.steer = steers(hard.clamp(-0.5 * HARD, HARD)) * side;
                let past = to.dot(towards) > 0.0;
                if past { 0.0 } else { 2.5 }
            }
            Dodges::Brakes => {
                (input.throttle, input.brake) = (0.0, 1.0);
                1.2
            }
            Dodges::Round => {
                if speed > 7.0 {
                    (input.throttle, input.brake) = (0.0, 1.0);
                } else {
                    (input.throttle, input.brake) = (0.5, 0.0);
                    input.steer = side;
                }
                3.0
            }
            Dodges::Not | Dodges::Rival => 0.0,
        };
        input.steer = input.steer.clamp(-1.0, 1.0);
        if on > lasts {
            dodge = None;
            last = time;
        }
        input
    })
}

/// Where a car begins, the way it goes and how fast (m/s).
pub type Begins = (Vec2, Vec2, f32);

/// The scene `k` of a kind: the other and the chaser, and the other's way.
pub fn set_up(net: &Net, comes: Comes, k: u64) -> (Begins, Begins, Vec<Leg>) {
    let mut dice = Dice(k * 7919 + 17);
    let graph = &net.graph;
    let length = |leg: Leg| graph.stretches[leg.stretch as usize].length();
    let at = |leg: Leg, s: f32| {
        let s = if leg.forward { s } else { length(leg) - s };
        let stretch = leg.stretch;
        (net.point(OnRoad { stretch, s }), net.way(leg, s))
    };
    // (On from there, straight on where it can.)
    let route = |leg: Leg| {
        let mut legs = vec![leg];
        while legs.len() < 12
            && let Some(next) = net.straight_on(*legs.last().unwrap())
            && !legs.iter().any(|leg| leg.stretch == next.stretch)
        {
            legs.push(next);
        }
        legs
    };
    let straight = |leg: Leg, from: f32, to: f32| {
        let first = at(leg, from).1;
        let count = ((to - from) / 5.0) as usize;
        (0..=count).all(|i| at(leg, from + i as f32 * 5.0).1.dot(first) > 0.93)
    };
    match comes {
        Comes::Behind(..) | Comes::Beside | Comes::HeadOn(..) => {
            let (behind, ahead, wide) = match comes {
                Comes::HeadOn(from, to, apart, _) => (5.0, apart + 25.0, from..to),
                Comes::Beside => (15.0, 60.0, 5.6..12.0),
                _ => (40.0, 60.0, [4.0..5.6, 5.6..12.0][k as usize % 2].clone()),
            };
            let on = place(net, &mut dice, |on, road| {
                let leg = Leg {
                    stretch: on.stretch,
                    forward: true,
                };
                road.for_cars()
                    && wide.contains(&road.width)
                    && on.s > behind
                    && on.s + ahead < length(leg)
                    && straight(leg, on.s - behind, on.s + ahead)
            });
            let leg = Leg {
                stretch: on.stretch,
                forward: true,
            };
            let speed = match comes {
                Comes::HeadOn(.., speed) => speed,
                _ if net.width(on) < 5.6 => 15.0,
                _ => 20.0,
            };
            let (p, way) = at(leg, on.s);
            let right = Vec2::new(-way.y, way.x);
            let chaser = match comes {
                Comes::Behind(gap, faster) => {
                    let (p, way) = at(leg, on.s - gap - 4.4);
                    (p, way, speed + faster)
                }
                Comes::Beside => {
                    let side = if k.is_multiple_of(4) { 1.3 } else { -1.3 };
                    let behind = 3.0 - (k % 3) as f32 * 1.5;
                    let other = (p - way * behind + right * side, way, speed + 1.0);
                    return ((p - right * side, way, speed), other, route(leg));
                }
                _ => {
                    let Comes::HeadOn(_, _, apart, _) = comes else {
                        unreachable!()
                    };
                    let (p, way) = at(leg, on.s + apart);
                    (p, -way, speed)
                }
            };
            ((p, way, speed), chaser, route(leg))
        }
        Comes::Crossing => loop {
            let on = place(net, &mut dice, |on, road| {
                road.for_cars() && road.width > 4.0 && on.s < 1.0
            });
            // (Into its beginning from another road, the chaser out of a third.)
            let node = Leg {
                stretch: on.stretch,
                forward: false,
            };
            let into: Vec<Leg> = (net.onwards(node))
                .map(back)
                .filter(|&leg| length(leg) > 60.0 && net.core(leg.stretch))
                .collect();
            let [first, second, ..] = into[..] else {
                continue;
            };
            let (mine, theirs) = if k.is_multiple_of(2) {
                (first, second)
            } else {
                (second, first)
            };
            let (p, way) = at(mine, length(mine) - 40.0);
            let far = 35.0 + 5.0 * (k % 4) as f32;
            let (from, their_way) = at(theirs, length(theirs) - far);
            let next = Leg {
                stretch: on.stretch,
                forward: true,
            };
            let wrong = net.wrong_way(mine) || net.wrong_way(next) || net.wrong_way(theirs);
            if wrong || way.dot(their_way) > 0.7 {
                continue;
            }
            let mut legs = vec![mine];
            legs.extend(route(next));
            return ((p, way, 12.0), (from, their_way, 12.0), legs);
        },
        Comes::Junction(gap, faster) => {
            let (speed, before) = (17.0, 70.0);
            let on = place(net, &mut dice, |on, road| {
                let leg = Leg {
                    stretch: on.stretch,
                    forward: true,
                };
                let left = length(leg) - on.s;
                let ways = net.onwards(leg).filter(|next| {
                    length(*next) > 60.0 && net.core(next.stretch) && !net.wrong_way(*next)
                });
                road.for_cars()
                    && road.width > 4.5
                    && (left - before).abs() < 8.0
                    && on.s > gap + 10.0
                    && straight(leg, on.s - gap - 5.0, on.s + before - 10.0)
                    && !net.wrong_way(leg)
                    && ways.count() >= 2
            });
            let leg = Leg {
                stretch: on.stretch,
                forward: true,
            };
            let (p, way) = at(leg, on.s);
            let (from, their_way) = at(leg, on.s - gap - 4.4);
            (
                (p, way, speed),
                (from, their_way, speed + faster),
                route(leg),
            )
        }
        Comes::Lot => {
            let lots = lots(24);
            let lot = lots[k as usize % lots.len()];
            let starts = crate::events::list::lot_starts(&net.terrain, lot, |_| true).unwrap();
            let way = |yaw: f32| -Vec2::new(maths::sin(yaw), maths::cos(yaw));
            let (a, b) = (
                starts[dice.below(3)],
                starts[starts.len() - 1 - dice.below(3)],
            );
            // (Its way off the lot is its driver's.)
            let leg = net.nearest(a.0).map(|beside| Leg {
                stretch: beside.on.stretch,
                forward: k.is_multiple_of(2),
            });
            let legs = leg.map(route).unwrap_or_default();
            ((a.0, way(a.1), 0.0), (b.0, way(b.1), 0.0), legs)
        }
    }
}

/// How a scene went.
#[derive(Clone, Debug, Default)]
pub struct Went {
    /// It was touched so soon (s), the chaser so fast a moment before (m/s).
    pub touched: Option<f32>,
    pub speed: f32,
    /// How often the chaser's wheel went from one side to the other.
    pub swings: u32,
    /// The nearest they were (m), and how far at the end.
    pub nearest: f32,
    pub far: f32,
    /// The chaser before the touch: ran into something or lost its engine, left the road by itself.
    pub crashed: bool,
    pub off: bool,
    /// What a step's thinking cost, each (µs).
    pub cost: Vec<f32>,
}

/// The cars of `field` stand till they have their ways, then run up on the spot to these `speeds` (m/s): it's
/// `BEGINS` then. Whether every engine runs.
pub fn run_up(field: &mut Field, speeds: &[f32]) -> bool {
    while field.time < STANDS {
        field.step();
    }
    let bodies: Vec<_> = field.all.iter().map(|one| one.car.body.clone()).collect();
    while field.time < BEGINS {
        field.step();
        for (one, (body, speed)) in field.all.iter_mut().zip(bodies.iter().zip(speeds)) {
            one.car.body = body.clone();
            let share = (field.time - STANDS) / (BEGINS - STANDS);
            one.car.rolling(speed * share.clamp(0.0, 1.0));
            // (Held back by the road, some would stall.)
            let car = &mut one.car;
            car.drivetrain.start(&car.setup.engine);
        }
    }
    for one in &mut field.all {
        (one.cuts, one.touches, one.offs) = (0, 0, [0; 5]);
    }
    field.all.iter().all(|one| one.car.drivetrain.running)
}

/// Plays the scene `k` of a kind.
pub fn scene(comes: Comes, dodges: Dodges, k: u64) -> Went {
    let (_, net) = gerach();
    let trims = [
        ["vireo.2-0", "vireo.2-0"],
        ["vireo.2-0", "shrike.3-7-tt"],
        ["merrow.r80", "vireo.2-0"],
        ["shrike.3-7-tt", "bothy.2-4-awd"],
    ][k as usize % 4];
    let (other, chaser, legs) = set_up(&net, comes, k);
    let mut hunt = Hunt::new(&trims, marker(), true, 0.0, k);
    let begins = [other, chaser];
    let yaw = |way: Vec2| maths::atan2(-way.x, -way.y);
    for (i, &(at, way, _)) in begins.iter().enumerate() {
        hunt.field.puts(i, (at, yaw(way)));
        hunt.field.all[i].car.hold = STANDS;
    }
    let mind = hunt.field.mind.clone();
    hunt.field.all[0].driven = Some(if dodges == Dodges::Rival {
        rival::hunted(mind, 0, (k, 0.0))
    } else {
        dodger(mind, dodges, legs)
    });
    let field = &mut hunt.field;
    assert!(
        run_up(field, &begins.map(|(.., speed)| speed)),
        "{dodges:?} {k}: an engine blown by the run-up"
    );
    let mut went = Went {
        nearest: f32::INFINITY,
        ..default()
    };
    let trace = std::env::var("ATTACK_TRACE").is_ok();
    let thought = field.thought.len();
    let mut side = 0.0;
    let mut speeds = [0.0; 12];
    while field.time < BEGINS + LASTS && went.touched.is_none() {
        let touched = !field.step().is_empty();
        let on = field.time - BEGINS;
        let chaser = &field.all[1];
        let car = &chaser.car;
        let other = Other::of(&field.all[0].car.body, &field.all[0].car.setup.hull);
        let shape = Shape::of(&car.setup, 0.0);
        let gap = between(&Pose::of(car), &shape, &other);
        went.nearest = went.nearest.min(gap.max(0.0));
        went.far = other.at.distance(car.body.position.xz());
        went.crashed |= !touched && chaser.cuts + chaser.touches > 0;
        went.off |= chaser.offs[1..].iter().sum::<u32>() > 0;
        if touched {
            went.touched = Some(on);
            went.speed = speeds[(field.steps % 12) as usize];
        }
        speeds[(field.steps % 12) as usize] = car.forward_speed();
        let steer = car.controls.steer;
        if steer.abs() > 0.1 && steer.signum() != side {
            went.swings += u32::from(side != 0.0);
            side = steer.signum();
        }
        if trace && field.steps.is_multiple_of(12) {
            let state = |car: &Car| {
                format!(
                    "{:.1} v {:.1} in {}{} turn {:.2} steer {:.2} gas {:.1} brake {:.1}",
                    car.body.position.xz(),
                    car.forward_speed(),
                    car.drivetrain.selected_gear(),
                    if car.drivetrain.running { "" } else { " (off)" },
                    car.body.angular_velocity.y,
                    car.controls.steer,
                    car.controls.throttle,
                    car.controls.brake,
                )
            };
            println!(
                "  {on:.1} gap {gap:.1}{} chaser {} | other {}{}",
                if chaser.player.ramming { " RAM" } else { "" },
                state(car),
                state(&field.all[0].car),
                if went.crashed { " CRASHED" } else { "" },
            );
        }
    }
    let cost = |time: &Duration| time.as_secs_f32() * 1e6;
    went.cost = field.thought[thought..].iter().map(cost).collect();
    went
}

/// How often and how soon one near the car it's after touches it, however that dodges, and what it costs
/// it. (`ATTACK_PLACES=n` of each, `ATTACK_PLACE=k`, `ATTACK_SCENE` and `ATTACK_DODGE` parts of their names;
/// `ATTACK_TRACE=1` what both do ten times a second, `ATTACK_LINES=1` a line each; `TAG_TRAFFIC=30` with
/// traffic.)
#[test]
#[ignore = "measures: minutes"]
fn measure_attack() {
    let var = |name: &str| std::env::var(name).ok();
    let places: u64 = var("ATTACK_PLACES").map_or(24, |v| v.parse().unwrap());
    let only: Option<u64> = var("ATTACK_PLACE").map(|v| v.parse().unwrap());
    let (which, how) = (var("ATTACK_SCENE"), var("ATTACK_DODGE"));
    let jobs: Vec<(usize, Dodges, u64)> = (0..SCENES.len())
        .filter(|&s| {
            which
                .as_ref()
                .is_none_or(|which| SCENES[s].0.contains(which))
        })
        .flat_map(|s| DODGES.map(|dodges| (s, dodges)))
        .filter(|(_, d)| {
            how.as_ref()
                .is_none_or(|how| format!("{d:?}").contains(how))
        })
        .flat_map(|(s, d)| (0..places).map(move |k| (s, d, k)))
        .filter(|(.., k)| only.is_none_or(|only| only == *k))
        .collect();
    let done = in_parallel(&jobs, |&(s, d, k)| scene(SCENES[s].1, d, k));
    let line = |what: String, these: &[&Went]| {
        if these.is_empty() {
            return;
        }
        let count = |of: &dyn Fn(&Went) -> bool| these.iter().filter(|went| of(went)).count();
        let within = |time: f32| count(&|went| went.touched.is_some_and(|t| t < time));
        let mut times: Vec<f32> = these.iter().filter_map(|went| went.touched).collect();
        times.sort_by(f32::total_cmp);
        println!(
            "{what:<28} touched {:3} of {}: {:3} in 3 s, {:3} in 6 s (median {:.1} s, at {:.0} km/h); crashed {}, off the road \
             {}, left behind {}, wheel over {:.1} times",
            times.len(),
            these.len(),
            within(3.0),
            within(6.0),
            times.get(times.len() / 2).unwrap_or(&f32::NAN),
            these.iter().map(|went| went.speed * 3.6).sum::<f32>() / times.len() as f32,
            count(&|went| went.crashed),
            count(&|went| went.off),
            count(&|went| went.touched.is_none() && went.far > LEFT_BEHIND),
            these.iter().map(|went| went.swings).sum::<u32>() as f32 / these.len() as f32,
        );
    };
    let of = |keep: &dyn Fn(usize, Dodges) -> bool| -> Vec<&Went> {
        (jobs.iter().zip(&done))
            .filter(|((s, d, _), _)| keep(*s, *d))
            .map(|(_, went)| went)
            .collect()
    };
    if var("ATTACK_LINES").is_some() {
        for ((s, d, k), went) in jobs.iter().zip(&done) {
            println!(
                "  {} {d:?} {k}: {:.1?} nearest {:.1} far {:.0}{}{}",
                SCENES[*s].0,
                went.touched,
                went.nearest,
                went.far,
                if went.crashed { " crashed" } else { "" },
                if went.off { " off" } else { "" },
            );
        }
    }
    for (s, (name, _)) in SCENES.iter().enumerate() {
        for d in DODGES {
            line(format!("{name}, {d:?}"), &of(&|t, e| (t, e) == (s, d)));
        }
    }
    for (s, (name, _)) in SCENES.iter().enumerate() {
        line(format!("== {name}"), &of(&|t, _| t == s));
    }
    for d in DODGES {
        line(format!("== {d:?}"), &of(&|_, e| e == d));
    }
    line("== all".into(), &of(&|_, _| true));
    let mut cost: Vec<f32> = done.iter().flat_map(|went| went.cost.clone()).collect();
    cost.sort_by(f32::total_cmp);
    let at = |share: f32| cost[((cost.len() - 1) as f32 * share) as usize];
    println!(
        "a step's thinking, both cars (µs): mean {:.0}, median {:.0}, 90 % {:.0}, 99 % {:.0}",
        cost.iter().sum::<f32>() / cost.len() as f32,
        at(0.5),
        at(0.9),
        at(0.99)
    );
}

/// Whatever one that comes at it does, going to a side late, as soon as it can or after a feint, it's
/// touched nearly always as they meet, the chaser as fast as it came and with a quiet wheel.
#[test]
fn one_coming_head_on_is_touched_at_speed() {
    let jobs: Vec<(Dodges, u64)> = ([
        Dodges::Left,
        Dodges::Right,
        Dodges::Away,
        Dodges::Late,
        Dodges::Feints,
    ]
    .into_iter())
    .flat_map(|dodges| (0..4).map(move |k| (dodges, k)))
    .collect();
    let wide = Comes::HeadOn(6.0, 12.0, 120.0, 20.0);
    let went = in_parallel(&jobs, |&(dodges, k)| scene(wide, dodges, k));
    let met: Vec<&Went> = (went.iter())
        .filter(|went| went.touched.is_some_and(|time| time < 4.0))
        .collect();
    let many = met.len() as f32;
    let speed = met.iter().map(|went| went.speed).sum::<f32>() / many;
    let swings = met.iter().map(|went| went.swings).sum::<u32>() as f32 / many;
    assert!(met.len() >= 16, "{} of 20: {went:?}", met.len());
    assert!(speed > 17.0, "{speed:.1} m/s");
    assert!(swings < 2.0, "{swings:.1} times over");
}

/// One it comes up behind that swerves or brakes is touched soon, and the chaser stays whole.
#[test]
fn one_dodging_in_front_of_it_is_touched() {
    let jobs: Vec<(Dodges, u64)> = ([Dodges::Left, Dodges::Right, Dodges::Brakes].into_iter())
        .flat_map(|dodges| [1, 5, 6, 7, 8, 9].map(|k| (dodges, k)))
        .collect();
    let went = in_parallel(&jobs, |&(dodges, k)| {
        scene(Comes::Behind(20.0, 6.0), dodges, k)
    });
    let times: Vec<f32> = went.iter().filter_map(|went| went.touched).collect();
    let mean = times.iter().sum::<f32>() / times.len() as f32;
    assert!(times.len() >= 16, "{} of 18: {went:?}", times.len());
    assert!(mean < 5.0, "{mean:.1} s");
    assert!(!went.iter().any(|went| went.crashed), "{went:?}");
}

/// What a step costs with seven chasers close behind the one they're after, their looks ahead done in it
/// (`HUNT_RULE=stop`: by "Stop them").
#[test]
#[ignore = "measures"]
fn measure_seven_near_one() {
    let (_, net) = gerach();
    let mut thought: Vec<f32> = Vec::new();
    let tag = std::env::var("HUNT_RULE").map_or(true, |rule| rule != "stop");
    for k in 0..12 {
        let mut dice = Dice(k + 31);
        let on = place(&net, &mut dice, |on, road| {
            let length = net.graph.stretches[on.stretch as usize].length();
            road.for_cars() && road.width > 5.6 && on.s > 90.0 && on.s + 40.0 < length
        });
        let stretch = &net.graph.stretches[on.stretch as usize];
        let mut hunt = Hunt::new(&["vireo.2-0"; 8], marker(), tag, 0.0, k);
        let mind = hunt.field.mind.clone();
        hunt.field.all[0].driven = Some(rival::hunted(mind, 0, (k, 0.0)));
        for i in 0..8 {
            let s = on.s - 11.0 * i as f32;
            let way = stretch.way(s);
            hunt.field
                .puts(i, (stretch.point(s), maths::atan2(-way.x, -way.y)));
        }
        while hunt.field.time < 15.0 {
            let begins = hunt.field.thought.len();
            hunt.field.step();
            let one = hunt.field.all[0].car.body.position.xz();
            let near = (hunt.field.all[1..].iter())
                .filter(|other| other.car.body.position.xz().distance(one) < 60.0)
                .count();
            if near >= 5 {
                let cost = hunt.field.thought[begins..].iter();
                thought.extend(cost.map(|time| time.as_secs_f32() * 1e6));
            }
        }
    }
    thought.sort_by(f32::total_cmp);
    let at = |share: f32| thought[((thought.len() - 1) as f32 * share) as usize];
    println!(
        "a step with at least five of seven within 60 m ({} steps, µs): mean {:.0}, median {:.0}, 90 % {:.0}, 99 % {:.0}",
        thought.len(),
        thought.iter().sum::<f32>() / thought.len() as f32,
        at(0.5),
        at(0.9),
        at(0.99)
    );
}
