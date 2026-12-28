//! The way ahead of a driver: its path along the lanes of its route, the lane it takes in
//! each leg (`choices`), and the indicators for the turn ahead (`signal`).

use super::*;

/// Over how far ahead the path's direction is smoothed for what's beside it (m).
const ACROSS: f32 = 8.0;
/// Beyond its ends the road goes on as steep as over this much of it before (m).
const SLOPE: f32 = 10.0;

/// The way ahead of a driver, along the lanes of its route with the corners at the
/// junctions rounded: points, their distance from the start, and the limit at each.
#[derive(Default)]
pub(super) struct Path {
    pub(super) points: Vec<Vec2>,
    pub(super) at: Vec<f32>,
    pub(super) limits: Vec<f32>,
    /// How high the road is at each point (m), for who's on another level (`Vehicle::on`).
    heights: Vec<f32>,
    /// The speed the bend at each point allows (m/s).
    pub(super) bends: Vec<f32>,
    /// On a carriageway, the speed the bend allows at each point for one out of the merge
    /// or exit lane the path is in: the larger of `bends` and the bend of the through lane
    /// beside the path (`own` back right), so the path's moving over into or out of that
    /// lane (its tapers) holds back only one in it, and where the through lane jumps over
    /// to a slip road beside a closing path the path's own bend counts.
    pub(super) kept: Vec<f32>,
    /// Where the second leg begins (past the corner into it), if there's one, and where
    /// the corner out of it begins (or the path ends).
    pub(super) seam: Option<f32>,
    after: f32,
    /// Where each leg's lane begins on it, and how far along the lane that is (m).
    pub(super) legs: Vec<(f32, f32)>,
    /// The lane it takes in each leg (`choices`).
    pub(super) choices: Vec<LaneChoice>,
    /// On a carriageway, the lanes beside the through lane at each point, and how far
    /// left of the through lane the path is (m: its merge or exit lane's path, or 0).
    pub(super) beside: Vec<Across>,
    pub(super) own: Vec<f32>,
}

impl Path {
    fn clear(&mut self) {
        self.points.clear();
        self.at.clear();
        self.limits.clear();
        self.heights.clear();
        self.bends.clear();
        self.kept.clear();
        self.legs.clear();
        self.choices.clear();
        self.beside.clear();
        self.own.clear();
        self.seam = None;
    }

    fn push(&mut self, p: Vec2, (limit, height): (f32, f32), (beside, own): (Across, f32)) {
        if let Some(&last) = self.points.last() {
            let step = last.distance(p);
            if step < 1e-3 {
                return;
            }
            self.at.push(self.at.last().unwrap() + step);
        } else {
            self.at.push(0.0);
        }
        self.points.push(p);
        self.limits.push(limit);
        self.heights.push(height);
        self.beside.push(beside);
        self.own.push(own);
    }

    /// The lanes beside the path and where the path is among them (`beside`, `own`) `d`
    /// along it.
    pub(super) fn beside(&self, d: f32) -> (Across, f32) {
        let n = self.points.len();
        if n < 2 {
            return (self.beside.first().copied().unwrap_or_default(), 0.0);
        }
        let i = self.at.partition_point(|&a| a <= d).clamp(1, n - 1) - 1;
        let span = (self.at[i + 1] - self.at[i]).max(1e-6);
        let t = ((d - self.at[i]) / span).clamp(0.0, 1.0);
        (
            self.beside[i].lerp(&self.beside[i + 1], t),
            self.own[i] + (self.own[i + 1] - self.own[i]) * t,
        )
    }

    pub(super) fn length(&self) -> f32 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// How far along the path the point `s` along the lane of the route's leg `k` is (into
    /// the corner before it where that's before its start).
    pub(super) fn at_lane(&self, k: usize, s: f32) -> f32 {
        let (at, from) = self.legs[k];
        at + s - from
    }

    /// The point `d` along the path (clamped to it), and the direction there.
    pub(super) fn point(&self, d: f32) -> (Vec2, Vec2) {
        let n = self.points.len();
        if n < 2 {
            return (self.points.first().copied().unwrap_or(Vec2::ZERO), Vec2::Y);
        }
        let i = self.at.partition_point(|&a| a <= d).clamp(1, n - 1) - 1;
        let (a, b) = (self.points[i], self.points[i + 1]);
        let span = (self.at[i + 1] - self.at[i]).max(1e-6);
        let t = ((d - self.at[i]) / span).clamp(0.0, 1.0);
        let direction = (b - a).normalize_or(Vec2::Y);
        // Beyond the ends, straight on.
        let beyond = if d < 0.0 {
            d
        } else {
            (d - self.length()).max(0.0)
        };
        (a.lerp(b, t) + direction * beyond, direction)
    }

    /// How high the road is `t` (0 to 1) of the way from the path's point `k` to the next
    /// (m).
    pub(super) fn height_at(&self, k: usize, t: f32) -> f32 {
        self.heights[k] + (self.heights[k + 1] - self.heights[k]) * t
    }

    /// How high the road is `d` along the path (m; beyond its ends as steep as there).
    pub(super) fn height(&self, d: f32) -> f32 {
        let n = self.points.len();
        if n < 2 {
            return self.heights.first().copied().unwrap_or(0.0);
        }
        let i = self.at.partition_point(|&a| a <= d).clamp(1, n - 1) - 1;
        let inside = d.clamp(0.0, self.length());
        let t = (inside - self.at[i]) / (self.at[i + 1] - self.at[i]).max(1e-6);
        let mut height = self.height_at(i, t);
        if d != inside {
            // (Over its last metres: points can lie millimetres apart.)
            let from = (inside + (inside - d).signum() * SLOPE).clamp(0.0, self.length());
            if from != inside {
                height += (height - self.height(from)) / (inside - from) * (d - inside);
            }
        }
        height
    }

    /// The path's direction `d` along it, smoothed: towards where it is `ACROSS` on, so
    /// it turns smoothly where the path kinks, and what's square to it beside the path
    /// (`Driver::front`) moves on smoothly too. (Only ahead: the path is built anew from
    /// each leg's start, and what lies behind it then is gone.)
    pub(super) fn across(&self, d: f32) -> Vec2 {
        (self.point(d + ACROSS).0 - self.point(d).0).normalize_or(self.point(d).1)
    }

    /// Builds the path along `route`, from `start` along the first leg's lane (on into the
    /// corner from there where `start` lies within the corner at its end; in each
    /// leg the lane `choices` picks; `came`: the leg before and the lane taken there).
    pub(super) fn build(
        &mut self,
        network: &Network,
        route: &VecDeque<Leg>,
        start: f32,
        came: Option<(Leg, LaneChoice)>,
    ) {
        self.clear();
        let legs: Vec<Leg> = route.iter().copied().collect();
        let lanes = choices(network, &legs, came);
        // Over how far each point's bend is judged: `LONG_CHORD` on a carriageway,
        // `RAMP_CHORD` on a slip road (and from one onto a carriageway), else `CHORD`.
        let mut chords = Vec::new();
        let carriageway = |leg: Leg| network.edges[leg.edge as usize].carriageway;
        let chord_on = |leg: Leg| {
            if carriageway(leg) {
                LONG_CHORD
            } else if slip(network, leg) {
                RAMP_CHORD
            } else {
                CHORD
            }
        };
        // The lanes beside the path `s` along the lane of the route's leg `i`.
        let beside = |i: usize, s: f32| {
            let across = network.across(route[i], s);
            let right = carriageway(route[i]) && lanes[i] == LaneChoice::Right;
            (across, if right { across.swap } else { 0.0 })
        };
        let mut from = start;
        for (i, &leg) in route.iter().enumerate() {
            let lane = network.lane_in(leg, lanes[i]);
            let next = route.get(i + 1).copied();
            let to =
                (lane.length() - next.map_or(0.0, |next| corner(network, leg, next))).max(from);
            self.legs.push((self.length(), from));
            // The lane's points, and more on long straights so that no change of the
            // limit goes unseen.
            let mut s = from;
            let road = |s: f32| (network.limit(leg, s), network.height(leg, s));
            self.push(lane.point(s), road(s), beside(i, s));
            for &a in lane.at.iter().filter(|&&a| a > from && a < to).chain([&to]) {
                while a - s > SAMPLE {
                    s += SAMPLE;
                    self.push(lane.point(s), road(s), beside(i, s));
                }
                s = a;
                self.push(lane.point(s), road(s), beside(i, s));
            }
            chords.resize(self.points.len(), chord_on(leg));
            if i == 1 {
                self.after = self.length();
            }
            let Some(next) = next else { break };
            // A quadratic curve from the end of this lane to the start of the next one,
            // bent towards where their directions meet (the midway point when they
            // don't, going straight on or turning round).
            let next_lane = network.lane_in(next, lanes[i + 1]);
            let into = corner(network, leg, next);
            let (p0, p2) = (lane.point(to), next_lane.point(into));
            let (u, v) = (lane.direction(to), next_lane.direction(into));
            let t = (p2 - p0).perp_dot(v) / u.perp_dot(v);
            let p1 = if u.perp_dot(v).abs() > 0.2 && t > 0.0 && t < 3.0 * CORNER {
                p0 + u * t
            } else {
                (p0 + p2) / 2.0
            };
            let limit = network.limit(leg, to).min(network.limit(next, into));
            let (h0, h2) = (network.height(leg, to), network.height(next, into));
            let (b0, b2) = (beside(i, to), beside(i + 1, into));
            for k in 1..6 {
                let t = k as f32 / 6.0;
                let p = p0 * (1.0 - t) * (1.0 - t) + p1 * 2.0 * t * (1.0 - t) + p2 * t * t;
                let b = (b0.0.lerp(&b2.0, t), b0.1 + (b2.1 - b0.1) * t);
                self.push(p, (limit, h0 + (h2 - h0) * t), b);
            }
            self.push(p2, (network.limit(next, into), h2), b2);
            chords.resize(self.points.len(), chord_on(leg).min(chord_on(next)));
            if i == 0 {
                self.seam = Some(self.length());
            }
            from = into;
        }
        let chord = |k: usize| chords.get(k).copied().unwrap_or(CHORD);
        let line = Line {
            points: &self.points,
            at: &self.at,
        };
        self.bends = (0..self.points.len())
            .map(|k| line.bend(k, chord(k)))
            .collect();
        self.kept = if self.own.iter().all(|&own| own == 0.0) {
            self.bends.clone()
        } else {
            // The through lane beside the path: `own` right of it.
            let through: Vec<Vec2> = (0..self.points.len())
                .map(|k| {
                    let left = overtaking::left(line.direction(self.at[k]));
                    self.points[k] - left * self.own[k]
                })
                .collect();
            let through = Line {
                points: &through,
                at: &self.at,
            };
            (0..self.points.len())
                .map(|k| self.bends[k].max(through.bend(k, chord(k))))
                .collect()
        };
        self.choices = lanes;
    }
}

/// A line along the path: its points and how far along the path each is (m).
struct Line<'a> {
    points: &'a [Vec2],
    at: &'a [f32],
}

impl Line<'_> {
    /// The point `d` along it, clamped to its ends.
    fn inside(&self, d: f32) -> Vec2 {
        let n = self.points.len();
        if n < 2 {
            return self.points[0];
        }
        let i = self.at.partition_point(|&a| a <= d).clamp(1, n - 1) - 1;
        let span = (self.at[i + 1] - self.at[i]).max(1e-6);
        let t = ((d - self.at[i]) / span).clamp(0.0, 1.0);
        self.points[i].lerp(self.points[i + 1], t)
    }

    /// Its direction at `d` along it, over `STEADY` either way (within it): points can lie
    /// millimetres apart, too close for a direction.
    fn direction(&self, d: f32) -> Vec2 {
        let length = self.at[self.at.len() - 1];
        let (from, to) = ((d - STEADY).max(0.0), (d + STEADY).min(length));
        (self.inside(to) - self.inside(from)).normalize_or(Vec2::Y)
    }

    /// The point `d` along it; beyond its ends, straight on.
    fn point(&self, d: f32) -> Vec2 {
        let length = self.at[self.at.len() - 1];
        if d < 0.0 {
            self.inside(0.0) + self.direction(0.0) * d
        } else if d > length {
            self.inside(length) + self.direction(length) * (d - length)
        } else {
            self.inside(d)
        }
    }

    /// The speed (m/s) the bend at its point `k` allows, judged over `chord` either way.
    fn bend(&self, k: usize, chord: f32) -> f32 {
        let (p, d) = (self.points[k], self.at[k]);
        let turn = (p - self.point(d - chord))
            .angle_to(self.point(d + chord) - p)
            .abs();
        (CORNERING * chord / turn.max(1e-3)).sqrt()
    }
}

/// Over how far either way a line's direction is judged (m).
const STEADY: f32 = 1.0;

/// Which indicator a driver heading along `heading` and going from `leg` into `next` along
/// `path` switches on (left, right): the side it turns to, if the way out of the corner
/// turns more than `SIGNAL_TURN` from `heading` where it could have gone another way, and
/// left turning round at a dead end. The way out is judged along the path over
/// `SIGNAL_CHORD`, not into the next corner, but past a short stub (a lane between two
/// close junctions, which may point anywhere) to where it leads. At a roundabout (German
/// rules): none going in or on round the ring, right leaving it.
pub(super) fn signal(
    network: &Network,
    path: &Path,
    heading: Vec2,
    leg: Leg,
    next: Leg,
) -> [bool; 2] {
    if next.edge == leg.edge {
        return [true, false];
    }
    // At a roundabout: none going in or round, right leaving it.
    let ring = |leg: Leg| network.edges[leg.edge as usize].roundabout;
    match (ring(leg), ring(next)) {
        (_, true) => return [false; 2],
        (true, false) => return [false, true],
        _ => {}
    }
    let Some(seam) = path.seam else {
        return [false; 2];
    };
    if network.next(leg).nth(1).is_none() {
        return [false; 2];
    }
    let stub = path.after - seam < SIGNAL_CHORD / 2.0;
    let to = if stub {
        seam + SIGNAL_CHORD
    } else {
        (seam + SIGNAL_CHORD).min(path.after)
    };
    let (end, direction) = path.point(to);
    let (u, v) = (heading, (end - path.point(seam).0).normalize_or(direction));
    // In the xz plane seen from above (x east, z south) a positive angle turns right.
    let turn = u.angle_to(v);
    if turn.abs() < SIGNAL_TURN {
        [false; 2]
    } else {
        [turn < 0.0, turn > 0.0]
    }
}

/// Which way a route turns at the end of its first leg (left, right; none going straight
/// on, within `SIGNAL_TURN`): by the leg's way into the junction over its last
/// `SIGNAL_CHORD` and the way out over the route's first `SIGNAL_CHORD` past it (its
/// through lanes), as `signal` judges it. None at a U-turn or without a leg after it.
pub(super) fn turn_side(network: &Network, route: &[Leg]) -> Option<LaneChoice> {
    let (&leg, rest) = route.split_first()?;
    let next = *rest.first()?;
    if next.edge == leg.edge {
        return None;
    }
    let lane = network.lane(leg);
    let length = lane.length();
    let end = lane.point(length);
    let u =
        (end - lane.point((length - SIGNAL_CHORD).max(0.0))).normalize_or(lane.direction(length));
    let start = network.lane(next).point(0.0);
    let (mut left, mut out) = (SIGNAL_CHORD, start);
    for &leg in rest {
        let lane = network.lane(leg);
        out = lane.point(left);
        if lane.length() >= left {
            break;
        }
        left -= lane.length();
    }
    let v = (out - start).normalize_or(u);
    // In the xz plane seen from above (x east, z south) a positive angle turns right.
    let turn = u.angle_to(v);
    if turn.abs() < SIGNAL_TURN {
        None
    } else if turn < 0.0 {
        Some(LaneChoice::Left)
    } else {
        Some(LaneChoice::Right)
    }
}

/// Whether a leg is on a slip road (one-way, single-lane).
pub(super) fn slip(network: &Network, leg: Leg) -> bool {
    let edge = &network.edges[leg.edge as usize];
    edge.single && edge.oneway != 0
}

/// The lane a driver takes in each leg of `route` (`came`: the leg before it, if any, and
/// the lane it took there): the turn lane to the side the route turns to at the leg's end
/// (`turn_side`) where the leg has one; on a one-way road the exit lane (its turn lane to
/// the right) into a slip road; the one it goes on in after the leg, where the leg's
/// runs on into it (open at the leg's end and the next one's start) and it goes on
/// straight (or has no other way); else the through lane. Off a slip road onto a one-way road whose merge lane is open from its
/// start, the merge lane, and on in it as long as it goes on (to where it closes into the
/// through lane: a right-hand lane opening on a later leg is another, not taken). The
/// route's last leg (what comes after it isn't known yet): the through lane
/// (`Driver::plan` plans past legs with turn lanes, so a leg's lane never changes once
/// it's planned).
pub(super) fn choices(
    network: &Network,
    route: &[Leg],
    came: Option<(Leg, LaneChoice)>,
) -> Vec<LaneChoice> {
    let mut lanes = vec![LaneChoice::Through; route.len()];
    // Whether a leg's turn lane `c` is open at its start (doesn't start as its through lane).
    let open_at_start = |leg: Leg, c: LaneChoice| {
        (network.turn_lane(leg, c))
            .is_some_and(|lane| lane.points[0].distance(network.lane(leg).points[0]) > 0.5)
    };
    // Whether it's open at its end (doesn't close into the through lane on the leg).
    let open_at_end = |leg: Leg, c: LaneChoice| {
        let end = |lane: &network::Lane| lane.points[lane.points.len() - 1];
        (network.turn_lane(leg, c))
            .is_some_and(|lane| end(lane).distance(end(network.lane(leg))) > 0.5)
    };
    let oneway = |leg: Leg| network.edges[leg.edge as usize].oneway != 0;
    for i in (0..route.len().saturating_sub(1)).rev() {
        let (leg, next) = (route[i], route[i + 1]);
        if !network.has_turn_lanes(leg) || next.edge == leg.edge {
            continue;
        }
        // On in the next leg's turn lane where this leg's runs on into it (it doesn't close
        // first, and the next one doesn't start as its through lane).
        let on = Some(lanes[i + 1]).filter(|&c| open_at_end(leg, c) && open_at_start(next, c));
        let choice = network.next(leg).nth(1).is_some();
        let wanted = match turn_side(network, &route[i..]) {
            _ if oneway(leg) && slip(network, next) => Some(LaneChoice::Right),
            Some(side) if choice => Some(side),
            _ => on,
        };
        if let Some(c) = wanted.filter(|&c| network.turn_lane(leg, c).is_some()) {
            lanes[i] = c;
        }
    }
    // Merging: on from a slip road, or from the merge lane before.
    let mut before = came;
    for (i, &leg) in route.iter().enumerate() {
        let merging = before.is_some_and(|(b, c)| {
            oneway(leg)
                && (slip(network, b) || (c == LaneChoice::Right && oneway(b) && open_at_end(b, c)))
        });
        if merging && open_at_start(leg, LaneChoice::Right) {
            lanes[i] = LaneChoice::Right;
        }
        before = Some((leg, lanes[i]));
    }
    lanes
}

/// How much of each lane the corner from `leg` into `next` takes up (m).
pub(super) fn corner(network: &Network, leg: Leg, next: Leg) -> f32 {
    let a = network.lane(leg).length();
    let b = network.lane(next).length();
    CORNER.min(0.4 * a).min(0.4 * b)
}
