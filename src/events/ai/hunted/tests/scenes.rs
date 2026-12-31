//! The hunted near a hunter, measured: many short scenes as `attack` has them for the chaser, but the AI car is the one
//! fled from, by an AI hunter or by one that drives as a good player does. (Whole hunts say little of it: near each
//! other they are for a few seconds a minute.)

use super::super::super::chase::tests::attack::{BEGINS, Comes, SCENES, STANDS, run_up, set_up};
use super::super::super::hunt::between;
use super::super::super::hunt::tests::{Hunt, marker};
use super::super::super::roam::tests::in_parallel;
use super::super::super::{Other, STEP, chase};
use super::*;
use std::collections::VecDeque;

/// A scene lasts so long (s).
const LASTS: f32 = 15.0;
/// It's shaken one off that's so far behind (m).
const SHAKEN: f32 = 60.0;
/// A person sees what the other does so much later (s), and goes straight at it from so near (m, and s of
/// what they close in).
const SEES: f32 = 0.25;
const NEAR: f32 = 12.0;
const SOON: f32 = 2.0;

/// Who's after it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Ai,
    /// The test opponent's pace, and the simple last metres.
    Rival,
    /// Its pace, and flat out into it from near, after what it saw of it a moment ago.
    Person,
}

/// A hunter driving as a player does: at the test opponent's pace on the road, the last metres straight at
/// where the other is about to be, by what it did `SEES` ago, at full speed.
pub fn person(mind: chase::Shared, id: u32) -> Driven {
    let (_, net) = gerach();
    let mut player = Player::new(id, mind.clone(), rival::PACE);
    player.roam = Driver::new(net, Desk::here(), rival::PACE);
    let mut saw: VecDeque<(Vec2, Vec2)> = VecDeque::new();
    let mut steps = 0u64;
    Box::new(move |car: &mut Car, sense: &Sense| {
        let prey = (mind.lock().unwrap().seen.iter())
            .find(|seen| !seen.chases)
            .copied();
        let Some(prey) = prey else {
            return DriverInput::for_car(car);
        };
        if steps.is_multiple_of(60) {
            player.roam.want(Some(Want::To {
                at: prey.car.at + prey.car.velocity,
                stop: false,
            }));
        }
        steps += 1;
        player.step = steps;
        saw.push_back((prey.car.at, prey.car.velocity));
        if saw.len() > (SEES / STEP) as usize {
            saw.pop_front();
        }
        let mut input = player.roam.drive(car, sense);
        if sense.taken || car.hold > 0.0 || !car.drivetrain.running {
            return input;
        }
        let (at, velocity) = saw[0];
        let at = at + velocity * SEES.min(saw.len() as f32 * STEP);
        let pose = Pose::of(car);
        let shape = Shape::of(&car.setup, 0.0);
        let mine = car.body.velocity.xz();
        let to = at - car.body.position.xz();
        let far = to.length();
        let closing = -(velocity - mine).dot(to) / far.max(1e-3);
        let level = (prey.height - car.body.position.y).abs() < 2.5;
        if level && far - 4.4 < NEAR + SOON * closing.max(0.0) {
            let meets = ((far - 4.4).max(0.0) / closing.max(4.0)).min(1.0);
            player.straight_at(
                car,
                (&pose, &shape),
                at + velocity * meets,
                99.0,
                &mut input,
            );
        }
        input
    })
}

/// How a scene went.
#[derive(Clone, Debug, Default)]
struct Went {
    touched: Option<f32>,
    /// When it was first so far from it (s).
    shaken: Option<f32>,
    /// How near they were at the least, and how far apart at the end (m).
    nearest: f32,
    far: f32,
    /// The hunted before a touch: ran into something or lost its engine, left the road, was slow (s).
    crashed: bool,
    off: bool,
    slow: f32,
    /// It did something else than its driver says (s).
    dodged: f32,
    /// Its wheel from one side to the other.
    swings: u32,
    /// The hunter crashed.
    theirs: bool,
    cost: Vec<f32>,
}

/// Plays the scene `k` of a kind.
fn scene(comes: Comes, by: By, tag: bool, k: u64) -> Went {
    let (_, net) = gerach();
    let trims = [
        ["vireo.2-0", "vireo.2-0"],
        ["vireo.2-0", "shrike.3-7-tt"],
        ["merrow.r80", "vireo.2-0"],
        ["shrike.3-7-tt", "bothy.2-4-awd"],
    ][k as usize % 4];
    let (own, hunter, _) = set_up(&net, comes, k);
    let mut hunt = Hunt::new(&trims, marker(), tag, 0.0, k);
    let begins = [own, hunter];
    for (i, &(at, way, _)) in begins.iter().enumerate() {
        hunt.field.puts(i, (at, maths::atan2(-way.x, -way.y)));
        hunt.field.all[i].car.hold = STANDS;
    }
    let mind = hunt.field.mind.clone();
    hunt.field.all[1].driven = match by {
        By::Ai => None,
        By::Rival => Some(follower_at(mind, 1, rival::PACE)),
        By::Person => Some(person(mind, 1)),
    };
    let field = &mut hunt.field;
    // (It keeps out of the way only from then on.)
    field.all[0].player.leaves = (BEGINS / STEP) as u64;
    assert!(run_up(field, &begins.map(|(.., speed)| speed)));
    let mut went = Went {
        nearest: f32::INFINITY,
        ..default()
    };
    let trace = std::env::var("FLEE_TRACE").is_ok();
    let thought = field.thought.len();
    let mut side = 0.0;
    while field.time < BEGINS + LASTS && went.touched.is_none() {
        let touched = !field.step().is_empty();
        let on = field.time - BEGINS;
        let own = &field.all[0];
        let car = &own.car;
        let other = Other::of(&field.all[1].car.body, &field.all[1].car.setup.hull);
        let gap = between(&Pose::of(car), &Shape::of(&car.setup, 0.0), &other);
        went.nearest = went.nearest.min(gap.max(0.0));
        went.far = other.at.distance(car.body.position.xz());
        if touched {
            went.touched = Some(on);
        } else {
            went.crashed |= own.cuts + own.touches > 0;
            went.theirs |= field.all[1].cuts + field.all[1].touches > 0;
            went.off |= own.offs[1..].iter().sum::<u32>() > 0;
        }
        if went.far > SHAKEN {
            went.shaken.get_or_insert(on);
        }
        if car.forward_speed().abs() < 1.5 {
            went.slow += STEP;
        }
        if own.player.dodge.at_it().is_some() {
            went.dodged += STEP;
        }
        let steer = car.controls.steer;
        if steer.abs() > 0.1 && steer.signum() != side {
            went.swings += u32::from(side != 0.0);
            side = steer.signum();
        }
        if trace && field.steps.is_multiple_of(12) {
            let state = |car: &Car| {
                format!(
                    "{:.1} v {:.1} turn {:.2} steer {:.2} gas {:.1} brake {:.1}",
                    car.body.position.xz(),
                    car.forward_speed(),
                    car.body.angular_velocity.y,
                    car.controls.steer,
                    car.controls.throttle,
                    car.controls.brake,
                )
            };
            println!(
                "  {on:.1} gap {gap:.1} own {} {} | hunter {}{}{}",
                state(car),
                own.player
                    .dodge
                    .at_it()
                    .map_or_else(|| own.player.roam.does(), |k| format!("DODGE {k}")),
                state(&field.all[1].car),
                if field.all[1].player.ramming {
                    " RAM"
                } else {
                    ""
                },
                if went.crashed { " CRASHED" } else { "" },
            );
        }
    }
    let cost = |time: &std::time::Duration| time.as_secs_f32() * 1e6;
    went.cost = field.thought[thought..].iter().map(cost).collect();
    went
}

/// How often and how soon the hunted AI car is touched by one near it, and shakes it off. (`FLEE_PLACES=n` of each,
/// `FLEE_PLACE=k`, `FLEE_SCENE` and `FLEE_BY` parts of their names, `FLEE_STOP=1` by "Stop them"; `FLEE_TRACE=1` what both do
/// ten times a second, `FLEE_LINES=1` a line each; `TAG_TRAFFIC=30` with traffic.)
#[test]
#[ignore = "measures: minutes"]
fn measure_fleeing() {
    let var = |name: &str| std::env::var(name).ok();
    let places: u64 = var("FLEE_PLACES").map_or(48, |v| v.parse().unwrap());
    let only: Option<u64> = var("FLEE_PLACE").map(|v| v.parse().unwrap());
    let tag = var("FLEE_STOP").is_none();
    let (which, who) = (var("FLEE_SCENE"), var("FLEE_BY"));
    let has = |of: &Option<String>, name: &str| of.as_ref().is_none_or(|of| name.contains(of));
    // (Standing on a lot it's another matter: getting away.)
    let scenes: Vec<(&str, Comes)> = (SCENES.into_iter())
        .filter(|(_, comes)| *comes != Comes::Lot)
        .chain([
            ("junction, close", Comes::Junction(9.0, 2.0)),
            ("junction, behind", Comes::Junction(22.0, 5.0)),
        ])
        .filter(|(name, _)| has(&which, name))
        .collect();
    let jobs: Vec<(usize, By, u64)> = (0..scenes.len())
        .flat_map(|s| [By::Ai, By::Rival, By::Person].map(|by| (s, by)))
        .filter(|(_, by)| has(&who, &format!("{by:?}")))
        .flat_map(|(s, by)| (0..places).map(move |k| (s, by, k)))
        .filter(|(.., k)| only.is_none_or(|only| only == *k))
        .collect();
    let done = in_parallel(&jobs, |&(s, by, k)| scene(scenes[s].1, by, tag, k));
    if var("FLEE_LINES").is_some() {
        for ((s, by, k), went) in jobs.iter().zip(&done) {
            println!(
                "  {} {by:?} {k}: touched {:.1?} shaken {:.1?} nearest {:.1} far {:.0} slow {:.1}{}{}{}",
                scenes[*s].0,
                went.touched,
                went.shaken,
                went.nearest,
                went.far,
                went.slow,
                if went.crashed { " crashed" } else { "" },
                if went.off { " off" } else { "" },
                if went.theirs { " they crashed" } else { "" },
            );
        }
    }
    let line = |what: String, keep: &dyn Fn(usize, By) -> bool| {
        let these: Vec<&Went> = (jobs.iter().zip(&done))
            .filter(|((s, by, _), _)| keep(*s, *by))
            .map(|(_, went)| went)
            .collect();
        if these.is_empty() {
            return;
        }
        let share = |of: &dyn Fn(&Went) -> bool| {
            100 * these.iter().filter(|went| of(went)).count() / these.len()
        };
        let within = |time: f32| share(&|went| went.touched.is_some_and(|t| t < time));
        println!(
            "{what:<26} ({:3}) touched {:3} % ({:3} in 3 s, {:3} in 6 s), shaken off {:3} %, neither {:3} %; crashed {:2}, off \
             {:2}, they crashed {:2} %, slow {:.2} s, wheel over {:.1} times, dodging {:.1} s",
            these.len(),
            within(99.0),
            within(3.0),
            within(6.0),
            share(&|went| went.touched.is_none() && went.far > SHAKEN),
            share(&|went| went.touched.is_none() && went.far <= SHAKEN),
            share(&|went| went.crashed),
            share(&|went| went.off),
            share(&|went| went.theirs),
            these.iter().map(|went| went.slow).sum::<f32>() / these.len() as f32,
            these.iter().map(|went| went.swings).sum::<u32>() as f32 / these.len() as f32,
            these.iter().map(|went| went.dodged).sum::<f32>() / these.len() as f32,
        );
    };
    for (s, (name, _)) in scenes.iter().enumerate() {
        for by in [By::Ai, By::Rival, By::Person] {
            line(format!("{name}, {by:?}"), &|t, b| (t, b) == (s, by));
        }
    }
    for (s, (name, _)) in scenes.iter().enumerate() {
        line(format!("== {name}"), &|t, _| t == s);
    }
    for by in [By::Ai, By::Rival, By::Person] {
        line(format!("== {by:?}"), &|_, b| b == by);
    }
    line("== all".into(), &|_, _| true);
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

/// One coming head-on at speed gets past the hunted more often than not, a touch being enough.
#[test]
fn it_gets_past_one_coming_head_on() {
    let jobs: Vec<u64> = (0..12).collect();
    let fast = SCENES
        .iter()
        .find(|(name, _)| *name == "head-on, fast")
        .unwrap()
        .1;
    let done = in_parallel(&jobs, |&k| scene(fast, By::Person, true, k));
    let untouched = done.iter().filter(|went| went.touched.is_none()).count();
    assert!(untouched >= 6, "untouched {untouched} of {}", done.len());
}

/// With a hunter well behind it, it drives on as its driver says: no swerving, no braking.
#[test]
fn it_dodges_nobody_far_behind() {
    let went = scene(Comes::Behind(60.0, 0.0), By::Rival, true, 0);
    assert_eq!((went.dodged, went.slow), (0.0, 0.0), "{went:?}");
}
