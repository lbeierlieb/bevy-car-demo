//! Hunts with an AI car hunted, driven as the server does (`hunt::tests::Hunt`).

use super::super::chase::tests::Driven;
use super::super::chase::tests::attack::{Dodges, dodging};
use super::super::chase::tests::stop::pushing;
use super::super::hunt::tests::{Hunt, lots, marker, near};
use super::super::roam::tests::{Dice, gerach, in_parallel, place};
use super::super::roam::{Desk, Driver, Want};
use super::super::{Sense, chase};
use super::*;
use crate::events::list::{hunted_starts, lot_starts};

pub mod rival;
mod scenes;

const EQUAL: &str = "vireo.2-0";
const FAST: &str = "shrike.3-7-tt";

/// A hunt from the parking lot at `at` as the server starts it, the first of `trims` hunted.
pub fn from_lot(trims: &[&str], at: Vec2, tag: bool, head_start: f32, seed: u64) -> Hunt {
    let mut hunt = Hunt::new(trims, at, tag, head_start, seed);
    let (terrain, net) = gerach();
    let starts = lot_starts(&terrain, at, |_| true).unwrap();
    let ground = Ground::of(net);
    let leads = |at: Vec2, way: Vec2| ground.leads(at, way);
    let starts = hunted_starts(&terrain, &starts, trims.len() - 1, &leads, seed);
    for (i, &start) in starts.iter().enumerate().take(trims.len()) {
        let hold = hunt.field.all[i].car.hold;
        hunt.field.puts(i, start);
        hunt.field.all[i].car.hold = hold;
    }
    hunt
}

/// A player's hunter that just comes after the hunted, the quickest way to where it is, and goes
/// straight at it once it's near.
fn follower(mind: chase::Shared, id: u32) -> Driven {
    follower_at(mind, id, 0.97)
}

/// Such a one with so much of the skill (`Grip::times`).
fn follower_at(mind: chase::Shared, id: u32, skill: f32) -> Driven {
    let (_, net) = gerach();
    let mut player = Player::new(id, mind.clone(), skill);
    player.roam = Driver::new(net, Desk::here(), skill);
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
        let mut input = player.roam.drive(car, sense);
        if !sense.taken && car.hold <= 0.0 && car.drivetrain.running {
            player.ram(car, &prey, &mut input);
        }
        input
    })
}

/// On the road at `on`, facing along `leg`.
fn on_road(net: &Net, leg: Leg, s: f32) -> (Vec2, f32) {
    let on = OnRoad {
        stretch: leg.stretch,
        s,
    };
    let way = net.way(leg, s);
    (net.point(on), maths::atan2(-way.x, -way.y))
}

/// It starts on a road off the lot, facing out, the hunters clear of its way.
#[test]
fn it_starts_on_its_way_off_the_lot() {
    let (terrain, net) = gerach();
    let ground = Ground::of(net);
    let leads = |at: Vec2, way: Vec2| ground.leads(at, way);
    let mut by_road = 0;
    let lots = lots(24);
    for (at, seed) in lots
        .iter()
        .flat_map(|&at| (0..4).map(move |seed| (at, seed)))
    {
        let starts = lot_starts(&terrain, at, |_| true).unwrap();
        let all = hunted_starts(&terrain, &starts, 7, &leads, seed);
        assert!(all.len() >= 8, "at {at}");
        let (own, yaw) = all[0];
        assert!(terrain.lot_at(own).is_some(), "at {at}: {own}");
        if own == starts[0].0 {
            continue;
        }
        by_road += usize::from(seed == 0);
        let ahead = -Vec2::new(maths::sin(yaw), maths::cos(yaw));
        for (other, _) in &all[1..] {
            let off = *other - own;
            assert!(
                off.length() >= 8.4 && (off.dot(ahead) < 0.0 || off.perp_dot(ahead).abs() > 2.0),
                "at {at}: {other} in the way from {own}"
            );
        }
    }
    println!("{by_road} of {} lots have a road off them", lots.len());
    assert!(by_road * 2 > lots.len());
}

/// A hunter behind it, it never turns into a dead end where there's another way on.
#[test]
fn it_keeps_out_of_dead_ends() {
    let (_, net) = gerach();
    let leads_on = net.leading_on();
    // Coming to junctions with both.
    let mut dice = Dice(4);
    let places: Vec<(Leg, f32)> = std::iter::repeat_with(|| {
        let on = place(&net, &mut dice, |on, road| {
            road.width > 5.0 && leads_on[on.stretch as usize] && on.s > 60.0
        });
        let leg = Leg {
            stretch: on.stretch,
            forward: true,
        };
        (leg, on.s)
    })
    .filter(|&(leg, s)| {
        let left = net.graph.stretches[leg.stretch as usize].length() - s;
        let leads = |next: Leg| leads_on[next.stretch as usize];
        (30.0..120.0).contains(&left)
            && !net.wrong_way(leg)
            && net.onwards(leg).any(leads)
            && net.onwards(leg).any(|next| !leads(next))
    })
    .take(4)
    .collect();
    in_parallel(&places, |&(leg, s)| {
        let mut hunt = Hunt::new(&[EQUAL, EQUAL], marker(), true, 0.0, 1);
        hunt.field.puts(0, on_road(&net, leg, s));
        hunt.field.puts(1, on_road(&net, leg, s - 45.0));
        hunt.field.all[1].driven = Some(follower(hunt.field.mind.clone(), 1));
        for second in 1..=20 {
            assert!(hunt.play(second as f32).is_none(), "caught from {leg:?}");
            let on = hunt.field.all[0].player.roam.on();
            assert!(
                on.is_none_or(|(leg, _)| leads_on[leg.stretch as usize]),
                "on {on:?} after {second} s from {leg:?}"
            );
        }
    });
}

/// Hunters coming at it from ahead and from behind, it's off their road or past them in time.
#[test]
fn it_gets_out_from_between_two() {
    let (_, net) = gerach();
    let mut dice = Dice(9);
    let leads_on = net.leading_on();
    // On a road with a junction ahead, one hunter beyond that and one behind.
    let mut places = Vec::new();
    while places.len() < 4 {
        let on = place(&net, &mut dice, |on, road| {
            road.width > 5.0 && leads_on[on.stretch as usize] && on.s > 100.0
        });
        let leg = Leg {
            stretch: on.stretch,
            forward: true,
        };
        let left = net.graph.stretches[leg.stretch as usize].length() - on.s;
        let ways = |leg: Leg| {
            (net.onwards(leg))
                .filter(|next| leads_on[next.stretch as usize] && !net.wrong_way(*next))
                .count()
        };
        let beyond = net.straight_on(leg).filter(|next| {
            net.graph.stretches[next.stretch as usize].length() > 170.0 && !net.wrong_way(*next)
        });
        if let Some(beyond) = beyond
            && (20.0..60.0).contains(&left)
            && ways(leg) >= 2
        {
            places.push((leg, on.s, beyond));
        }
    }
    in_parallel(&places, |&(leg, s, beyond)| {
        let mut hunt = Hunt::new(&[EQUAL, EQUAL, EQUAL], marker(), true, 0.0, 1);
        hunt.field.puts(0, on_road(&net, leg, s));
        hunt.field.puts(1, on_road(&net, leg, s - 90.0));
        let length = net.graph.stretches[beyond.stretch as usize].length();
        let far = if beyond.forward {
            160.0
        } else {
            length - 160.0
        };
        hunt.field
            .puts(2, on_road(&net, super::super::net::back(beyond), far));
        for i in 1..=2 {
            hunt.field.all[i].driven = Some(follower(hunt.field.mind.clone(), i as u32));
        }
        let over = hunt.play(25.0);
        assert!(
            over.is_none(),
            "caught after {over:?} s from {leg:?}: {}",
            hunt.summary()
        );
    });
}

/// Shut in by cars standing before and behind it, across the road, it finds the way out.
#[test]
fn it_breaks_out_of_a_box() {
    let (_, net) = gerach();
    let mut dice = Dice(2);
    let on = place(&net, &mut dice, |on, road| {
        road.width > 6.5
            && on.s > 60.0
            && net
                .terrain
                .obstacles
                .near(net.point(on), 9.0)
                .next()
                .is_none()
    });
    let leg = Leg {
        stretch: on.stretch,
        forward: true,
    };
    let mut hunt = Hunt::new(&[EQUAL, EQUAL, EQUAL], marker(), false, 0.0, 1);
    let (at, yaw) = on_road(&net, leg, on.s);
    let way = net.way(leg, on.s);
    hunt.field.puts(0, (at, yaw));
    // (Three metres of room each way.)
    hunt.field.stands(1, (at + way * 6.4, yaw + 1.3));
    hunt.field.stands(2, (at - way * 6.4, yaw + 1.3));
    let over = hunt.play(15.0);
    let away = hunt.field.all[0].car.body.position.xz().distance(at);
    assert!(
        over.is_none() && away > 20.0,
        "{away} m away, {}",
        hunt.summary()
    );
}

/// A pocket of the map has its road behind the way into it, and only that.
#[test]
fn pockets_have_one_way_in() {
    let (_, net) = gerach();
    let open = net.leading_on();
    let pockets = net.pockets(&open);
    let count = pockets.iter().filter(|behind| behind.is_finite()).count();
    println!("{count} of {} legs lead into pockets", pockets.len());
    assert!(count > 0);
    // Shutting the way in leaves nothing else in there to get to from outside.
    let into = (0..net.graph.stretches.len() as u32)
        .flat_map(|stretch| [true, false].map(|forward| Leg { stretch, forward }))
        .filter(|&leg| (300.0..4000.0).contains(&pockets[super::super::net::leg_index(leg)]))
        .take(5);
    for leg in into {
        let mut road = 0.0;
        let mut seen = vec![false; net.graph.stretches.len()];
        let mut queue = vec![leg];
        while let Some(at) = queue.pop() {
            for next in net.onwards(at) {
                if next.stretch == leg.stretch {
                    continue;
                }
                if open[next.stretch as usize]
                    && !std::mem::replace(&mut seen[next.stretch as usize], true)
                {
                    road += net.graph.stretches[next.stretch as usize].length();
                    queue.extend([next, super::super::net::back(next)]);
                }
            }
        }
        let behind = pockets[super::super::net::leg_index(leg)];
        assert!(
            (road - behind).abs() < 1.0 + road * 1e-3,
            "{leg:?}: {road} m, not {behind}"
        );
    }
}

/// The made-up player gets away from the start wherever that is, in a dead end or level with its hunter
/// too, else it's "caught" by standing there.
#[test]
fn the_test_opponent_sets_off_from_every_lot() {
    in_parallel(&lots(8), |&lot| {
        let mut hunt = from_lot(&[EQUAL, EQUAL], lot, true, 10.0, 3);
        let at = hunt.field.all[0].car.body.position.xz();
        let driven = rival::hunted(hunt.field.mind.clone(), 0, (3, 10.0));
        hunt.field.all[0].driven = Some(driven);
        hunt.play(0.0);
        let away = hunt.field.all[0].car.body.position.xz().distance(at);
        assert!(away > 15.0, "only {away} m from {at} in its head start");
    });
}

/// How a hunt came out: when it was caught, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    Away,
    Tagged,
    Boxed,
    /// It got slow with nobody near and was touched, or slow for too long.
    Itself,
}

/// Slow with every hunter at least this far off (m) is its own doing.
const ALONE: f32 = 40.0;

fn how(hunt: &Hunt, over: Option<f32>) -> How {
    match over {
        None => How::Away,
        Some(_) if hunt.slow > 2.0 && hunt.slow_from > ALONE => How::Itself,
        Some(_) if hunt.slow >= crate::events::hunt::CAUGHT_TIME as f32 => How::Boxed,
        Some(_) => How::Tagged,
    }
}

/// Whole hunts with an AI car hunted, from the lot, five minutes each: how long it lasts and how it's
/// caught. (`HUNT_CARS=n` hunters, `HUNT_RULE=tag|stop`, `HUNT_PACE=equal|quicker|slower`,
/// `HUNT_BY=ai|player|rival|person`: AI hunters, or ones that only follow, or at a good player's pace
/// (`rival`), or that and flat out into it (`person`); `HUNT_PREY=rival` the hunted is such a player, `dodges` one that also steers out of the way late, `pushes` that and out of a box by itself; `HUNT_PLACE=k` narrow it, `HUNT_ROUNDS=n`
/// of each, `HUNT_SIMPLE=1` one that flees as Infected's clean cars do, `HUNT_LINES=1` a line each,
/// `HUNT_LASTS=seconds` in place of five minutes, `HUNT_NEAR=1` each coming near and each place gone to as it ends, `HUNT_LOOK=steps` where each is and goes so often, `TAG_TRACE=steps` what each does so often.)
#[test]
#[ignore = "measures whole hunts: many minutes"]
fn measure_hunted() {
    let only = |name: &str, what: &str| std::env::var(name).is_ok_and(|v| v != what);
    let rounds: usize = std::env::var("HUNT_ROUNDS").map_or(16, |v| v.parse().unwrap());
    let simple = std::env::var("HUNT_SIMPLE").is_ok();
    let lots = lots(8);
    let mut cells = Vec::new();
    let prey = std::env::var("HUNT_PREY").unwrap_or_default();
    for by in ["ai", "player", "rival", "person"] {
        for rule in ["tag", "stop"] {
            for count in [1usize, 3, 7] {
                for pace in ["equal", "quicker", "slower"] {
                    if only("HUNT_RULE", rule)
                        || only("HUNT_CARS", &count.to_string())
                        || only("HUNT_PACE", pace)
                        || std::env::var("HUNT_BY").map_or(by != "ai", |v| v != by)
                    {
                        continue;
                    }
                    cells.push((by, rule, count, pace));
                }
            }
        }
    }
    let jobs: Vec<_> = (cells.iter().enumerate())
        .flat_map(|(c, _)| (0..rounds).map(move |place| (c, place)))
        .filter(|(_, place)| !only("HUNT_PLACE", &place.to_string()))
        .collect();
    let done = in_parallel(&jobs, |&(c, place)| {
        let (by, rule, count, pace) = cells[c];
        let (hunted, hunter) = match pace {
            "equal" => (EQUAL, EQUAL),
            "quicker" => (EQUAL, FAST),
            _ => (FAST, EQUAL),
        };
        let mut trims = vec![hunted];
        trims.resize(1 + count, hunter);
        let lot = lots[place % lots.len()];
        // (More rounds than lots: from the same with a longer head start.)
        let head_start = [10.0, 15.0, 20.0, 5.0][place / lots.len() % 4];
        let mut hunt = from_lot(&trims, lot, rule == "tag", head_start, place as u64);
        hunt.watch.round = place;
        hunt.field.mind.lock().unwrap().simple = simple;
        if ["rival", "dodges", "pushes"].contains(&prey.as_str()) {
            let mind = hunt.field.mind.clone();
            let mut driven = rival::hunted(mind.clone(), 0, (place as u64, head_start));
            if prey != "rival" {
                driven = dodging(mind.clone(), Dodges::Away, head_start, driven);
            }
            if prey == "pushes" {
                driven = pushing(mind, driven);
            }
            hunt.field.all[0].driven = Some(driven);
        }
        if by != "ai" {
            let skill = if by == "rival" { rival::PACE } else { 0.97 };
            for i in 1..=count {
                let mind = hunt.field.mind.clone();
                let driven = if by == "person" {
                    scenes::person(mind, i as u32)
                } else {
                    follower_at(mind, i as u32, skill)
                };
                hunt.field.all[i].driven = Some(driven);
            }
        }
        hunt.play(0.0);
        let left = hunt.field.all[0].car.body.position.xz().distance(lot);
        let lasts = std::env::var("HUNT_LASTS").map_or(300.0, |v| v.parse().unwrap());
        let over = hunt.play(lasts);
        let how = how(&hunt, over);
        if std::env::var("HUNT_LINES").is_ok() {
            println!("   near: {}", near::all(&[&hunt.watch]));
            println!(
                "   {by} {rule} {count} {pace} at {place}: {how:?} {over:.0?}, {left:.0} m off at the \
                 start, in a dead end for {:.0} s, slow for {:.0} s, from {:.0} m, {}",
                hunt.field.all[0].in_dead_end,
                hunt.slowly,
                hunt.slow_from,
                hunt.summary()
            );
        }
        let prey = &hunt.field.all[0];
        (
            how,
            over,
            left,
            (
                hunt.slowly,
                hunt.far.iter().map(|far| far.0).sum::<f32>() / hunt.far.len().max(1) as f32,
            ),
            [
                prey.cuts,
                prey.touches,
                prey.player.roam.stuck,
                hunt.met().0,
                hunt.met().1,
            ],
            {
                hunt.field.thought.sort();
                let thought = &hunt.field.thought;
                (thought[thought.len() / 2], thought[thought.len() - 1])
            },
            std::mem::take(&mut hunt.watch),
        )
    });
    for (c, (by, rule, count, pace)) in cells.iter().enumerate() {
        let these: Vec<_> = (jobs.iter().zip(&done))
            .filter(|(job, _)| job.0 == c)
            .map(|(_, done)| done)
            .collect();
        let of = |how: How| these.iter().filter(|d| d.0 == how).count();
        let mut times: Vec<i32> = these.iter().filter_map(|d| Some(d.1? as i32)).collect();
        times.sort();
        let sum = |k: usize| these.iter().map(|d| d.4[k]).sum::<u32>();
        println!(
            "== {by} {rule} {count} {pace}: away {} of {}, tagged {}, boxed {}, by itself {}; after {times:?}; \
             got away from {} of {} it met; \
             slow {:.0} s a hunt, cuts {} touches {} stuck {}, {:.0} m off at the start (least {:.0}), the nearest {:.0} m off on average; a \
             step's thinking {:?}, most {:?}",
            of(How::Away),
            these.len(),
            of(How::Tagged),
            of(How::Boxed),
            of(How::Itself),
            sum(4),
            sum(3),
            these.iter().map(|d| d.3.0).sum::<f32>() / these.len() as f32,
            sum(0),
            sum(1),
            sum(2),
            these.iter().map(|d| d.2).sum::<f32>() / these.len() as f32,
            these.iter().map(|d| d.2).fold(f32::INFINITY, f32::min),
            these.iter().map(|d| d.3.1).sum::<f32>() / these.len() as f32,
            these.iter().map(|d| d.5.0).max().unwrap(),
            these.iter().map(|d| d.5.1).max().unwrap(),
        );
        println!(
            "   near: {}",
            near::all(&these.iter().map(|d| &d.6).collect::<Vec<_>>())
        );
    }
}

/// Off the lot it comes out on the way it means to take, not on another road that leads the other way.
#[test]
fn it_comes_out_on_its_way() {
    // (Here the first leg of its way is too short to come out on: it went round a block and back to the hunters.)
    let lot = lots(5)[4];
    let wrong = in_parallel(&[4, 12, 20, 28], |&seed| {
        let mut hunt = from_lot(&[EQUAL, EQUAL], lot, true, 15.0, seed);
        let mut meant: Option<Vec<Leg>> = None;
        while hunt.field.time < 14.0 {
            hunt.play(hunt.field.time - 15.0 + 0.1);
            if let (None, Some(Plan::Escape { legs, .. })) =
                (&meant, hunt.field.mind.lock().unwrap().plan(0))
            {
                meant = Some(legs.clone());
            }
            let on = hunt.field.all[0].player.roam.on();
            if let (Some(legs), Some((leg, _))) = (&meant, on)
                && legs.contains(&leg)
            {
                return None;
            }
        }
        Some(format!("{seed}: never on any of {meant:?}"))
    });
    let wrong: Vec<String> = wrong.into_iter().flatten().collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The stretches the hunted took in a hunt's first so many seconds from `lot`, in their order.
fn way_taken(lot: Vec2, seed: u64, seconds: f32) -> Vec<u32> {
    let mut hunt = from_lot(&[EQUAL, EQUAL], lot, true, 15.0, seed);
    hunt.field.all[1].driven = Some(follower(hunt.field.mind.clone(), 1));
    let mut way: Vec<u32> = Vec::new();
    while hunt.field.time < seconds {
        hunt.play(hunt.field.time - 15.0 + 0.5);
        if let Some((leg, _)) = hunt.field.all[0].player.roam.on()
            && way.last() != Some(&leg.stretch)
        {
            way.push(leg.stretch);
        }
    }
    way
}

/// From the same lot it goes another way in another round, and the same in the same.
#[test]
fn rounds_from_one_lot_go_different_ways() {
    let (_, net) = gerach();
    let jobs = [1, 2, 3, 4, 5, 6, 1];
    let ways = in_parallel(&jobs, |&seed| way_taken(marker(), seed, 50.0));
    assert_eq!(ways[0], ways[6], "the same round goes another way");
    // (How much of the one's road the other took too.)
    let length = |stretch: &u32| net.graph.stretches[*stretch as usize].length();
    let shared = |a: &[u32], b: &[u32]| {
        let both: f32 = a.iter().filter(|s| b.contains(s)).map(length).sum();
        both / a.iter().map(length).sum::<f32>()
    };
    let mut different: Vec<&Vec<u32>> = Vec::new();
    for way in &ways[..6] {
        if different.iter().all(|other| shared(way, other) < 0.5) {
            different.push(way);
        }
    }
    println!("{} of 6 clearly different: {ways:?}", different.len());
    assert!(different.len() >= 3, "{ways:?}");
}
