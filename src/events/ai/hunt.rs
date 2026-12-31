//! How AI hunters play the car hunt (what they share with Infected: `chase`; the hunted: `hunted`). They know what's on
//! the map: where the hunted and everyone else is.
//!
//! - The hunted's ways on are foreseen as a tree of legs (`Foreseen`), each as likely as its road is
//!   to be taken (straight on, wide, leading on), for `HORIZON`.
//! - The soonest at the hunted goes after it directly, aiming ahead of it. Each of the
//!   others goes where it cuts off the most of the ways on (`Board::cut_off`): a place it's at before the
//!   hunted, the sooner the better; what one cuts off is worth nothing to the next, so they come
//!   from different sides. One far behind so takes another road rather than trailing along, the
//!   only one too (`HOPELESS`). It keeps to its place unless another's worth more (`KEPT`).
//! - Coming at it from the front, two come one behind the other (`front`).
//! - They leave the parking lot they start on one after the other (`queue`).
//! - Off the road farther than they may go (`Board::reached`), they wait at the places on the roads
//!   where it can come back (`wait`), each at its own.
//! - Where only stopping it counts, those near it box it in (`Station`, `Player::press`): one ahead
//!   slowing down, one behind, the others beside. With another near enough to use it, one hits it first, as
//!   hard as it can (`Board::hits`, `Aim::Hit`), its own engine or not; one alone pushes it about (`Aim::Push`) or
//!   its tail round. Once it's slow, they hold it (`hold`).

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::Other;
use super::attack::{Able, Aim};
use super::chase::*;
use super::hold::{self, Hold};
use super::manoeuvre::{Pose, Shape, entries};
use super::net::{Pace, Reach, back};
use super::roam::Desk;
use super::verge::laid;
use crate::car::{Car, DriverInput};
use crate::maths;
use crate::net::protocol::PlayerId;
use crate::road_graph::{Leg, OnRoad};

/// The hunted's ways on are looked at for so long (s), in so many legs at most, those at least
/// this likely.
const HORIZON: f32 = 110.0;
const LEGS: usize = 800;
const LIKELY: f32 = 0.004;
/// How likely one at speed goes on the way it goes.
const GOES_ON: f32 = 0.96;
/// Places to cut it off are this far apart along a leg at most (m).
const EVERY: f32 = 120.0;
/// Cutting it off so much later is worth a third (s); so is being later than it by so much.
const SOONER: f32 = 50.0;
const TOO_LATE: f32 = 2.5;
/// The place it goes to already (within so far, m) is worth so much more.
const KEPT: f32 = 1.4;
const SAME: f32 = 90.0;
/// About each part of the map so big (m) a hunter likes its places so much more or less by the round's
/// chance: of those nearly as good as the best (no less than this much of it) another in another round.
const PART: f32 = 300.0;
const NEARLY: f32 = 0.92;
/// The one soonest at the hunted stays that unless another is so much sooner (s).
const FOLLOWS: f32 = 2.5;
/// Farther behind than this (s) the follower cuts it off too if that's worth at least this.
const HOPELESS: f32 = 10.0;
const WORTH: f32 = 0.12;
/// A player's hunter this near the hunted (s) follows it: none of them has to.
const THEIRS: f32 = 4.0;
/// It aims at least so long ahead of the hunted (s).
const LEADS: usize = 2;
/// How far a hunter looks for ways: so long, and so long for each metre to the hunted (s).
const LOOKS_FOR: f32 = 120.0;
const PER_METRE: f32 = 0.09;

/// Places to wait for it are so far from each other (m), looked for so far round it.
const BESIDE: f32 = 45.0;
const ROUND: [f32; 3] = [120.0, 250.0, 500.0];
/// It goes on waiting where it does unless another place is this much nearer (m).
const NEARER: f32 = 25.0;

/// Those within this of the hunted (m) box it in.
const NEAR: f32 = 60.0;

/// Off the road it's stopped by those within this of it (m), where others would wait.
const STAYS: f32 = 25.0;

/// One hits it hard that's there within so long (s), so much faster than it (m/s, across its way or against it),
/// once another can be there so soon after it (s), or is within so far (m).
const HITS_IN: f32 = 4.0;
const HARD: f32 = 13.0;
const USES: f32 = 4.0;
const THERE: f32 = 14.0;

/// On the lot one goes once it's so long behind the one before it (s, those within so far, m, count);
/// all go so long after the start for each of them (s).
const BEHIND: f32 = 1.2;
const NEXT: f32 = 60.0;
const TURN: f32 = 4.0;

/// Where a hunter's to be about the hunted, to stop it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Station {
    /// The only one there.
    Alone,
    /// Into it as hard as it can: others are near enough to use it.
    Hits,
    /// Ahead, slowing down.
    Front,
    Rear,
    /// Beside it: on its left or not.
    Side(bool),
}

/// A leg the hunted may take.
struct Way {
    leg: Leg,
    /// From where along it to where (m), and when (s).
    from: f32,
    to: f32,
    starts: f32,
    ends: f32,
    likely: f32,
    before: Option<usize>,
}

/// The hunted's ways on, each after the one it's come to by.
struct Foreseen(Vec<Way>);

impl Foreseen {
    fn new(board: &Board, pace: &Pace, seen: &Seen, at: &Placed) -> Self {
        let net = &*board.ground.net;
        let speed = seen.car.velocity.length();
        let mut ways: Vec<Way> = Vec::new();
        let first = if speed > STANDS && at.begins.len() > 1 {
            [GOES_ON, 1.0 - GOES_ON]
        } else {
            [1.0 / at.begins.len() as f32; 2]
        };
        let to = |leg: Leg| if leg.forward { board.length(leg) } else { 0.0 };
        for (&(leg, from, starts), likely) in at.begins.iter().zip(first) {
            ways.push(Way {
                leg,
                from,
                to: to(leg),
                starts,
                ends: starts + pace.time_along(net, &[leg], from, to(leg)),
                likely,
                before: None,
            });
        }
        // (The likeliest that aren't gone on from yet, until there are enough.)
        let mut open: Vec<usize> = (0..ways.len()).collect();
        while ways.len() < LEGS {
            let Some((at, _)) = (open.iter().enumerate())
                .max_by(|a, b| ways[*a.1].likely.total_cmp(&ways[*b.1].likely))
            else {
                break;
            };
            let i = open.swap_remove(at);
            let (leg, ends, likely) = (ways[i].leg, ways[i].ends, ways[i].likely);
            if ends > HORIZON {
                continue;
            }
            let on = net.way(leg, to(leg));
            let mut next: Vec<(Leg, f32)> = (net.onwards(leg))
                .filter(|&next| next != back(leg))
                .map(|next| {
                    let begin = if next.forward {
                        0.0
                    } else {
                        board.length(next)
                    };
                    let straight = (1.0 + net.way(next, begin).dot(on)) / 2.0;
                    let road = OnRoad {
                        stretch: next.stretch,
                        s: board.length(next) / 2.0,
                    };
                    let mut weight =
                        (0.25 + straight * straight) * (net.width(road) / 6.0).min(1.0);
                    if !board.ground.leads_on[next.stretch as usize] {
                        weight *= 0.15;
                    }
                    if net.wrong_way(next) {
                        weight *= 0.1;
                    }
                    (next, weight)
                })
                .collect();
            next.push((back(leg), 0.05));
            let sum: f32 = next.iter().map(|(_, weight)| weight).sum();
            for (next, weight) in next {
                let likely = likely * weight / sum;
                if likely < LIKELY {
                    continue;
                }
                let from = if next.forward {
                    0.0
                } else {
                    board.length(next)
                };
                let starts = ends + pace.turn_time(net, leg, next);
                open.push(ways.len());
                ways.push(Way {
                    leg: next,
                    from,
                    to: to(next),
                    starts,
                    ends: starts + pace.time_along(net, &[next], from, to(next)),
                    likely,
                    before: Some(i),
                });
            }
        }
        Self(ways)
    }

    /// Where it is every second along its likeliest way.
    fn points(&self) -> Vec<OnRoad> {
        let mut points = Vec::new();
        let mut on = (0..self.0.len())
            .filter(|&i| self.0[i].before.is_none())
            .max_by(|&a, &b| self.0[a].likely.total_cmp(&self.0[b].likely));
        while let Some(i) = on
            && points.len() < FORESEEN
        {
            let way = &self.0[i];
            while points.len() < FORESEEN && (points.len() as f32) < way.ends {
                points.push(way.at(points.len() as f32));
            }
            on = (i + 1..self.0.len())
                .filter(|&k| self.0[k].before == Some(i))
                .max_by(|&a, &b| self.0[a].likely.total_cmp(&self.0[b].likely));
        }
        if points.is_empty() {
            points.extend(self.0.first().map(|way| way.at(0.0)));
        }
        points
    }

    /// Someone's at a place its ways lead by (`by`: which, and the chance of having it there): it's
    /// that much less likely anywhere beyond, and that much less is left to cut off before.
    fn cut(&mut self, by: &[(usize, f32)]) {
        // (What's left of each way's chance, by those before it.)
        let mut left = vec![1.0; self.0.len()];
        for &(i, chance) in by {
            left[i] = 1.0 - chance;
        }
        let mut gone = vec![0.0; self.0.len()];
        for i in 0..self.0.len() {
            if let Some(before) = self.0[i].before {
                left[i] *= left[before];
            }
        }
        for &(i, chance) in by {
            let before = self.0[i].before.map_or(1.0, |before| left[before]);
            gone[i] += self.0[i].likely * before * chance;
        }
        for i in (0..self.0.len()).rev() {
            if let Some(before) = self.0[i].before {
                gone[before] += gone[i];
            }
        }
        for (i, way) in self.0.iter_mut().enumerate() {
            let before = way.before.map_or(1.0, |before| left[before]);
            way.likely = (way.likely * before - gone[i]).max(0.0);
        }
    }

    /// The places where it can be cut off: at the junctions its ways lead to, and every so far along
    /// them, each with those that lead by it and when.
    fn places(&self, board: &Board) -> Vec<Place> {
        let graph = &board.ground.net.graph;
        let mut at: HashMap<(u32, u32, u32), usize> = HashMap::default();
        let mut places: Vec<Place> = Vec::new();
        for (i, way) in self.0.iter().enumerate() {
            // (The same places each time, so where one goes doesn't slide along.)
            let length = board.length(way.leg);
            let count = (length / EVERY).ceil().max(1.0) as u32;
            for j in 0..=count {
                let s = length * j as f32 / count as f32;
                let ahead = if way.leg.forward {
                    s - way.from
                } else {
                    way.from - s
                };
                let begins = if way.leg.forward { j == 0 } else { j == count };
                // (Where a leg begins is where the one before it ends.)
                if ahead < 0.0 || begins && way.before.is_some() {
                    continue;
                }
                let ends = if way.leg.forward { j == count } else { j == 0 };
                let key = if ends {
                    (u32::MAX, u32::MAX, graph.end(way.leg))
                } else {
                    (way.leg.stretch, j, 0)
                };
                let on = OnRoad {
                    stretch: way.leg.stretch,
                    s,
                };
                let k = *at.entry(key).or_insert_with(|| {
                    places.push(Place {
                        on,
                        at: board.ground.net.point(on),
                        by: Vec::new(),
                    });
                    places.len() - 1
                });
                places[k].by.push((i, way.starts + pace_part(way, ahead)));
            }
        }
        places
    }
}

/// Where the hunted can be cut off: the ways by which it comes there, and when (s).
struct Place {
    on: OnRoad,
    at: Vec2,
    by: Vec<(usize, f32)>,
}

impl Way {
    /// Where on it the hunted is at `time` (s).
    fn at(&self, time: f32) -> OnRoad {
        let share = (time - self.starts) / (self.ends - self.starts).max(1e-3);
        OnRoad {
            stretch: self.leg.stretch,
            s: self.from + (self.to - self.from) * share.clamp(0.0, 1.0),
        }
    }
}

/// How likely a hunter `late` (s) at a place gets the hunted there.
fn in_time(late: f32) -> f32 {
    maths::exp(-(late + 0.5).max(0.0) / TOO_LATE)
}

/// What going there is worth all the same: it's nearer to where the hunted may turn to.
fn draws(late: f32) -> f32 {
    let late = (late + 0.5).max(0.0) / TOO_LATE;
    1.0 / (1.0 + late * late)
}

impl Board {
    /// What the AI hunters do, `since` the head start's end (s); `tag`: a touch is enough.
    pub(super) fn hunt(&self, tag: bool, since: f32) -> Plans {
        let mut plans = Plans::default();
        let net = &*self.ground.net;
        let placed = self.places();
        let Some(prey) = (0..self.cars.len()).find(|&i| !self.cars[i].0.chases) else {
            return plans;
        };
        let (seen, pace) = &self.cars[prey];
        let Some(at) = &placed[prey] else {
            return plans;
        };
        let reach: Vec<Option<Reach>> = (self.cars.iter().zip(&placed))
            .map(|((car, pace), placed)| {
                let begins = (placed.as_ref().filter(|_| car.chases))?.begins.clone();
                let long = LOOKS_FOR + PER_METRE * car.car.at.distance(seen.car.at);
                Some(Reach::new(net, pace, begins, |_, time| time < long))
            })
            .collect();
        // (An AI car that's hunted: away from them all.)
        #[cfg(test)]
        let ai = seen.ai && !self.simple;
        #[cfg(not(test))]
        let ai = seen.ai;
        if ai {
            let hunters: Vec<_> = (reach.iter().zip(&self.cars).zip(&placed))
                .filter_map(|((reach, (seen, pace)), placed)| {
                    Some((reach.as_ref()?, &**pace, self.along(seen, placed.as_ref()?)))
                })
                .collect();
            let escape = self.escape((seen, pace, at), &hunters, since, tag);
            plans.extend(escape.map(|plan| (seen.id, plan)));
        }
        // (The way Infected's clean ones flee, to compare with.)
        #[cfg(test)]
        if seen.ai && self.simple {
            let hunters: Vec<&Reach> = reach.iter().flatten().collect();
            let flight = self.flight(seen, pace, at, &self.danger(&hunters), &[], 0.0);
            plans.extend(flight.map(|flight| (seen.id, Plan::Flee(flight.legs))));
        }
        let mut free: Vec<usize> = (0..self.cars.len())
            .filter(|&k| self.cars[k].0.ai && reach[k].is_some())
            .collect();
        let gap = |k: usize| {
            let there = reach[k]
                .as_ref()
                .map(|reach| reach.at(net, &self.cars[k].1, at.on));
            there.unwrap_or(f32::INFINITY)
        };
        if !self.reached(seen, at) {
            // (Those by it already stay with it, to stop it.)
            if !tag {
                let by = |k: &usize| self.cars[*k].0.car.at.distance(seen.car.at) < STAYS;
                for &k in free.iter().filter(|k| by(k)) {
                    let (whom, by) = (seen.id, seen.car.at);
                    plans.insert(self.cars[k].0.id, Plan::Chase { whom, by });
                }
                free.retain(|k| !by(k));
                self.stations(seen, &mut plans);
            }
            self.wait(seen, free, &reach, &mut plans);
            self.queue(since, gap, &mut plans);
            return plans;
        }
        let mut ways = Foreseen::new(self, pace, seen, at);
        let points = ways.points();
        let places = ways.places(self);
        let stands = seen.car.velocity.length() < STANDS;
        let after = |k: usize, plans: &mut Plans| {
            let by = if stands || at.off > 0.0 {
                seen.car.at
            } else {
                // (Behind it for ever, it's ahead of it that it aims all the same.)
                let (_, on) = self.meets(k, reach[k].as_ref().unwrap(), &points);
                let least = points[LEADS.min(points.len() - 1)];
                net.point(
                    if on == points[0] || on == points[1.min(points.len() - 1)] {
                        least
                    } else {
                        on
                    },
                )
            };
            let whom = seen.id;
            plans.insert(self.cars[k].0.id, Plan::Chase { whom, by });
        };
        // Who follows it: the one that does already, unless another's much sooner there.
        let theirs = (0..self.cars.len())
            .filter(|&k| self.cars[k].0.chases && !self.cars[k].0.ai)
            .map(gap)
            .fold(f32::INFINITY, f32::min);
        let follows = |k: usize| {
            matches!(self.plans.get(&self.cars[k].0.id),
                Some(Plan::Chase { by, .. } | Plan::Press { by, .. }) if by.distance(seen.car.at) < SAME)
        };
        let direct = match () {
            // (Standing, it's touched by whoever gets at it.)
            _ if stands => 2,
            _ if theirs < THEIRS => 0,
            _ => 1,
        };
        for _ in 0..direct {
            let soonest = (free.iter().enumerate())
                .map(|(f, &k)| (gap(k) - if follows(k) { FOLLOWS } else { 0.0 }, f))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, f)) = soonest else {
                break;
            };
            let k = free[f];
            if gap(k) > HOPELESS
                && !stands
                && self
                    .cut_off(k, &reach, (&ways, &places))
                    .is_some_and(|cut| cut.worth > WORTH)
            {
                break;
            }
            free.swap_remove(f);
            after(k, &mut plans);
        }
        // The others, the best place first.
        while !free.is_empty() {
            let best = (free.iter().enumerate())
                .filter_map(|(f, &k)| Some((f, self.cut_off(k, &reach, (&ways, &places))?)))
                .max_by(|a, b| a.1.worth.total_cmp(&b.1.worth));
            let Some((f, cut)) = best else {
                break;
            };
            let k = free.swap_remove(f);
            ways.cut(&cut.by);
            let (whom, by) = (seen.id, cut.at);
            plans.insert(self.cars[k].0.id, Plan::Chase { whom, by });
        }
        for k in free {
            after(k, &mut plans);
        }
        if !tag {
            self.stations(seen, &mut plans);
        }
        self.queue(since, gap, &mut plans);
        plans
    }

    /// Leaving the lot, `since` the start (s): the nearest the way out (`gap`) first, the others
    /// stand until they're behind it. All at once they'd meet abreast where the lot's lanes do.
    fn queue(&self, since: f32, gap: impl Fn(usize) -> f32, plans: &mut Plans) {
        let mut hunters: Vec<(f32, usize)> = (0..self.cars.len())
            .filter(|&k| self.cars[k].0.chases && self.cars[k].0.ai)
            .map(|k| (gap(k), k))
            .collect();
        if since > TURN * hunters.len() as f32 {
            return;
        }
        hunters.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (i, &(time, k)) in hunters.iter().enumerate() {
            let car = &self.cars[k].0;
            let on_lot = self.ground.net.terrain.lot_at(car.car.at).is_some();
            let close = |&(before, j): &(f32, usize)| {
                time - before < BEHIND && self.cars[j].0.car.at.distance(car.car.at) < NEXT
            };
            if on_lot && car.car.velocity.length() < STANDS && hunters[..i].iter().any(close) {
                plans.insert(car.id, Plan::Stand(car.car.at));
            }
        }
    }

    /// Whether the hunters may go all the way to the hunted: on the roads, a parking lot, or no
    /// more than the last metres off them.
    fn reached(&self, seen: &Seen, at: &Placed) -> bool {
        let net = &*self.ground.net;
        let p = seen.car.at;
        if at.off <= 0.0 || net.terrain.lot_at(p).is_some() {
            return true;
        }
        // (Crossing a verge or a field at speed, it's come to where it goes back to the road.)
        entries(net, p, seen.car.half_width).iter().any(|entry| {
            let mut off = 0.0;
            for pair in entry.apron.windows(2) {
                let ground = net.terrain.ground(pair[1].x, pair[1].y, f32::INFINITY);
                if !laid(ground.surface) && net.terrain.lot_at(pair[1]).is_none() {
                    off += pair[0].distance(pair[1]);
                }
            }
            !entry.apron.is_empty() && off < OFF_ROAD
        })
    }

    /// The hunted out of reach: each hunter to a place of its own where it can come back.
    fn wait(&self, seen: &Seen, mut free: Vec<usize>, reach: &[Option<Reach>], plans: &mut Plans) {
        let net = &*self.ground.net;
        let p = seen.car.at + seen.car.velocity;
        // The places, the nearest first: on each road about there the nearest, and along it.
        let mut places: Vec<(f32, Vec2, OnRoad)> = Vec::new();
        for far in ROUND {
            places.clear();
            for beside in net.near(p, far) {
                if !net.core(beside.on.stretch) {
                    continue;
                }
                let length = net.graph.stretches[beside.on.stretch as usize].length();
                for i in -3i32..=3 {
                    let s = beside.on.s + i as f32 * BESIDE;
                    if (0.0..=length).contains(&s) {
                        let on = OnRoad {
                            stretch: beside.on.stretch,
                            s,
                        };
                        let at = net.point(on);
                        places.push((at.distance(p), at, on));
                    }
                }
            }
            if places.len() >= 3 * free.len() {
                break;
            }
        }
        places.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut taken: Vec<Vec2> = Vec::new();
        // Those that wait near enough stay.
        free.retain(|&k| {
            let id = self.cars[k].0.id;
            let Some(&Plan::Stand(at)) = self.plans.get(&id) else {
                return true;
            };
            let clear = |q: &Vec2| taken.iter().all(|t| t.distance(*q) > BESIDE * 0.8);
            let best = places
                .iter()
                .find(|(_, q, _)| clear(q))
                .map(|place| place.0);
            if clear(&at) && best.is_some_and(|best| at.distance(p) < best + NEARER) {
                taken.push(at);
                plans.insert(id, Plan::Stand(at));
                return false;
            }
            true
        });
        for (_, at, on) in &places {
            if free.is_empty() {
                break;
            }
            if taken.iter().any(|t| t.distance(*at) < BESIDE * 0.8) {
                continue;
            }
            let time = |k: usize| (reach[k].as_ref().unwrap()).at(net, &self.cars[k].1, *on);
            let soonest = (0..free.len())
                .min_by(|&a, &b| time(free[a]).total_cmp(&time(free[b])))
                .unwrap();
            let k = free.swap_remove(soonest);
            taken.push(*at);
            plans.insert(self.cars[k].0.id, Plan::Stand(*at));
        }
    }

    /// The best of the `places` for the hunter `k` to cut the hunted off, of the `ways` left.
    fn cut_off(
        &self,
        k: usize,
        reach: &[Option<Reach>],
        (ways, places): (&Foreseen, &[Place]),
    ) -> Option<Cut> {
        let net = &*self.ground.net;
        let (car, pace) = &self.cars[k];
        let reach = reach[k].as_ref()?;
        let goes = match self.plans.get(&car.id) {
            Some(Plan::Chase { by, .. } | Plan::Press { by, .. }) => Some(*by),
            _ => None,
        };
        let mut best: Option<(f32, usize, f32, f32)> = None;
        for (i, place) in places.iter().enumerate() {
            let mine = reach.at(net, pace, place.on);
            if !mine.is_finite() {
                continue;
            }
            let sum: f32 = (place.by.iter())
                .map(|&(way, time)| {
                    ways.0[way].likely * draws(mine - time) * maths::exp(-time.max(mine) / SOONER)
                })
                .sum();
            let kept = goes.is_some_and(|goes| goes.distance(place.at) < SAME);
            let worth = sum * if kept { KEPT } else { 1.0 };
            let part = (place.at / PART).floor().as_ivec2();
            let part = u64::from(part.x as u32) << 32 | u64::from(part.y as u32);
            let luck = super::luck(self.seed ^ u64::from(car.id), part);
            let liked = worth * (NEARLY + (1.0 - NEARLY) * luck);
            if worth > 0.0 && best.is_none_or(|best| liked > best.0) {
                best = Some((liked, i, mine, worth));
            }
        }
        best.map(|(_, i, mine, worth)| Cut {
            at: places[i].at,
            by: (places[i].by.iter())
                .map(|&(way, time)| (way, in_time(mine - time)))
                .collect(),
            worth,
        })
    }

    /// Who's to hit the hunted hard, going the way `forward`, if there's one that can, with another near enough
    /// to use it.
    fn hits(&self, seen: &Seen, forward: Vec2) -> Option<PlayerId> {
        if seen.car.velocity.length() < SLOW {
            return None;
        }
        // (How soon each is where it is now, had it been stopped.)
        let uses = |car: &Seen| {
            let to = seen.car.at - car.car.at;
            let far = (to.length() - 4.4).max(0.0);
            far < THERE || far / car.car.velocity.dot(to.normalize_or_zero()).max(1.0) < USES
        };
        let hunters = || {
            (self.cars.iter())
                .map(|(car, _)| car)
                .filter(|car| car.chases)
        };
        (hunters().filter(|car| car.ai))
            .filter_map(|car| {
                let to = (seen.car.at - car.car.at).normalize_or_zero();
                let far = seen.car.at.distance(car.car.at);
                let closing = (car.car.velocity - seen.car.velocity).dot(to);
                // (Pushed on the way it goes it's only sped up.)
                let does = closing * (1.0 - to.dot(forward).max(0.0));
                let was = matches!(
                    self.plans.get(&car.id),
                    Some(Plan::Press {
                        station: Station::Hits,
                        ..
                    })
                );
                let least = if was { 0.7 * HARD } else { HARD };
                let used = hunters().any(|other| other.id != car.id && uses(other));
                let soon = (far - 4.4).max(0.0) / closing.max(0.1);
                (does > least && soon < HITS_IN && used).then_some((soon, car.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }

    /// Those near the hunted box it in.
    fn stations(&self, seen: &Seen, plans: &mut Plans) {
        let speed = seen.car.velocity.length();
        let forward = if speed > STANDS {
            seen.car.velocity / speed
        } else {
            seen.car.forward
        };
        let hits = self.hits(seen, forward);
        // How far ahead of it each is and how far to its left; and its station so far.
        let mut near: Vec<(PlayerId, f32, f32, Option<Station>)> = (self.cars.iter())
            .filter(|(car, _)| car.chases && Some(car.id) != hits)
            .filter(|(car, _)| car.car.at.distance(seen.car.at) < NEAR)
            .map(|(car, _)| {
                let to = car.car.at - seen.car.at;
                let was = match self.plans.get(&car.id) {
                    Some(Plan::Press { station, .. }) => Some(*station),
                    _ => None,
                };
                (car.id, to.dot(forward), -forward.perp_dot(to), was)
            })
            .collect();
        let mut give = |id: PlayerId, station: Station| {
            if let Some(plan) = plans.get_mut(&id)
                && let Plan::Chase { whom, by } = *plan
            {
                *plan = Plan::Press { whom, by, station };
            }
        };
        if let Some(id) = hits {
            give(id, Station::Hits);
        }
        if let [(id, x, ..)] = near[..] {
            let station = match hits {
                None => Station::Alone,
                Some(_) if x > 0.0 => Station::Front,
                Some(_) => Station::Rear,
            };
            give(id, station);
            return;
        }
        if near.is_empty() {
            return;
        }
        // Ahead: who's farthest on (the one that was, unless another's clearly before it).
        let on = |(_, x, _, was): &(_, f32, _, _)| {
            x + if *was == Some(Station::Front) {
                6.0
            } else {
                0.0
            }
        };
        near.sort_by(|a, b| on(b).total_cmp(&on(a)));
        give(near.remove(0).0, Station::Front);
        // Behind: who's straightest behind.
        let behind = |(_, x, y, was): &(_, f32, f32, _)| {
            x + 2.0 * y.abs()
                - if *was == Some(Station::Rear) {
                    3.0
                } else {
                    0.0
                }
        };
        near.sort_by(|a, b| behind(a).total_cmp(&behind(b)));
        give(near.remove(0).0, Station::Rear);
        near.sort_by(|a, b| b.2.total_cmp(&a.2));
        let count = near.len();
        for (i, (id, _, y, _)) in near.into_iter().enumerate() {
            let left = if count > 1 { 2 * i < count } else { y > 0.0 };
            give(id, Station::Side(left));
        }
    }
}

/// How long the hunted takes for the first `ahead` metres of its way (s).
fn pace_part(way: &Way, ahead: f32) -> f32 {
    let whole = (way.to - way.from).abs().max(0.1);
    (way.ends - way.starts) * (ahead / whole).min(1.0)
}

/// Where a hunter cuts the hunted off: which of its ways, with what chance, and what that's worth.
struct Cut {
    at: Vec2,
    by: Vec<(usize, f32)>,
    worth: f32,
}

/// How far apart two cars are (m; below 0 they touch).
pub(super) fn between(pose: &Pose, shape: &Shape, other: &Other) -> f32 {
    let to = other.at - (pose.rear + pose.forward * shape.ahead);
    let half = Vec2::new(other.half_length, other.half_width);
    [
        pose.forward,
        pose.forward.perp(),
        other.forward,
        other.forward.perp(),
    ]
    .into_iter()
    .map(|axis| {
        let reaches = |forward: Vec2, half: Vec2| {
            half.x * axis.dot(forward).abs() + half.y * axis.perp_dot(forward).abs()
        };
        to.dot(axis).abs() - reaches(pose.forward, shape.half) - reaches(other.forward, half)
    })
    .fold(f32::NEG_INFINITY, f32::max)
}

/// Slower than this (m/s) the hunted is closed up to, and held so near (m).
const SLOW: f32 = 3.5;
/// It's held from this slow on, till it's this fast (m/s).
const HELD: f32 = 4.5;
const OFF: f32 = 5.5;
/// Going away from it by so much (m/s), so much faster than it, a hunter brakes.
const LEAVES: f32 = 2.0;
const HOLDS: f32 = 0.35;
/// So near it (m) they're at their stations.
const PRESSES: f32 = 35.0;
/// Room beside it (m), and so much faster past it (m/s), and so much slower ahead of it.
const ROOM: f32 = 0.6;
const PASSES: f32 = 8.0;
const SLOWER: f32 = 4.0;
/// Coming at it, it stands in its way from so long before it's there (s).
const IN_ITS_WAY: f32 = 1.2;

impl Player {
    /// At its `station` about `target`, to stop it: `input` drives there, if it can (else as along
    /// the road, or straight at it).
    pub(super) fn press(
        &mut self,
        car: &Car,
        (target, able): (&Seen, Option<Able>),
        station: Station,
        desk: &Desk,
        input: &mut DriverInput,
    ) {
        let pose = Pose::of(car);
        let shape = Shape::of(&car.setup, super::roam::wet_of(car));
        let theirs = target.car.velocity;
        let speed = theirs.length();
        let forward = if speed > STANDS {
            theirs / speed
        } else {
            target.car.forward
        };
        let from = pose.rear + pose.forward * shape.ahead - target.car.at;
        let x = from.dot(forward);
        let gap = between(&pose, &shape, &target.car);
        let level = (target.height - car.body.position.y).abs() < 2.0;
        if speed >= SLOW && station == Station::Hits {
            self.attack(car, (target, able), Aim::Hit, desk, input);
            if self.attack.goes() {
                return;
            }
        }
        if gap > PRESSES || !level {
            return;
        }
        let behind = pose.forward.dot(forward) > 0.7 && x < 0.2 * target.car.half_length;
        if speed >= SLOW && station == Station::Alone && behind {
            self.attack(car, (target, able), Aim::Push, desk, input);
            if self.attack.goes() {
                return;
            }
        }
        // (Once held, it's held till it's really off.)
        let holds = speed < if self.hold.goes.is_some() { OFF } else { HELD };
        if holds && gap < hold::NEAR && car.forward_speed().abs() < hold::SLOW {
            self.hold(car, target, desk, input);
            return;
        }
        self.hold = Hold::default();
        self.stations_at(car, (&pose, &shape), target, station, input);
        // (Past one that has braked it stays with it.)
        let mine = car.body.velocity.xz();
        let away = -mine.dot((target.car.at - car.body.position.xz()).normalize_or_zero());
        if !self.ramming && away > LEAVES && mine.length() > speed + LEAVES {
            (input.throttle, input.brake) = (0.0, 1.0);
        }
    }

    /// The last part of `press`: by what it does and where this one is.
    fn stations_at(
        &mut self,
        car: &Car,
        (pose, shape): (&Pose, &Shape),
        target: &Seen,
        station: Station,
        input: &mut DriverInput,
    ) {
        let theirs = target.car.velocity;
        let speed = theirs.length();
        let forward = if speed > STANDS {
            theirs / speed
        } else {
            target.car.forward
        };
        let left = -forward.perp();
        let from = pose.rear + pose.forward * shape.ahead - target.car.at;
        let (x, y) = (from.dot(forward), from.dot(left));
        let gap = between(pose, shape, &target.car);
        if speed < SLOW {
            if gap < HOLDS {
                (input.throttle, input.brake) = (0.0, 1.0);
                self.ramming = true;
                self.nowhere = 0.0;
            } else {
                self.ram(car, target, input);
            }
            return;
        }
        let along = shape.half.x + target.car.half_length;
        let beside = shape.half.y + target.car.half_width;
        let same = pose.forward.dot(forward);
        if same < -0.7 && x > 0.0 {
            // In its way, whichever side it goes.
            let there = x - along < speed * IN_ITS_WAY + 4.0;
            let aim = target.car.at + forward * (x - 10.0).max(0.0) + left * (y * 0.3);
            let most = if there { 0.0 } else { 9.0 };
            self.goes(car, (pose, shape), aim, most, input);
            return;
        }
        if same < 0.7 {
            self.ram(car, target, input);
            return;
        }
        // Where to look ahead to, so far to its left as it is to be.
        let on = |side: f32| target.car.at + forward * (x + 6.0 + 0.5 * speed) + left * side;
        let side = if y >= 0.0 { 1.0 } else { -1.0 };
        let past = |player: &mut Self, input: &mut DriverInput| {
            [side, -side].into_iter().any(|side| {
                let aim = on(side * (beside + ROOM));
                player.goes(car, (pose, shape), aim, speed + PASSES, input)
            })
        };
        match station {
            Station::Front if x > along - 0.5 => {
                let most = if y.abs() < 1.2 {
                    speed - SLOWER
                } else {
                    speed + 1.0
                };
                self.goes(car, (pose, shape), on(0.0), most.max(0.0), input);
            }
            // (Its tail pushed round, it loses its way and its speed.)
            Station::Alone if x > -0.8 * along && x < 0.2 * along && y.abs() < beside + 1.2 => {
                let aim = target.car.at + theirs * 0.3 + forward * 1.0;
                self.goes(car, (pose, shape), aim, speed + 2.0, input);
            }
            Station::Alone | Station::Hits if x > along - 0.5 => {
                let most = if y.abs() < 1.2 {
                    speed - SLOWER
                } else {
                    speed + 1.0
                };
                self.goes(car, (pose, shape), on(0.0), most.max(0.0), input);
            }
            Station::Front | Station::Alone | Station::Hits => {
                if !past(self, input) && x < 0.0 {
                    let most = speed + (gap - 1.0).clamp(-3.0, 8.0);
                    self.goes(car, (pose, shape), on(0.0), most, input);
                }
            }
            Station::Rear => {
                let most = speed + (0.7 * (gap - 1.0)).clamp(-3.0, 8.0);
                self.goes(car, (pose, shape), on(0.0), most, input);
            }
            Station::Side(left) => {
                let to = if left { 1.0 } else { -1.0 };
                // (Behind its tail first where it's on the other side.)
                let most = speed + (-0.6 * x).clamp(-4.0, PASSES);
                let aim = on(to * (beside + 0.2));
                self.goes(car, (pose, shape), aim, most, input);
            }
        }
    }

    /// `straight_at`, not into another hunter on the way.
    fn goes(
        &mut self,
        car: &Car,
        (pose, shape): (&Pose, &Shape),
        aim: Vec2,
        most: f32,
        input: &mut DriverInput,
    ) -> bool {
        let front = pose.rear + pose.forward * (shape.ahead + shape.half.x);
        let way = (aim - front).normalize_or(pose.forward);
        let most = (self.others.iter())
            .filter_map(|other| {
                let to = other.at - front;
                let gap = to.dot(way) - other.half_length;
                let beside = to.perp_dot(way).abs() - shape.half.y - other.half_width;
                let ahead = to.dot(way) > 0.0 && beside < 0.2;
                // (As fast as it can still brake for that.)
                let theirs = other.velocity.dot(way).max(0.0);
                ahead.then(|| theirs + (2.0 * SLOWS * (gap - 0.5).max(0.0)).sqrt())
            })
            .fold(most, f32::min);
        self.straight_at(car, (pose, shape), aim, most, input)
    }
}

#[cfg(test)]
pub(super) mod tests;
