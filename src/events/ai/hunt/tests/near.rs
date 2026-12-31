//! How near the hunters of a hunt come, and how each coming near ends: where the time goes.

use super::super::super::STEP;
use super::super::super::chase::tests::Field;
use super::super::super::chase::{Plan, STANDS, begins_on};
use super::super::super::net::{Begin, Net, Pace, Reach};
use crate::road_graph::Leg;
use crate::road_graph::OnRoad;
use bevy::prelude::*;
use std::sync::Arc;

/// It looks so often (steps).
const EVERY: u64 = 12;
/// How near counts (m).
pub const NEAR: [f32; 3] = [150.0, 60.0, 25.0];
/// One is come near to within `NEAR[1]`, and left again beyond this (m).
const LEFT: f32 = 100.0;
/// A place it goes to is another farther from it than this (m); one farther from the hunted than this (m) is to cut it
/// off; there within so far (m).
const ANOTHER: f32 = 90.0;
const CUTS_OFF: f32 = 150.0;
const THERE: f32 = 30.0;
/// Given up sooner than this (s) it was only thought of; standing there for so long (s) it waited.
const THOUGHT_OF: f32 = 4.0;
const WAITED: f32 = 2.0;
/// How far they're behind is looked at so long after the start (s).
const GAPS: [f32; 3] = [20.0, 60.0, 120.0];
/// So often (looks) it's asked whether they could have met it within so long (s), knowing its way.
const ASKS: usize = 50;
const WITHIN: f32 = 60.0;
/// Having passed it, it's looked at how far behind it is after so long (s).
const AFTER: f32 = 15.0;

/// How a coming near ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Caught,
    /// Past each other the other way, and away.
    Passed,
    /// It came by across its way.
    Crossed,
    /// The same way, and fell behind.
    Behind,
    /// The round was over first.
    Open,
}

/// How going to a place to cut it off ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    /// It came there with the hunter there or near.
    Met,
    /// It came there first.
    Late,
    /// It never came: the hunter stood there.
    Waited,
    /// Given up on the way there, or as soon as it was there.
    Changed,
}

/// A coming near.
struct Approach {
    began: f32,
    least: f32,
    /// How they went as they were the nearest (1 the same way, -1 against each other), and how much faster the
    /// hunter was along the hunted's way (m/s).
    same: f32,
}

/// A place gone to.
struct Goal {
    at: Vec2,
    began: f32,
    far: f32,
    there: Option<f32>,
    stood: f32,
}

#[derive(Default)]
struct Hunter {
    near: Option<Approach>,
    goal: Option<Goal>,
    /// Passed it then (s).
    passed: Option<f32>,
}

/// Where a hunter could be how soon, and how it drives.
type Could = (Reach, Arc<Pace>);

/// What's seen of a hunt.
#[derive(Default)]
pub struct Watch {
    /// Which round it is, for the lines.
    pub round: usize,
    hunters: Vec<Hunter>,
    /// When one was first so near (s).
    pub first: [Option<f32>; 3],
    /// For how long one was (s), and it was looked at in all.
    pub near: [f32; 3],
    pub time: f32,
    pub ends: Vec<End>,
    pub cuts: Vec<Cut>,
    /// How far off a hunter was as the hunted came to the place it was late at (m).
    pub late: Vec<f32>,
    /// How far behind they were `AFTER` seconds after passing it (m).
    pub lost: Vec<f32>,
    /// How long hunters stood in all (s, each), and were driven.
    pub stood: f32,
    pub drove: f32,
    /// How soon each hunter could be where the hunted is, the soonest first, at `GAPS` seconds (s).
    gaps: [Vec<f32>; 3],
    /// Where the hunted was, each time it's looked at.
    been: Vec<Option<OnRoad>>,
    /// The same of all the cars.
    each: Vec<Vec<Option<OnRoad>>>,
    /// Every `ASKS`: the look at which, and where each hunter could be how soon.
    could: Vec<(usize, Vec<Could>)>,
}

impl Watch {
    /// After each step, `on` seconds after the head start; `over`: caught.
    pub fn step(&mut self, field: &Field, on: f32, over: bool) {
        if on <= 0.0 || !over && !field.steps.is_multiple_of(EVERY) {
            return;
        }
        let tells = std::env::var("HUNT_NEAR").is_ok();
        if let Some(every) = std::env::var("HUNT_LOOK").ok().and_then(|v| v.parse().ok())
            && field.steps.is_multiple_of(every)
        {
            look(field, on, self.round);
        }
        let round = self.round;
        let time = EVERY as f32 * STEP;
        self.time += time;
        self.hunters
            .resize_with(field.all.len() - 1, Default::default);
        let prey = &field.all[0].car.body;
        let (at, theirs) = (prey.position.xz(), prey.velocity.xz());
        self.asks(field);
        for (k, at) in GAPS.into_iter().enumerate() {
            if on >= at && self.gaps[k].is_empty() {
                self.gaps[k] = gaps(field);
            }
        }
        let mut nearest = f32::INFINITY;
        for (i, (one, state)) in field.all[1..].iter().zip(&mut self.hunters).enumerate() {
            let body = &one.car.body;
            let (mine, velocity) = (body.position.xz(), body.velocity.xz());
            let far = mine.distance(at);
            nearest = nearest.min(far);
            if velocity.length() < 1.0 {
                self.stood += time;
            }
            self.drove += time;
            // Coming near.
            let same = velocity.normalize_or_zero().dot(theirs.normalize_or_zero());
            if state.near.is_none() && far < NEAR[1] {
                state.near = Some(Approach {
                    began: on,
                    least: far,
                    same,
                });
            }
            if let Some(near) = &mut state.near {
                if far < near.least {
                    (near.least, near.same) = (far, same);
                }
                let end = match () {
                    _ if over && far < 12.0 => Some(End::Caught),
                    _ if over => Some(End::Open),
                    _ if far < LEFT => None,
                    _ if near.same < -0.5 => Some(End::Passed),
                    _ if near.same < 0.5 => Some(End::Crossed),
                    _ => Some(End::Behind),
                };
                if let Some(end) = end {
                    if tells {
                        println!(
                            "NEAR {on:.0} s: round {round} #{} {end:?}, from {:.0} s, {:.0} m at the least",
                            i + 1,
                            near.began,
                            near.least
                        );
                    }
                    self.ends.push(end);
                    if end == End::Passed {
                        state.passed = Some(on);
                    }
                    state.near = None;
                }
            }
            if let Some(passed) = state.passed
                && on > passed + AFTER
            {
                self.lost.push(far);
                state.passed = None;
            }
            // Cutting it off.
            let goes = match one.player.plan() {
                Some(Plan::Chase { by, .. } | Plan::Press { by, .. }) => Some(*by),
                _ => None,
            };
            let mut ends = None;
            if let Some(goal) = &mut state.goal {
                if mine.distance(goal.at) < THERE {
                    goal.there.get_or_insert(on);
                    if velocity.length() < STANDS {
                        goal.stood += time;
                    }
                }
                ends = match () {
                    _ if at.distance(goal.at) < THERE => {
                        if far < NEAR[1] {
                            Some(Cut::Met)
                        } else {
                            self.late.push(far);
                            Some(Cut::Late)
                        }
                    }
                    _ if goes.is_some_and(|goes| goes.distance(goal.at) < ANOTHER) => None,
                    _ if goal.stood > WAITED => Some(Cut::Waited),
                    _ => Some(Cut::Changed),
                };
                if let Some(end) = ends {
                    let counts = on - goal.began > THOUGHT_OF || end != Cut::Changed;
                    if counts {
                        self.cuts.push(end);
                        if tells {
                            println!(
                                "CUT  {on:.0} s: round {round} #{} to {:.0} {end:?}, from {:.0} s, it was {:.0} m from there, there \
                                 {:.0?}, stood {:.0} s, now {far:.0} m off it, {:.0} m from there",
                                i + 1,
                                goal.at,
                                goal.began,
                                goal.far,
                                goal.there,
                                goal.stood,
                                mine.distance(goal.at),
                            );
                        }
                    }
                }
            }
            if ends.is_some() {
                state.goal = None;
            }
            if state.goal.is_none()
                && let Some(goes) = goes
                && goes.distance(at) > CUTS_OFF
            {
                state.goal = Some(Goal {
                    at: goes,
                    began: on,
                    far: goes.distance(at),
                    there: None,
                    stood: 0.0,
                });
            }
        }
        for k in 0..NEAR.len() {
            if nearest < NEAR[k] {
                self.first[k].get_or_insert(on);
                self.near[k] += time;
            }
        }
    }

    /// Keeps where they are, for `met`.
    fn asks(&mut self, field: &Field) {
        let ground = field.mind.lock().unwrap().ground().clone();
        let net = &*ground.net;
        let at = field.all[0].car.body.position.xz();
        if self.been.len().is_multiple_of(ASKS) && std::env::var("HUNT_COULD").is_ok() {
            let could = (field.all.iter())
                .filter_map(|one| {
                    let pace = field.all[1].player.roam.pace()?;
                    let begins = begins_of(net, &one.car.body)?;
                    let reach = Reach::new(net, pace, begins, |_, time| time < WITHIN + 10.0);
                    Some((reach, pace.clone()))
                })
                .collect();
            self.could.push((self.been.len(), could));
        }
        self.been.push(net.nearest(at).map(|beside| beside.on));
        self.each.push(
            (field.all.iter())
                .map(|one| net.nearest(one.car.body.position.xz()).map(|b| b.on))
                .collect(),
        );
    }

    /// Had they known its way: how soon the first could have met it each time it was asked (s; none: not within
    /// `WITHIN`), of the times there was as much of the round left.
    pub fn could(&self, net: &Net) -> Vec<Option<f32>> {
        let time = EVERY as f32 * STEP;
        let looks = (WITHIN / time) as usize;
        (self.could.iter())
            .filter(|(from, _)| from + looks < self.been.len())
            .map(|(from, could)| {
                (0..looks)
                    .step_by(5)
                    .map(|k| (k as f32 * time, self.been[from + k]))
                    .find_map(|(t, on)| {
                        let on = on?;
                        could[1..]
                            .iter()
                            .any(|(reach, pace)| reach.at(net, pace, on) <= t + 0.5)
                            .then_some(t)
                    })
            })
            .collect()
    }

    /// How long the cars were reckoned to take to where they were `after` (looks), of that time: the hunted, and the
    /// hunters.
    pub fn paced(&self, net: &Net, after: usize) -> Vec<[f32; 2]> {
        let mut all = Vec::new();
        for (from, could) in &self.could {
            let Some(then) = self.each.get(from + after) else {
                continue;
            };
            let share = |i: usize| {
                let (reach, pace) = could.get(i)?;
                let time = reach.at(net, pace, then[i]?);
                Some(time / (after as f32 * EVERY as f32 * STEP)).filter(|share| share.is_finite())
            };
            if let Some(prey) = share(0) {
                all.extend((1..could.len()).filter_map(|i| Some([prey, share(i)?])));
            }
        }
        all
    }

    pub fn count(&self, end: End) -> usize {
        self.ends.iter().filter(|e| **e == end).count()
    }

    pub fn cut(&self, end: Cut) -> usize {
        self.cuts.iter().filter(|e| **e == end).count()
    }
}

/// What several hunts had in common, in a line.
pub fn all(watches: &[&Watch]) -> String {
    let n = watches.len().max(1) as f32;
    let time: f32 = watches.iter().map(|w| w.time).sum();
    let first = [0, 1, 2].map(|k| {
        let mut times: Vec<f32> = watches
            .iter()
            .map(|w| w.first[k].unwrap_or(f32::INFINITY))
            .collect();
        times.sort_by(f32::total_cmp);
        times[times.len() / 2]
    });
    let never = [0, 1, 2].map(|k| watches.iter().filter(|w| w.first[k].is_none()).count());
    let share = [0, 1, 2].map(|k| 100.0 * watches.iter().map(|w| w.near[k]).sum::<f32>() / time);
    let ends = [
        End::Caught,
        End::Passed,
        End::Crossed,
        End::Behind,
        End::Open,
    ]
    .map(|end| {
        let count = watches.iter().map(|w| w.count(end)).sum::<usize>();
        format!("{end:?} {count}")
    });
    let cuts = [Cut::Met, Cut::Late, Cut::Waited, Cut::Changed].map(|cut| {
        let count = watches.iter().map(|w| w.cut(cut)).sum::<usize>();
        format!("{cut:?} {count}")
    });
    let mean = |of: fn(&Watch) -> &[f32]| {
        let all: Vec<f32> = watches.iter().flat_map(|w| of(w)).copied().collect();
        all.iter().sum::<f32>() / all.len().max(1) as f32
    };
    let stood = watches.iter().map(|w| w.stood).sum::<f32>();
    let drove = watches.iter().map(|w| w.drove).sum::<f32>();
    let near = watches.iter().map(|w| w.ends.len()).sum::<usize>();
    let could = could(watches);
    // (The first and the last of them, the median of the rounds not over yet.)
    let gaps = [0, 1, 2].map(|k| {
        let of = |pick: fn(&Vec<f32>) -> Option<&f32>| {
            let mut all: Vec<f32> = watches
                .iter()
                .filter_map(|w| pick(&w.gaps[k]).copied())
                .collect();
            all.sort_by(f32::total_cmp);
            all.get(all.len() / 2).copied().unwrap_or(0.0)
        };
        [of(|gaps| gaps.first()), of(|gaps| gaps.last())]
    });
    format!(
        "behind it by {gaps:.0?} s (the first, the last) after {GAPS:.0?}; {could}within {NEAR:.0?} m first after {first:.0?} s (the median), never in {never:?}, for {share:.0?} % of the time; \
         {:.1} times near a round, {:.2} a minute: {}; {:.0} m behind {AFTER:.0} s after passing; cutting off: {}, {:.0} m \
         off when late; stood {:.0} % of the time",
        near as f32 / n,
        near as f32 / (time / 60.0),
        ends.join(" "),
        mean(|w| &w.lost),
        cuts.join(" "),
        mean(|w| &w.late),
        100.0 * stood / drove.max(1.0),
    )
}

/// How soon each hunter could be where the hunted is (s), the soonest first.
fn gaps(field: &Field) -> Vec<f32> {
    let ground = field.mind.lock().unwrap().ground().clone();
    let net = &*ground.net;
    let at = field.all[0].car.body.position.xz();
    let Some(there) = net.nearest(at) else {
        return Vec::new();
    };
    let mut gaps: Vec<f32> = (field.all[1..].iter())
        .filter_map(|one| {
            let pace = field.all[1].player.roam.pace()?;
            let begins = begins_of(net, &one.car.body)?;
            Some(Reach::new(net, pace, begins, |_, time| time < 150.0).at(net, pace, there.on))
        })
        .collect();
    gaps.sort_by(f32::total_cmp);
    gaps
}

/// How a car can go on from where it is.
fn begins_of(net: &Net, body: &crate::physics::rigid_body::RigidBody) -> Option<Vec<Begin>> {
    let beside = net.nearest(body.position.xz())?;
    let mut leg = Leg {
        stretch: beside.on.stretch,
        forward: true,
    };
    let faces = (body.rotation * Vec3::NEG_Z).xz();
    leg.forward = net.way(leg, beside.on.s).dot(faces) > 0.0;
    Some(begins_on(net, body.velocity.length(), (leg, beside.on.s)))
}

/// Prints where each is: the hunted, how fast it goes and along what, and for each hunter how far it is from it and how
/// soon it'd be there over the roads, and the place it goes to: how far that is from the hunted, and how soon each is
/// there.
fn look(field: &Field, on: f32, round: usize) {
    let ground = field.mind.lock().unwrap().ground().clone();
    let net = &*ground.net;
    let reach = |i: usize| {
        let body = &field.all[i].car.body;
        let pace = field.all[1].player.roam.pace()?;
        let begins = begins_of(net, body)?;
        let (leg, beside) = (begins[0].0, net.nearest(body.position.xz())?);
        Some((
            Reach::new(net, pace, begins, |_, time| time < 150.0),
            beside,
            pace,
            leg,
        ))
    };
    let Some((prey, there, _, leg)) = reach(0) else {
        return;
    };
    let body = &field.all[0].car.body;
    let at = body.position.xz();
    let mut line = format!(
        "LOOK {round} {on:3.0} s: at {at:.0} {:2.0} m/s on {}{}",
        body.velocity.length(),
        leg.stretch,
        if leg.forward { "+" } else { "-" }
    );
    for (i, one) in field.all.iter().enumerate().skip(1) {
        let Some((mine, _, pace, _)) = reach(i) else {
            continue;
        };
        let body = &one.car.body;
        let me = body.position.xz();
        line += &format!(
            " | #{i} {:4.0} m {:3.0} s {:2.0} m/s {}",
            me.distance(at),
            mine.at(net, pace, there.on),
            body.velocity.length(),
            one.player.roam.does().chars().take(12).collect::<String>(),
        );
        if let Some(Plan::Chase { by, .. } | Plan::Press { by, .. }) = one.player.plan()
            && let Some(goal) = net.nearest(*by)
        {
            line += &format!(
                " to {by:.0}: {:.0} m on, it {:.0} s, me {:.0} s",
                by.distance(at),
                prey.at(net, pace, goal.on),
                mine.at(net, pace, goal.on)
            );
        }
    }
    println!("{line}");
}

/// Out of all the times it was asked (`HUNT_COULD=1`): how often one could have met it within so long.
fn could(watches: &[&Watch]) -> String {
    let (_, net) = super::super::super::roam::tests::gerach();
    let all: Vec<Option<f32>> = watches.iter().flat_map(|w| w.could(&net)).collect();
    if all.is_empty() {
        return String::new();
    }
    let share = [10.0, 20.0, 40.0, 60.0].map(|most| {
        let met = all.iter().flatten().filter(|t| **t <= most).count();
        100 * met / all.len()
    });
    let paced: Vec<[f32; 2]> = watches.iter().flat_map(|w| w.paced(&net, 200)).collect();
    let half = [0, 1].map(|k| {
        let mut shares: Vec<f32> = paced.iter().map(|p| p[k]).collect();
        shares.sort_by(f32::total_cmp);
        [0.25, 0.5, 0.75].map(|at| shares[(shares.len() as f32 * at) as usize])
    });
    format!(
        "reckoned for 20 s: {half:.2?}; could have met it within 10, 20, 40, 60 s {share:?} % of {} times; ",
        all.len()
    )
}
