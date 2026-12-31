//! How AI cars play Infected, clean and infected (what it shares with the hunt: `chase`):
//!
//! - Nobody infected yet: each to a place far from the others with several ways out (`spread`).
//!   Among places and ways nearly as good as the best the round's seed decides (`LIKED`).
//! - Clean: it gets away as the hunted of a hunt does (`hunted`: `Board::escape`), where the most
//!   road is open to it and never into a dead end if there's another way; while nobody infected is
//!   within `CALM` of it, it stands where it is, or goes to stand somewhere better, not in a dead end nor a
//!   pocket of the map with one way in.
//! - Infected: each clean car is expected to flee where it's safe (`flight`). A chaser goes to where it first
//!   meets it there, or is the least late (`meets`). Chasers share the clean cars out by that time,
//!   the next one on the same car against the way it has left with the others after it, so they come
//!   from several sides. It changes its mind only for something clearly better (`KEEP`).

use bevy::prelude::*;

use super::chase::*;
use super::net::Reach;
use crate::net::protocol::PlayerId;
use crate::road_graph::OnRoad;

/// Clean, with nobody infected nearer than this (s), it stands.
const CALM: f32 = 18.0;
/// Standing, it goes somewhere else only if that's worth so much more (s).
const BETTER: f32 = 6.0;
/// Each chaser on a clean car already makes it so much less worth going after (s), being after it
/// already so much more.
const SHARED: f32 = 7.0;
const KEEP: f32 = 4.0;

impl Board {
    /// What the AI cars of a round of Infected do, `left` seconds until the first is infected.
    pub(super) fn infected(&self, left: f32) -> Plans {
        let net = &*self.ground.net;
        let placed = self.places();
        let reach: Vec<Option<Reach>> = (self.cars.iter().zip(&placed))
            .map(|((_, pace), placed)| {
                let begins = placed.as_ref()?.begins.clone();
                Some(Reach::new(net, pace, begins, |_, _| true))
            })
            .collect();
        let mut plans = Plans::default();
        let infected: Vec<usize> = (0..self.cars.len())
            .filter(|&i| self.cars[i].0.chases)
            .collect();
        if infected.is_empty() {
            self.spread(&placed, &reach, left, &mut plans);
            return plans;
        }
        let chasers: Vec<&Reach> = infected.iter().filter_map(|&i| reach[i].as_ref()).collect();
        let danger = self.danger(&chasers);
        let hunters: Vec<_> = (infected.iter())
            .filter_map(|&k| {
                let along = self.along(&self.cars[k].0, placed[k].as_ref()?);
                Some((reach[k].as_ref()?, &*self.cars[k].1, along))
            })
            .collect();
        // The clean AI cars, one after the other: each keeps away from where the others go.
        let mut goals: Vec<(PlayerId, Vec2)> = (self.cars.iter())
            .filter(|(seen, _)| !seen.chases)
            .map(|(seen, _)| (seen.id, seen.car.at))
            .collect();
        for (i, (seen, pace)) in self.cars.iter().enumerate() {
            if seen.chases || !seen.ai {
                continue;
            }
            let Some(at) = &placed[i] else {
                continue;
            };
            let soon = (chasers.iter().zip(&infected))
                .map(|(reach, &k)| reach.at(net, &self.cars[k].1, at.on))
                .fold(f32::INFINITY, f32::min);
            let others: Vec<Vec2> = (goals.iter())
                .filter(|(id, _)| *id != seen.id)
                .map(|(_, at)| *at)
                .collect();
            let calm = soon > CALM;
            let flight = self.flight(seen, pace, at, &danger, &others, LIKED);
            let here = self.worth_here(at, soon, seen.car.at, &others);
            let escape = (!calm)
                .then(|| self.escape((seen, pace, at), &hunters, 0.0, true))
                .flatten();
            let plan = match (escape, flight) {
                (Some(escape), _) => escape,
                (_, Some(flight)) if !calm => Plan::Flee(flight.legs),
                (_, Some(flight)) if flight.worth > here + BETTER => {
                    Plan::Stand(self.short_of(*flight.legs.last().unwrap()))
                }
                _ => match self.plans.get(&seen.id) {
                    Some(Plan::Stand(at)) => Plan::Stand(*at),
                    _ => Plan::Stand(self.pulls_up(seen, at)),
                },
            };
            let goal = match &plan {
                Plan::Stand(at) => *at,
                Plan::Flee(legs) | Plan::Escape { legs, .. } => self.end(*legs.last().unwrap()),
                Plan::Chase { by, .. } | Plan::Press { by, .. } => *by,
            };
            if let Some(mine) = goals.iter_mut().find(|(id, _)| *id == seen.id) {
                mine.1 = goal;
            }
            plans.insert(seen.id, plan);
        }
        self.chase(&placed, &reach, &infected, &mut plans);
        plans
    }

    /// What standing where it is is worth.
    fn worth_here(&self, at: &Placed, soon: f32, p: Vec2, others: &[Vec2]) -> f32 {
        let leads = self.ground.leads_on[at.on.stretch as usize] && at.off <= 0.0;
        soon.min(IN_HAND)
            + FAR * soon.min(LONG)
            + if leads { 0.0 } else { DEAD_END / 2.0 }
            + self.shut_in(at.on.stretch)
            + self.crowd(p, others)
    }

    /// Nobody infected yet: each AI car far from where the others are or go.
    fn spread(
        &self,
        placed: &[Option<Placed>],
        reach: &[Option<Reach>],
        left: f32,
        plans: &mut Plans,
    ) {
        let mut goals: Vec<Vec2> = (self.cars.iter())
            .map(|(seen, _)| match self.plans.get(&seen.id) {
                Some(Plan::Stand(at)) => *at,
                _ => seen.car.at,
            })
            .collect();
        for (i, (seen, _)) in self.cars.iter().enumerate() {
            if !seen.ai || placed[i].is_none() {
                continue;
            }
            let Some(reach) = &reach[i] else {
                continue;
            };
            let worth = |at: Vec2, ways: f32| {
                // (Where the others are now counts less than where they go.)
                let near = (goals.iter().zip(&self.cars).enumerate())
                    .filter(|(k, _)| *k != i)
                    .map(|(_, (goal, (other, _)))| {
                        goal.distance(at).min(2.0 * other.car.at.distance(at))
                    })
                    .fold(f32::INFINITY, f32::min);
                near.min(500.0) / AT_SPEED + ways
            };
            // (Where it can be by then, and a while after.)
            let best = (reach.ends())
                .filter(|(_, time)| *time < left.max(5.0) + 5.0)
                .map(|(leg, time)| {
                    let worth = worth(self.end(leg), self.ways_on(leg)) - 0.05 * time;
                    (leg, worth, worth + LIKED * self.liking(leg))
                })
                .max_by(|a, b| a.2.total_cmp(&b.2));
            let Some((leg, best, _)) = best else {
                continue;
            };
            let to = match self.plans.get(&seen.id) {
                Some(Plan::Stand(at)) if worth(*at, WAY_ON) + BETTER > best => *at,
                _ => self.short_of(leg),
            };
            goals[i] = to;
            plans.insert(seen.id, Plan::Stand(to));
        }
    }

    /// The infected AI cars, each after a clean one.
    fn chase(
        &self,
        placed: &[Option<Placed>],
        reach: &[Option<Reach>],
        infected: &[usize],
        plans: &mut Plans,
    ) {
        let clean: Vec<usize> = (0..self.cars.len())
            .filter(|&i| !self.cars[i].0.chases && placed[i].is_some())
            .collect();
        // Where each clean one is expected to be, with those already after it.
        let foreseen = |c: usize, after: &[usize]| -> Vec<OnRoad> {
            let (seen, pace) = &self.cars[c];
            let at = placed[c].as_ref().unwrap();
            if seen.car.velocity.length() < 1.0 || after.is_empty() {
                return vec![at.on];
            }
            let after: Vec<&Reach> = after.iter().filter_map(|&k| reach[k].as_ref()).collect();
            let flight = self.flight(seen, pace, at, &self.danger(&after), &[], 0.0);
            flight.map_or(vec![at.on], |flight| self.points(pace, &flight))
        };
        // A player's infected car is after whoever it's soonest at.
        let mut after: Vec<Vec<usize>> = vec![Vec::new(); clean.len()];
        let soonest = |k: usize| {
            let reach = reach[k].as_ref()?;
            (0..clean.len()).min_by(|&a, &b| {
                let time = |c: usize| {
                    let on = placed[clean[c]].as_ref().unwrap().on;
                    reach.at(&self.ground.net, &self.cars[k].1, on)
                };
                time(a).total_cmp(&time(b))
            })
        };
        for &k in infected.iter().filter(|&&k| !self.cars[k].0.ai) {
            if let Some(c) = soonest(k) {
                after[c].push(k);
            }
        }
        let mut free: Vec<usize> = (infected.iter().copied())
            .filter(|&k| self.cars[k].0.ai && reach[k].is_some())
            .collect();
        while !free.is_empty() && !clean.is_empty() {
            let mut best: Option<(f32, usize, usize, Vec2)> = None;
            for (c, &whom) in clean.iter().enumerate() {
                let (target, _) = &self.cars[whom];
                for (f, &k) in free.iter().enumerate() {
                    let mut with = after[c].clone();
                    with.push(k);
                    // (Alone after it, against the way it flees from it; else the way it has left
                    // with the others.)
                    let way = foreseen(
                        whom,
                        if after[c].is_empty() {
                            &with
                        } else {
                            &after[c]
                        },
                    );
                    let (time, on) = self.meets(k, reach[k].as_ref().unwrap(), &way);
                    let kept = matches!(
                        self.plans.get(&self.cars[k].0.id),
                        Some(Plan::Chase { whom, .. }) if *whom == target.id
                    );
                    let at = placed[whom].as_ref().unwrap();
                    let cost = time + SHARED * after[c].len() as f32 + at.off.max(0.0) / OPEN
                        - if kept { KEEP } else { 0.0 };
                    if best.is_none_or(|best| cost < best.0) {
                        let by = if at.off > 0.0 || on == at.on {
                            target.car.at
                        } else {
                            self.ground.net.point(on)
                        };
                        best = Some((cost, f, c, by));
                    }
                }
            }
            let Some((_, f, c, by)) = best else {
                break;
            };
            let k = free.swap_remove(f);
            after[c].push(k);
            let whom = self.cars[clean[c]].0.id;
            plans.insert(self.cars[k].0.id, Plan::Chase { whom, by });
        }
    }
}

#[cfg(test)]
mod tests;
