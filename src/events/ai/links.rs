//! Short ways over open ground from one road to another (`Link`): across a verge, a yard, a corner of
//! a field, a median without a barrier, where that saves a good deal of road. Found once with the net
//! (`find`), so a drive only looks them up; which of them its ground clearance takes and how long
//! they take is in each car's `Pace`. Only what's after somebody drives them (`Pace::after`).
//!
//! A link goes straight from the middle of one road to the middle of the other. The ground on the way is
//! looked at under both sides of a car: no water or woods, no bank or ditch, nothing standing there
//! (fences, hedges, walls, trees, houses, barriers), one car's length after the other.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::net::Net;
use super::verge::drivable;
use crate::physics::collision::Upright;
use crate::physics::surface::Surface;
use crate::road_graph::OnRoad;

/// Places along the roads so far apart (m) are looked at, for others no farther off than this (m).
const EVERY: f32 = 10.0;
const FAR: f32 = 42.0;
/// Only where the road between is at least so much longer (m); looked for so far along it.
const SAVES: f32 = 100.0;
/// Between the same two stretches they're at least this far apart (m).
const APART: f32 = 45.0;
/// The ground is looked at every so far along it (m), and across it as wide as it's free (m, the widest
/// that is), so far from its edges.
const STEP: f32 = 0.5;
const WIDTHS: [f32; 3] = [3.2, 5.0, 7.0];
const SIDE: f32 = 0.8;
/// How steep it may be along and across (m a metre), and no step higher than this (m).
const SLOPE: f32 = 0.3;
const ACROSS: f32 = 0.27;
const STEPS: f32 = 0.12;
/// A car's axles are about so far apart (m): how far the ground stands up between them, or falls
/// away, is what a car's belly has to clear (m, no more than this).
const AXLES: f32 = 2.6;
const HUMP: f32 = 0.2;
/// What stands within its width less this (m) is in the way.
const BESIDE: f32 = 0.5;

/// A short way over open ground, either way.
pub struct Link {
    pub ends: [OnRoad; 2],
    pub points: [Vec2; 2],
    /// How wide it's free (m).
    pub width: f32,
    /// How long it is, and how much of that is off the roads (m).
    pub length: f32,
    pub off: f32,
    /// The least its ground grips (of dry asphalt's).
    pub hold: f32,
    /// How far the ground stands up between a car's axles (m).
    pub hump: f32,
}

/// The links of `net`.
pub fn find(net: &Net) -> Vec<Link> {
    looked(net, |_| {})
}

/// `find`, telling why each pair of places that isn't linked isn't.
pub fn looked(net: &Net, mut why: impl FnMut(&'static str)) -> Vec<Link> {
    let stretches = &net.graph.stretches;
    // Places along the roads, and which are in each cell.
    let mut places: Vec<(OnRoad, Vec2)> = Vec::new();
    for (i, stretch) in stretches.iter().enumerate() {
        if !net.core(i as u32) {
            continue;
        }
        let count = (stretch.length() / EVERY).floor() as usize;
        let from = (stretch.length() - count as f32 * EVERY) / 2.0;
        places.extend((0..=count).map(|k| {
            let on = OnRoad {
                stretch: i as u32,
                s: from + k as f32 * EVERY,
            };
            (on, stretch.point(on.s))
        }));
    }
    let cell = |p: Vec2| (p / FAR).floor().as_ivec2();
    let mut cells: HashMap<IVec2, Vec<u32>> = HashMap::default();
    for (k, (_, p)) in places.iter().enumerate() {
        cells.entry(cell(*p)).or_default().push(k as u32);
    }
    let mut found: Vec<Link> = Vec::new();
    let mut walk = Walk::default();
    let mut near: Vec<(f32, u32)> = Vec::new();
    for (k, &(on, p)) in places.iter().enumerate() {
        near.clear();
        let at = cell(p);
        for z in -1..=1 {
            for x in -1..=1 {
                for &other in cells.get(&(at + IVec2::new(x, z))).into_iter().flatten() {
                    let far = places[other as usize].1.distance(p);
                    if other as usize > k && far < FAR {
                        near.push((far, other));
                    }
                }
            }
        }
        if near.is_empty() {
            continue;
        }
        walk.from(net, on, SAVES + FAR);
        for &(far, other) in &near {
            let (to, q) = places[other as usize];
            if walk.to(net, on, to) < far + SAVES {
                continue;
            }
            let mut widest = None;
            for width in WIDTHS {
                match over(net, (on, p), (to, q), width) {
                    Ok(link) => widest = Some(link),
                    Err(not) => {
                        if widest.is_none() {
                            why(not);
                        }
                        break;
                    }
                }
            }
            found.extend(widest);
        }
    }
    // The shortest between two stretches, then those far enough from it.
    found.sort_by(|a, b| a.length.total_cmp(&b.length));
    let mut kept: HashMap<[u32; 2], Vec<usize>> = HashMap::default();
    let mut links: Vec<Link> = Vec::new();
    for link in found {
        let key = link.ends.map(|on| on.stretch);
        let of = kept
            .entry([key[0].min(key[1]), key[0].max(key[1])])
            .or_default();
        if (of.iter()).all(|&k| links[k].points[0].distance(link.points[0]) > APART) {
            of.push(links.len());
            links.push(link);
        }
    }
    links
}

/// How far it is along the roads from a place, as far as that matters.
#[derive(Default)]
struct Walk {
    nodes: HashMap<u32, f32>,
}

impl Walk {
    fn from(&mut self, net: &Net, on: OnRoad, most: f32) {
        self.nodes.clear();
        let stretch = &net.graph.stretches[on.stretch as usize];
        let mut open = vec![
            (on.s, stretch.ends[0]),
            (stretch.length() - on.s, stretch.ends[1]),
        ];
        while let Some((far, node)) = open.pop() {
            if far > most || self.nodes.get(&node).is_some_and(|&was| was <= far) {
                continue;
            }
            self.nodes.insert(node, far);
            for &i in &net.graph.nodes[node as usize] {
                let stretch = &net.graph.stretches[i as usize];
                for end in stretch.ends {
                    open.push((far + stretch.length(), end));
                }
            }
        }
    }

    fn to(&self, net: &Net, from: OnRoad, to: OnRoad) -> f32 {
        let stretch = &net.graph.stretches[to.stretch as usize];
        let node = |k: usize| {
            (self.nodes.get(&stretch.ends[k]))
                .copied()
                .unwrap_or(f32::INFINITY)
        };
        let by = (node(0) + to.s).min(node(1) + stretch.length() - to.s);
        // (One carriageway of two is a long way from the other, however near they join.)
        if from.stretch == to.stretch {
            by.min((from.s - to.s).abs())
        } else {
            by
        }
    }
}

/// The link between two places on the roads, if the ground between carries a car for so wide (else what's in its way).
fn over(
    net: &Net,
    (from, p): (OnRoad, Vec2),
    (to, q): (OnRoad, Vec2),
    width: f32,
) -> Result<Link, &'static str> {
    let length = p.distance(q);
    let way = (q - p) / length.max(1e-3);
    let side = way.perp();
    let (starts, ends) = (net.height(from), net.height(to));
    if (starts - ends).abs() > SLOPE * length {
        return Err("a bank between");
    }
    let terrain = &net.terrain;
    let count = (length / STEP).ceil() as usize;
    let span = (AXLES / STEP) as usize;
    let out = width / 2.0 - SIDE;
    let across = [-out, -out / 2.0, 0.0, out / 2.0, out];
    let mut heights = across.map(|_| Vec::with_capacity(count + 1));
    let (mut hold, mut hump, mut off) = (1.0f32, 0.0f32, 0.0f32);
    for i in 0..=count {
        let along = length * i as f32 / count as f32;
        for (k, across) in across.into_iter().enumerate() {
            let at = p + way * along + side * across;
            if !terrain.has(at.x, at.y) {
                return Err("off the map");
            }
            let last = heights[k].last().copied().unwrap_or(starts);
            let here = terrain.ground(at.x, at.y, last + 0.5);
            let rise: f32 = here.height - last;
            let begins = heights[k].is_empty();
            if !drivable(here.surface) {
                return Err("water or woods");
            }
            if rise.abs() > if begins { 0.5 } else { STEPS + SLOPE * STEP } {
                return Err("a step");
            }
            heights[k].push(here.height);
            if k == 2 {
                hold = hold.min(here.surface.grip());
                if here.surface.grip() < Surface::Cobbles.grip() {
                    off += length / count as f32;
                }
            }
        }
        if (heights[0][i] - heights[4][i]).abs() > ACROSS * 2.0 * out {
            return Err("steep across");
        }
        if i >= span {
            for heights in &heights {
                let (a, b) = (heights[i - span], heights[i]);
                if (b - a).abs() > SLOPE * AXLES {
                    return Err("steep");
                }
                for j in 1..span {
                    let straight = a + (b - a) * j as f32 / span as f32;
                    hump = hump.max((heights[i - span + j] - straight).abs());
                }
            }
            if hump > HUMP {
                return Err("a hump or a ditch");
            }
        }
    }
    // (Not to a road on a bridge over there, nor out of a tunnel.)
    if (heights[2][count] - ends).abs() > 0.6 {
        return Err("another level");
    }
    // What stands in the way, from inside the one road to inside the other.
    let height = |along: f32| heights[2][((along / STEP) as usize).min(count)];
    let mut free = true;
    for obstacles in [&terrain.obstacles, &*net.barriers] {
        obstacles.each_near((p + q) / 2.0, length / 2.0 + width, |b: &Upright| {
            let along = (b.center - p).dot(way).clamp(0.0, length);
            let at = height(along);
            if b.bottom < at + 1.5
                && b.top > at + 0.2
                && crosses(b, (p, way, length), width / 2.0 - BESIDE / 2.0)
            {
                free = false;
            }
        });
        if !free {
            return Err("something stands there");
        }
    }
    Ok(Link {
        ends: [from, to],
        points: [p, q],
        width,
        length,
        off,
        hold,
        hump,
    })
}

/// Whether `b` is in the way from `p` so far, so far beside it.
fn crosses(b: &Upright, (p, way, length): (Vec2, Vec2, f32), beside: f32) -> bool {
    let axis = Vec2::from_angle(b.angle);
    let half = Vec2::new(length / 2.0 + 1.0, beside);
    let between = b.center - (p + way * length / 2.0);
    let (c, s) = (axis.dot(way).abs(), axis.perp_dot(way).abs());
    let apart = |along: Vec2, mine: Vec2, theirs: Vec2| {
        let d = Vec2::new(between.dot(along), between.dot(along.perp())).abs();
        let reach = Vec2::new(theirs.x * c + theirs.y * s, theirs.x * s + theirs.y * c);
        d.cmpgt(mine + reach).any()
    };
    !apart(way, half, b.half) && !apart(axis, b.half, half)
}
