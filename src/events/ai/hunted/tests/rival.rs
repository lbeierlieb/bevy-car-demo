//! A made-up good player, for the measuring runs: it drives as fast as the yardstick has its car
//! (`roam::tests::yardstick`), picks its own roads, and shakes off who's behind it by what players do:
//! turning off late, braking hard as one's about to touch, swerving out of its way.

use super::super::super::net::{Beside, Net, Pace, Reach, back};
use super::super::super::{Other, STEP};
use super::*;

/// Its share of what the AI counts on of its tires (`Grip`): about what the yardstick's best runs hold.
pub const PACE: f32 = 0.96;

/// So near (m) one's after it, and it may turn off late.
const CLOSE: f32 = 45.0;
/// It turns off late no nearer to the junction than this (s, and m on top).
const LATE: (f32, f32) = (1.1, 8.0);
/// Its way is good while it stays ahead of them along it for so long (s).
const LASTS: f32 = 12.0;
/// Turning round counts for so much longer than it takes (s).
const ROUND: f32 = 6.0;
/// About to be touched from behind within this (s) it dodges, for so long (s), and not again for so
/// long (s).
const SOON: f32 = 0.6;
const DODGES: f32 = 0.55;
const AGAIN: f32 = 1.6;
/// How hard it swerves (m/s²).
const SWERVE: f32 = 6.0;

#[derive(Clone, Copy)]
enum Dodge {
    Brakes(f32),
    Swerves(f32),
}

/// What drives the hunted `id` of the round of `mind` as a good player would.
pub fn hunted(mind: chase::Shared, id: u32, (seed, head_start): (u64, f32)) -> Driven {
    let (_, net) = gerach();
    let leads_on = net.leading_on();
    let mut driver = Driver::new(net.clone(), Desk::here(), PACE);
    let mut dice = Dice(seed ^ 0x5157);
    let mut route: Vec<Leg> = Vec::new();
    let (mut steps, mut time, mut planned, mut dodged) = (0u64, 0.0f32, -100.0f32, -100.0f32);
    let mut dodge: Option<(f32, Dodge)> = None;
    let mut turned: Option<Leg> = None;
    Box::new(move |car: &mut Car, sense: &Sense| {
        time += STEP;
        let me = Other::of(&car.body, &car.setup.hull);
        let hunters: Vec<Other> = (mind.lock().unwrap().seen.iter())
            .filter(|seen| seen.chases && seen.id != id)
            .map(|seen| seen.car)
            .collect();
        let near = (hunters.iter())
            .min_by(|a, b| a.at.distance(me.at).total_cmp(&b.at.distance(me.at)))
            .copied();
        let far = near.map_or(f32::INFINITY, |near| near.at.distance(me.at));
        // Which road it's on, the way it goes.
        let on = driver.on().or_else(|| {
            let along = |beside: &Beside| {
                let stretch = &net.graph.stretches[beside.on.stretch as usize];
                stretch.way(beside.on.s).dot(me.forward).abs()
            };
            let beside = (net.near(me.at, 12.0).into_iter())
                .filter(|beside| along(beside) > 0.7 && leads_on[beside.on.stretch as usize])
                .min_by(|a, b| a.off.total_cmp(&b.off))
                .or_else(|| net.nearest(me.at))?;
            let leg = Leg {
                stretch: beside.on.stretch,
                forward: true,
            };
            let along = net.way(leg, beside.on.s).dot(me.forward) >= 0.0;
            let leg = if along { leg } else { back(leg) };
            Some((leg, beside.on.s))
        });
        if let Some((leg, s)) = on {
            let speed = car.body.velocity.length();
            let left = left_of(&net, leg, s);
            if let Some(at) = route.iter().position(|&on| on == leg) {
                route.drain(..at);
            } else if time - planned > 4.0 {
                route.clear();
            }
            // (Off late: the next turn another, once at each junction, every other time.)
            let late = left < LATE.0 * speed + LATE.1 + 12.0
                && left > LATE.0 * speed + LATE.1
                && far < CLOSE
                && turned != Some(leg);
            let another = late && {
                turned = Some(leg);
                dice.roll() < 0.5
            };
            let looks = steps.is_multiple_of(60) || another;
            if let Some(pace) = driver.pace().filter(|_| looks) {
                // (Until the head start's over they stand.)
                let mut danger = danger(&net, pace, &hunters);
                (danger.iter_mut()).for_each(|there| *there += (head_start - time).max(0.0));
                let safe = !route.is_empty() && lasts(&net, pace, &danger, &route, s) > LASTS;
                if another || !safe {
                    let not = route.get(1).copied().filter(|_| another);
                    let next = safest(&net, pace, (&danger, &leads_on), &mut dice, (leg, s, not));
                    if let Some(next) = next {
                        route = next;
                        planned = time;
                        driver.want(Some(Want::Along(route.clone())));
                    }
                }
            }
        }
        steps += 1;
        let mut input = driver.drive(car, sense);
        if sense.taken || car.hold > 0.0 || !car.drivetrain.running {
            return input;
        }
        let speed = car.forward_speed();
        let side = Vec2::new(me.forward.y, -me.forward.x);
        if let Some(near) = near
            && dodge.is_none()
            && time - dodged > AGAIN
            && speed > 8.0
        {
            let off = near.at - me.at;
            let (behind, aside) = (-off.dot(me.forward), off.dot(side));
            let closing = (near.velocity - me.velocity).dot(me.forward);
            let gap = behind - me.half_length - near.half_length;
            let comes = gap > -1.0 && aside.abs() < 2.2 && closing > 0.5 && gap / closing < SOON;
            let beside = behind.abs() < 4.5 && aside.abs() < 3.0;
            if beside || comes && dice.roll() < 0.4 {
                dodge = Some((time + DODGES, Dodge::Brakes(-aside.signum())));
            } else if comes {
                // (To the side with more road.)
                let to = on.map_or(1.0, |(leg, s)| {
                    let on = OnRoad {
                        stretch: leg.stretch,
                        s,
                    };
                    -(me.at - net.point(on)).dot(side).signum()
                });
                dodge = Some((time + DODGES, Dodge::Swerves(to)));
            }
            if dodge.is_some() {
                dodged = time;
            }
        }
        if let Some((until, what)) = dodge {
            let steers = |to: f32, hard: f32| {
                let wheelbase = car.setup.rear_z - car.setup.front_z;
                let bend = hard / (speed * speed).max(40.0);
                to * maths::atan(wheelbase * bend) / car.setup.max_steer
            };
            match what {
                Dodge::Brakes(to) => {
                    (input.throttle, input.brake) = (0.0, 1.0);
                    input.steer += steers(to, 0.3 * SWERVE);
                }
                // (Across, and straight again.)
                Dodge::Swerves(to) => {
                    let back = if until - time < 0.4 * DODGES {
                        -0.7
                    } else {
                        1.0
                    };
                    input.steer += steers(to * back, SWERVE);
                }
            }
            input.steer = input.steer.clamp(-1.0, 1.0);
            if time >= until {
                dodge = None;
            }
        }
        input
    })
}

/// How soon a hunter can be at each junction (s).
fn danger(net: &Net, pace: &Pace, hunters: &[Other]) -> Vec<f32> {
    let mut danger = vec![f32::INFINITY; net.graph.nodes.len()];
    for hunter in hunters {
        let Some(beside) = net.nearest(hunter.at) else {
            continue;
        };
        let begins = [true, false].map(|forward| {
            let leg = Leg {
                stretch: beside.on.stretch,
                forward,
            };
            let faces = net.way(leg, beside.on.s).dot(hunter.forward) > 0.0;
            (leg, beside.on.s, if faces { 0.0 } else { 3.0 })
        });
        let reach = Reach::new(net, pace, begins.to_vec(), |_, time| time < 60.0);
        for (leg, time) in reach.ends() {
            let node = &mut danger[net.graph.end(leg) as usize];
            *node = node.min(time);
        }
    }
    danger
}

/// How long it stays ahead of them along `route`, on its first leg at `s` (s).
fn lasts(net: &Net, pace: &Pace, danger: &[f32], route: &[Leg], s: f32) -> f32 {
    let mut time = 0.0;
    for (k, &leg) in route.iter().enumerate() {
        let rest = if k == 0 {
            left_of(net, leg, s)
        } else {
            length(net, leg)
        };
        let end = time + pace.time_along(net, &[leg], 0.0, rest.min(length(net, leg)));
        if danger[net.graph.end(leg) as usize] < end + 0.5 {
            return time;
        }
        time = end;
    }
    time
}

/// The way that keeps it farthest ahead of them, by chance among the good ones; never through `not`.
fn safest(
    net: &Net,
    pace: &Pace,
    (danger, leads_on): (&[f32], &[bool]),
    dice: &mut Dice,
    (leg, s, not): (Leg, f32, Option<Leg>),
) -> Option<Vec<Leg>> {
    // (Round only where it must: it's by slow moves.)
    let round = net.turning_round(leg) + ROUND;
    let begins = vec![(leg, s, 0.0), (back(leg), s, round)];
    let hand = |leg: Leg, time: f32| danger[net.graph.end(leg) as usize] - time;
    // (In a dead end already, by the start or by turning round there: out of it, whichever way.)
    let inside = !leads_on[leg.stretch as usize];
    let open = |leg: Leg| Some(leg) != not && (inside || leads_on[leg.stretch as usize]);
    // (None it's ahead of them on, one starting level with it say: it runs for it all the same.)
    let mut best: Option<(f32, Vec<Leg>)> = None;
    for ahead in [0.7, f32::NEG_INFINITY] {
        let mine = Reach::new(net, pace, begins.clone(), |leg, time| {
            time < 45.0 && hand(leg, time) > ahead && open(leg)
        });
        for (leg, time) in mine
            .ends()
            .filter(|(leg, _)| leads_on[leg.stretch as usize])
        {
            let ways = (net.onwards(leg)).filter(|on| leads_on[on.stretch as usize]);
            let worth =
                time.min(35.0) + hand(leg, time).min(15.0) + 2.0 * ways.count().min(3) as f32;
            let worth = worth + 6.0 * dice.roll();
            if best.as_ref().is_none_or(|best| worth > best.0) {
                best = Some((worth, mine.way(leg)));
            }
        }
        if best.is_some() {
            break;
        }
    }
    best.map(|(_, way)| way)
}

fn length(net: &Net, leg: Leg) -> f32 {
    net.graph.stretches[leg.stretch as usize].length()
}

/// How far it is to the end of `leg` from `s` along its stretch (m).
fn left_of(net: &Net, leg: Leg, s: f32) -> f32 {
    if leg.forward { length(net, leg) - s } else { s }
}
