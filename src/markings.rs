//! Road markings: white paint on the asphalt roads for cars, drawn on the road ribbons
//! (`RoadRibbons::mesh_painted`) as a mesh of its own per chunk. Only for looks: paint
//! changes nothing for the physics, the AI or traffic.
//!
//! The map says what each road is (its class, `lanes`, `oneway`, its lane tags and its
//! stop and give-way lines, from OSM); where its lanes lie is the lane layout
//! (`lanes::Layout`, shared with traffic); how it's painted is decided here, so the rules
//! can be tuned without a re-bake. German style, roughly (RMS):
//! - Lines between lanes follow the layout (a turn lane opening over a taper or inside
//!   its pocket, the centre line shifting or swinging across): on primary, secondary,
//!   tertiary (or trunk) roads, unclassified ones outside villages; none on single-lane
//!   roads (`lanes=1` or narrow). Solid where the layout says (`change:lanes`), else
//!   dashed: 6 m dash, 12 m gap outside villages, 3 m / 6 m inside; along a turn lane
//!   (a line beside a turn-only lane) a Leitlinie of 3 m dashes and gaps, 1.5 m in the
//!   last `TURN_NEAR` (20 m) before the junction, counted from the junction.
//! - Edge lines (solid): those roads outside villages, and motorways (wider there),
//!   dashed 3 m / 3 m across a side road's mouth; on one-way roads always. Each side's
//!   is the layout's outermost edge line, so on the motorway's carriageways the right one
//!   lies beside the hard shoulder (none beyond it) and moves out to the road's edge as a
//!   merge or exit lane takes the shoulder's place (at a ramp's end it stays at the road's
//!   edge, cut where the ramp comes in, so it never crosses the ramp's mouth); beside such a
//!   lane the lane line is a broad one (`BROAD`, "Breitstrich"), dashed 6 m / 6 m all along
//!   (also where `change:lanes` says no change).
//! - Turn arrows (`arrow`: left, through, right and their combinations, from
//!   `turn:lanes`) on every lane tagged so, also on one-way roads: the first tip
//!   `ARROW_FIRST` (12 m) before the junction, a second `ARROW_PITCH` (25 m) further back
//!   where the lane is open there; 5 m long.
//! - Zebras (`Terrain::zebras`): bars along the road across all of it, 4 m long (3 m on
//!   residential streets), the other paint kept off; no stop line.
//! - Cycle lanes (`cycleway*=lane`, `Road::cycle`): a line `CYCLE_LANE` inside each edge
//!   that has one, dashed (a Schutzstreifen) or broad and solid (a Radfahrstreifen), where
//!   the road leaves cars `CORE` between them.
//! - No overtaking: a two-way road's dashed centre line is solid where one can't see far
//!   enough ahead or back to overtake (`SIGHT` with a 100 km/h limit, less by the limit:
//!   over the road's heights, past its bends as far as forest, scrub or rising land beside
//!   it lets one see: `Beside`), over the last `YIELD_SOLID` before a stop or give-way
//!   line, and in dashed gaps shorter than `SOLID_FILL` between such stretches (`blind`).
//!   Paint only: traffic doesn't read it.
//! - Stop lines (solid) and give-way lines (blocks) across the half of the road that drives
//!   towards the junction (from the layout's centre line).
//! - On two-way roads the lines between lanes stop short of junctions with roads as
//!   important or more (and of any the road ends at, and where turn lanes end), by the
//!   crossing road's half width and `JUNCTION_GAP`.
//!
//! "In a village" is the traffic network's built-up rule (`Houses::built_up`), judged per
//! `BLOCK` along the road, so paint and speed limits agree. Blocks and dashes count along
//! a chain of roads running on into each other (`Phase`), so they run on across joints.

mod drains;

use bevy::prelude::*;

use drains::Drains;

use crate::lanes::straight_on;
use crate::lanes::{Kind, Layout, Layouts, LineKind, Way, goes_on, turn_only};
use crate::terrain::format::class::{FOREST, SCRUB};
use crate::terrain::{
    CycleLane, FlatMesh, Road, RoadClass, RoadKind, Strip, Terrain, turn, uncovered,
};
use crate::traffic::network::{self, Houses};

/// How far the paint lies above the road ribbon (m): with the material's depth bias, it
/// stays on top at a distance.
pub const LIFT: f32 = 0.004;
/// Dash patterns repeat every this far along a road (m), and whether it's in a village is
/// judged per such block, so the patterns in and out of villages line up.
const BLOCK: f32 = 18.0;
/// Outside villages a dashed line has a dash this long at the start of each block (m)...
const RURAL_DASH: f32 = 6.0;
/// ...inside, two this long, half a block apart.
const VILLAGE_DASH: f32 = 3.0;
/// Width of lines (m): the usual, and the motorway's edge and lane lines.
const LINE: f32 = 0.12;
const MOTORWAY_EDGE: f32 = 0.25;
const MOTORWAY_LANE: f32 = 0.15;
/// Beside a motorway's merge or exit lane: a broad line ("Breitstrich", m), dashed this
/// long with gaps as long (m), counted from the road's first point.
const BROAD: f32 = 0.3;
const BROAD_DASH: f32 = 6.0;
/// The edge line's outer side lies this far inside the road's edge (m).
const EDGE_GAP: f32 = 0.2;
/// Across a side road's mouth the edge line is dashes this long with gaps as long (m)...
const MOUTH_DASH: f32 = 3.0;
/// ...beyond the side road's edges by this much (its curbed corner).
const MOUTH_CORNER: f32 = 4.0;
/// A carriageway's edge is kept off a ramp's ribbon within this far of the end the ramp
/// meets it at (m), judged every `RAMP_STEP`.
const RAMP_REACH: f32 = 60.0;
const RAMP_STEP: f32 = 0.5;
/// Pieces of that edge shorter than this (m) left by a ramp aren't painted.
const RAMP_STUB: f32 = 2.5;
/// The centre line stops this far before a crossing road's edge (m).
const JUNCTION_GAP: f32 = 3.0;
/// Stop line width along the road (m); a give-way line's blocks are as long across.
const STOP_WIDTH: f32 = 0.5;
/// Give-way blocks: length across the road, and the gap between them (m).
const GIVE_WAY_BLOCK: f32 = 0.5;
const GIVE_WAY_GAP: f32 = 0.25;
/// A stop or give-way line belongs to the junction within this far along its road (m).
const JUNCTION_REACH: f32 = 30.0;
/// ...and keeps this far off the crossing road's edge (m).
const JUNCTION_CLEAR: f32 = 0.5;
/// A Leitlinie along a turn lane: dashes this long with gaps as long (m)...
const TURN_DASH: f32 = 3.0;
/// ...and in the last this far before the junction, this long (m).
const TURN_NEAR: f32 = 20.0;
const TURN_NEAR_DASH: f32 = 1.5;
/// Turn arrows: the first one's tip this far before the junction (along the lane, through
/// the roads running on), the second this much further back where the lane is open
/// there (m).
const ARROW_FIRST: f32 = 12.0;
const ARROW_PITCH: f32 = 25.0;
/// An arrow's length (straight on), its stem's width, its head's width and length (m).
const ARROW_LENGTH: f32 = 5.0;
const ARROW_STEM: f32 = 0.3;
const ARROW_HEAD: f32 = 1.0;
const ARROW_HEAD_LENGTH: f32 = 1.7;
/// The paint's vertex colour (linear; the material is white).
pub const PAINT: [f32; 4] = [0.75, 0.75, 0.75, 1.0];
/// A two-way road's dashed centre line is solid where one can't see this far along the
/// road (m) to overtake, with a 100 km/h limit; proportionally less by the road's limit
/// (`network::limit`)...
const SIGHT: f32 = 250.0;
/// ...from an eye this high over the centreline to an oncoming car as high (m), over the
/// road's own heights...
const EYE: f32 = 1.0;
/// ...and past its bends, as far as what's beside it lets one see (`Beside`): up to this far
/// from the centreline (m), looked at every `CLEAR_STEP` (m) out at every `CLEAR_EVERY`th
/// point. Land classes that block it: scrub and forest (the bake's).
const SIGHT_CLEAR: f32 = 40.0;
const CLEAR_STEP: f32 = 4.0;
const CLEAR_EVERY: usize = 4;
/// The road's line is looked along in steps this long (m), from eyes twice as far apart.
const SIGHT_STEP: f32 = 2.0;
/// A cycle lane's line has its middle this far inside the road's edge (m): a
/// Schutzstreifen's `LINE` wide, dashes this long with gaps as long (m), a
/// Radfahrstreifen's solid, this wide (m).
const CYCLE_LANE: f32 = 1.5;
const CYCLE_DASH: f32 = 1.0;
const CYCLE_BROAD: f32 = 0.25;
/// Cycle lanes are painted only where they leave this much of the road between them for
/// cars (m: German practice's "Kernfahrbahn" on a two-way road; one way: `CORE_ONE_WAY`).
const CORE: f32 = 4.5;
const CORE_ONE_WAY: f32 = 3.0;
/// A zebra crossing: bars along the road this wide across it with gaps as wide (m), from
/// this far inside its edges (m), this long along it (m; `ZEBRA_SHORT` on residential
/// streets and smaller); other paint keeps `ZEBRA_CLEAR` off it (m). No stop line.
const ZEBRA_BAR: f32 = 0.5;
const ZEBRA_EDGE: f32 = 0.25;
const ZEBRA_LENGTH: f32 = 4.0;
const ZEBRA_SHORT: f32 = 3.0;
const ZEBRA_CLEAR: f32 = 1.0;
/// The centre line is solid this far before a stop or give-way line (m)...
const YIELD_SOLID: f32 = 30.0;
/// ...and dashed gaps shorter than this between solid stretches are solid too (m).
const SOLID_FILL: f32 = 100.0;

/// The paint of every road, as painted stretches along each line.
pub struct Markings {
    roads: Vec<Option<Paint>>,
    layouts: Layouts,
    drains: Drains,
    #[cfg(test)]
    phases: Vec<Phase>,
}

/// Where a road's dash patterns stand: the patterns run along `s`, which is `offset +
/// sign × along` the road. A road running on into the next (`runs_into`, a carriageway
/// going on past a ramp's node: `goes_on`) carries `s` on, so the dashes run on across the
/// joint; a chain of such roads starts at 0 at its first end (a junction or a dead end).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Phase {
    offset: f32,
    sign: f32,
}

impl Phase {
    /// The stretch along the road (sorted) of the stretch `(a, b)` of `s`.
    fn along(self, (a, b): (f32, f32)) -> (f32, f32) {
        let (p, q) = ((a - self.offset) * self.sign, (b - self.offset) * self.sign);
        (p.min(q), p.max(q))
    }

    /// The stretches along a road `length` long of a pattern repeating every `period` of
    /// `s`, painted over `(from, to)` of each period: sorted, cut to the road.
    fn pattern(self, length: f32, period: f32, (from, to): (f32, f32)) -> Vec<(f32, f32)> {
        let (s0, s1) = (self.offset, self.offset + self.sign * length);
        let (lo, hi) = (s0.min(s1), s0.max(s1));
        let mut out: Vec<(f32, f32)> = ((lo / period).floor() as i64..=(hi / period).ceil() as i64)
            .map(|n| n as f32 * period)
            .map(|start| self.along((start + from, start + to)))
            .map(|(a, b)| (a.max(0.0), b.min(length)))
            .filter(|(a, b)| b - a > 1e-4)
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }
}

/// The road (and its end) road `r`'s end `e` runs on into, the dashes carrying on.
fn joint(roads: &[Road], r: usize, e: usize) -> Option<(usize, usize)> {
    roads[r].runs_into[e].or_else(|| goes_on(roads, r, e))
}

/// What one sees past beside the roads: per road, per point, how far from its centreline
/// the line of sight may pass on either side (`[left, right]` as seen along its points),
/// up to `SIGHT_CLEAR`: it stops at forest or scrub, or land rising above it (a cutting,
/// a hillside). Worked out for a road when first asked.
struct Beside<'a> {
    terrain: &'a Terrain,
    roads: Vec<std::cell::OnceCell<Vec<[f32; 2]>>>,
}

impl<'a> Beside<'a> {
    fn new(terrain: &'a Terrain) -> Self {
        Self {
            terrain,
            roads: (0..terrain.roads.len())
                .map(|_| Default::default())
                .collect(),
        }
    }

    /// Road `r`'s clearances, per point (each `CLEAR_EVERY`th looked at, the rest copied;
    /// a streamed map's from its layer, as they need the ground beside the whole road).
    fn of(&self, r: usize) -> &[[f32; 2]] {
        self.roads[r].get_or_init(|| {
            let n = self.terrain.roads[r].points.len();
            let looked = (self.terrain.overview())
                .and_then(|o| o.clearances(r))
                .filter(|c| c.len() == n.div_ceil(CLEAR_EVERY));
            let looked = match looked {
                Some(looked) => looked.to_vec(),
                None => self.looked(r),
            };
            (0..n).map(|i| looked[i / CLEAR_EVERY]).collect()
        })
    }

    /// Road `r`'s clearances at each `CLEAR_EVERY`th point.
    fn looked(&self, r: usize) -> Vec<[f32; 2]> {
        let road = &self.terrain.roads[r];
        (0..road.points.len())
            .step_by(CLEAR_EVERY)
            .map(|i| self.at(road, i))
            .collect()
    }

    /// The clearances beside a road's point `i`.
    fn at(&self, road: &Road, i: usize) -> [f32; 2] {
        let terrain = self.terrain;
        let n = road.points.len();
        let ahead = road.points[(i + 1).min(n - 1)] - road.points[i.saturating_sub(1)];
        let left = ahead.normalize_or_zero().perp();
        let (at, top) = (road.points[i], road.heights[i] + EYE);
        [1.0, -1.0].map(|side| {
            let mut d = road.width / 2.0 + 1.0;
            while d < SIGHT_CLEAR {
                let p = at + left * side * d;
                if !terrain.inside(p.x, p.y)
                    || matches!(terrain.land_class(p.x, p.y), SCRUB | FOREST)
                    || terrain.land(p.x, p.y).0 > top
                {
                    return d;
                }
                d += CLEAR_STEP;
            }
            SIGHT_CLEAR
        })
    }
}

/// Where one can't see far enough along road `r` to overtake (`SIGHT` by its limit, both
/// ways: over its heights, past its bends as far as what's `beside` lets one see), as
/// stretches along it, short gaps between them filled (`SOLID_FILL`). The line of sight
/// runs on into the roads beyond its ends (running on, or straight on across a node:
/// `straight_on`), and the road's stretch is judged as part of what's beyond it, so roads
/// running on agree where they meet.
fn blind(roads: &[Road], r: usize, houses: &Houses, beside: &Beside) -> Vec<(f32, f32)> {
    let road = &roads[r];
    let length = road.along[road.along.len() - 1];
    let reach = SIGHT + SOLID_FILL;
    // Points: where, their height, the clearances either side as seen along the line.
    type Point = (Vec2, f32, [f32; 2]);
    // The points beyond end `e`, going away from it, as far as `reach`.
    let beyond = |e: usize| {
        let mut out: Vec<Point> = Vec::new();
        let (mut at, mut total, mut walked) = ((r, e), 0.0, vec![r]);
        while total < reach {
            let Some((o, oe)) = joint(roads, at.0, at.1).or_else(|| straight_on(roads, at.0)[at.1])
            else {
                break;
            };
            if walked.contains(&o) {
                break;
            }
            walked.push(o);
            let (other, clear) = (&roads[o], beside.of(o));
            let n = other.points.len();
            let point = |i: usize| (other.points[i], other.heights[i], clear[i]);
            // (Going away from `e` means along the points from their first, else against.)
            if oe == 0 {
                out.extend((1..n).map(point));
            } else {
                out.extend((0..n - 1).rev().map(|i| {
                    let (p, h, [l, r]) = point(i);
                    (p, h, [r, l])
                }));
            }
            total += other.along[n - 1];
            at = (o, 1 - oe);
        }
        out
    };
    // The line from beyond the first end to beyond the last, along the points.
    let mut line: Vec<Point> = beyond(0);
    for p in &mut line {
        p.2 = [p.2[1], p.2[0]];
    }
    line.reverse();
    let start = line.len();
    let clear = beside.of(r);
    line.extend((0..road.points.len()).map(|i| (road.points[i], road.heights[i], clear[i])));
    line.extend(beyond(1));
    let mut at = vec![0.0f32];
    for pair in line.windows(2) {
        at.push(at[at.len() - 1] + pair[0].0.distance(pair[1].0));
    }
    let (from, to) = (at[start] - SOLID_FILL, at[start] + length + SOLID_FILL);
    // The line resampled every `SIGHT_STEP`.
    let first = at[0];
    let count = ((at[at.len() - 1] - first) / SIGHT_STEP).floor() as usize + 1;
    let mut k = 0;
    let samples: Vec<Point> = (0..count)
        .map(|i| {
            let t = first + i as f32 * SIGHT_STEP;
            while k + 2 < at.len() && at[k + 1] < t {
                k += 1;
            }
            let w = ((t - at[k]) / (at[k + 1] - at[k]).max(1e-6)).clamp(0.0, 1.0);
            let (a, b) = (line[k], line[k + 1]);
            let clear = [0, 1].map(|s| a.2[s].min(b.2[s]));
            (a.0.lerp(b.0, w), a.1 + (b.1 - a.1) * w, clear)
        })
        .collect();
    let full = network::limit(f32::INFINITY, false, false);
    // How far one sees from sample `i` along the samples `dir` (±1), up to `need`.
    let sees = |i: usize, dir: isize, need: f32| {
        let (eye, height, _) = samples[i];
        let (mut slope, mut j, mut cone): (f32, isize, Option<(Vec2, Vec2)>) =
            (f32::NEG_INFINITY, i as isize, None);
        loop {
            j += dir;
            let Some(&(p, h, clear)) = samples.get(j as usize).filter(|_| j >= 0) else {
                return f32::INFINITY;
            };
            let dist = (j - i as isize).unsigned_abs() as f32 * SIGHT_STEP;
            if dist > need {
                return f32::INFINITY;
            }
            // Over the road's heights: the car's top over every point before it, seen
            // from the eye.
            if (h - height) / dist < slope - 1e-6 {
                return dist;
            }
            slope = slope.max((h - height - EYE) / dist);
            // Past its bends: the car within the cone of directions that pass every point
            // before it within its clearances (`perp` of the way looked first).
            let v = p - eye;
            if let Some((right, left)) = cone
                && (right.perp_dot(v) < 0.0 || v.perp_dot(left) < 0.0)
            {
                return dist;
            }
            let (len, dir_v) = (v.length(), v.normalize_or_zero());
            let [l, r] = if dir > 0 { clear } else { [clear[1], clear[0]] };
            let turn = |c: f32, sign: f32| {
                let sin = (c / len.max(1e-3)).min(1.0);
                Vec2::new((1.0 - sin * sin).sqrt(), sign * sin).rotate(dir_v)
            };
            let (r, l) = (turn(r, -1.0), turn(l, 1.0));
            cone = Some(match cone {
                None => (r, l),
                Some((right, left)) => (
                    if right.perp_dot(r) > 0.0 { r } else { right },
                    if l.perp_dot(left) > 0.0 { l } else { left },
                ),
            });
        }
    };
    let mut blind = Vec::new();
    let mut village = (f32::NEG_INFINITY, false);
    for i in (0..samples.len()).step_by(2) {
        let t = first + i as f32 * SIGHT_STEP;
        if t < from || t > to {
            continue;
        }
        if t - village.0 >= BLOCK {
            village = (t, houses.built_up(samples[i].0));
        }
        let need = SIGHT * network::limit(road.width, false, village.1) / full;
        if sees(i, 1, need) < need || sees(i, -1, need) < need {
            let a = t - at[start];
            blind.push((a - SIGHT_STEP, a + SIGHT_STEP));
        }
    }
    let blind = fill(merge(blind), SOLID_FILL);
    within(&blind, &[(0.0, length)])
}

/// Stretches (sorted, apart) with the gaps shorter than `gap` between them filled.
fn fill(stretches: Vec<(f32, f32)>, gap: f32) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (a, b) in stretches {
        match out.last_mut() {
            Some(last) if a - last.1 < gap => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// Every road's `Phase`: along each chain of roads running on into each other, `s` counts
/// from the chain's first end.
fn phases(roads: &[Road]) -> Vec<Phase> {
    let length = |r: usize| roads[r].along[roads[r].along.len() - 1];
    let mut phases: Vec<Option<Phase>> = vec![None; roads.len()];
    for r in 0..roads.len() {
        if phases[r].is_some() {
            continue;
        }
        // Back to the chain's first end (once round, if it's a ring).
        let (mut c, mut out) = (r, 0);
        let mut walked = vec![r];
        while let Some((o, oe)) = joint(roads, c, out) {
            if walked.contains(&o) || phases[o].is_some() {
                break;
            }
            walked.push(o);
            (c, out) = (o, 1 - oe);
        }
        // Then along it: `s` is 0 at end `out` of road `c`.
        let (mut entered, mut s) = (out, 0.0);
        loop {
            let len = length(c);
            phases[c] = Some(if entered == 0 {
                Phase {
                    offset: s,
                    sign: 1.0,
                }
            } else {
                Phase {
                    offset: s + len,
                    sign: -1.0,
                }
            });
            s += len;
            match joint(roads, c, 1 - entered) {
                Some((o, oe)) if phases[o].is_none() => (c, entered) = (o, oe),
                _ => break,
            }
        }
    }
    phases.into_iter().map(Option::unwrap).collect()
}

/// One road's lines.
struct Paint {
    /// Whether it has lines along it (else only stop and give-way lines).
    #[cfg(test)]
    lined: bool,
    /// How much of its centre line would be dashed, and how much of that is solid instead
    /// (no overtaking: blind, before a stop or give-way line; m).
    #[cfg(test)]
    centre: (f32, f32),
    /// The width of its edge lines (m), which sets where its lanes lie.
    edge: f32,
    lines: Vec<Line>,
    /// Flat shapes painted on the lanes (turn arrows).
    shapes: Vec<Shape>,
}

/// A convex shape painted in a lane: its corners as (along, right of the lane's middle).
struct Shape {
    lane: usize,
    corners: Vec<(f32, f32)>,
    /// The stretch along it covers.
    from: f32,
    to: f32,
}

/// A line along (or a mark across) a road: where it lies across, and the stretches along
/// the road that are painted (sorted, apart).
#[derive(Debug)]
struct Line {
    across: Across,
    painted: Vec<(f32, f32)>,
}

/// Where a line's two sides lie across the road, right of the centreline (m): `q × reach +
/// m` each, where `reach` is how far the edge lines' middles are from the centreline (it
/// follows the road's width) and `q` is given by `at`.
#[derive(Clone, Copy, Debug)]
struct Across {
    at: [Pos; 2],
    m: [f32; 2],
}

/// A place across the road as a share of the reach (−1 the left edge line, 1 the right
/// one): fixed, or a line of the road's lane layout (its offset over the half width, so the
/// layout's edges are the edge lines), or a lane's middle.
#[derive(Clone, Copy, Debug)]
enum Pos {
    Reach(f32),
    Line(usize),
    Lane(usize),
}

impl Across {
    /// A line `width` wide at `at`.
    fn line(at: Pos, width: f32) -> Self {
        Self {
            at: [at; 2],
            m: [-width / 2.0, width / 2.0],
        }
    }
}

/// Where another road for cars meets a painted road at one of its points.
struct Meeting {
    along: f32,
    /// The painted road runs on beyond it (through the point, or into a road continuing
    /// it); else it ends there, at a crossing road.
    continues: bool,
    /// The painted road has a stop or give-way line here (it's the minor road), this far
    /// off: its centre line stops before that line too.
    yields: Option<f32>,
    /// Per road leaving the point to the side: how important it is, half the length of its
    /// mouth along the painted road (its half width over the sine of the angle), and its
    /// side (true: right), and the road.
    sides: Vec<(RoadClass, f32, bool, usize)>,
}

/// Whether a road can be painted at all: asphalt, for cars (not a sidewalk). Stop and
/// give-way lines go on any such road; the lines along it only on the classes that have
/// them (`lined`).
fn paintable(road: &Road) -> bool {
    road.kind == RoadKind::Asphalt && road.for_cars() && !road.raised
}

/// Whether a road gets lines along it: a paintable one of a main road's class.
fn lined(road: &Road) -> bool {
    paintable(road) && road.class <= RoadClass::Unclassified
}

/// Whether a road's cycle lanes are painted: a paintable road tagged with some, wide enough
/// to leave its cars `CORE` between them.
fn cycled(road: &Road) -> bool {
    let sides = road.cycle.iter().filter(|c| **c != CycleLane::None).count() as f32;
    let core = if road.oneway == 0 { CORE } else { CORE_ONE_WAY };
    paintable(road) && sides > 0.0 && road.width - sides * CYCLE_LANE >= core
}

/// A road for cars that makes a junction where it meets another.
fn joins(road: &Road) -> bool {
    road.for_cars() && !road.raised
}

/// The clearances beside every road with lines (`Beside`, at each `CLEAR_EVERY`th point),
/// worked out on a whole map for its layer (`stream::Overview::clearances`).
pub(crate) fn clearances(terrain: &Terrain) -> Vec<(u32, Vec<[f32; 2]>)> {
    let beside = Beside::new(terrain);
    (terrain.roads.iter().enumerate())
        .filter(|(_, road)| lined(road))
        .map(|(r, _)| (r as u32, beside.looked(r)))
        .collect()
}

impl Markings {
    pub fn new(terrain: &Terrain) -> Self {
        let roads = &terrain.roads;
        let key = |p: Vec2| (p * 100.0).round().as_ivec2();
        // The roads painted: those with lines, with cycle lanes, and those with a stop or
        // give-way line or a zebra.
        let mut painted: Vec<bool> = (roads.iter())
            .map(|road| lined(road) || cycled(road))
            .collect();
        let marks = (terrain.junction_lines.iter().map(|l| l.road))
            .chain(terrain.zebras.iter().map(|z| z.road));
        for r in marks {
            painted[r] |= paintable(&roads[r]);
        }
        // The points of the painted roads, and every road for cars through each.
        let mut at: std::collections::HashMap<IVec2, Vec<(usize, usize)>> = Default::default();
        for (r, road) in roads.iter().enumerate().filter(|(r, _)| painted[*r]) {
            for (i, &p) in road.points.iter().enumerate() {
                at.entry(key(p)).or_default().push((r, i));
            }
        }
        for (r, road) in roads.iter().enumerate() {
            if painted[r] || !joins(road) {
                continue;
            }
            for (i, &p) in road.points.iter().enumerate() {
                if let Some(there) = at.get_mut(&key(p)) {
                    there.push((r, i));
                }
            }
        }
        let mut meetings: Vec<Vec<Meeting>> = (0..roads.len()).map(|_| Vec::new()).collect();
        for there in at.values().filter(|t| t.len() > 1) {
            for &(r, i) in there.iter().filter(|(r, _)| painted[*r]) {
                if let Some(meeting) = meeting(roads, r, i, there) {
                    meetings[r].push(meeting);
                }
            }
        }
        for meetings in &mut meetings {
            meetings.sort_by(|a, b| a.along.total_cmp(&b.along));
        }
        for line in &terrain.junction_lines {
            if let Some(m) = junction_of(&meetings[line.road], line.along) {
                let meeting = &mut meetings[line.road][m];
                let off = (meeting.along - line.along).abs();
                meeting.yields = Some(meeting.yields.unwrap_or(0.0).max(off));
            }
        }
        // The ramps at a carriageway's ends: the other roads for cars there, but the
        // carriageways (how far along, the road).
        let ramps: Vec<Vec<(f32, usize)>> = (roads.iter().enumerate())
            .map(|(r, road)| {
                let mut ramps = Vec::new();
                if !road.shoulder {
                    return ramps;
                }
                for (i, along) in [
                    (0, 0.0),
                    (road.points.len() - 1, road.along[road.along.len() - 1]),
                ] {
                    for &(b, _) in at.get(&key(road.points[i])).into_iter().flatten() {
                        if b != r && !roads[b].shoulder && roads[b].for_cars() {
                            ramps.push((along, b));
                        }
                    }
                }
                ramps
            })
            .collect();
        let houses = Houses::new(terrain);
        let layouts = Layouts::new(terrain);
        let phases = phases(roads);
        let beside = Beside::new(terrain);
        let mut paint: Vec<Option<Paint>> = (roads.iter().enumerate())
            .zip(&meetings)
            .zip(&painted)
            .map(|(((r, road), meetings), &painted)| {
                painted.then(|| match lined(road) {
                    true => paint(
                        roads,
                        r,
                        layouts.get(r),
                        phases[r],
                        meetings,
                        &ramps[r],
                        &houses,
                        &beside,
                    ),
                    false => Paint {
                        #[cfg(test)]
                        lined: false,
                        #[cfg(test)]
                        centre: (0.0, 0.0),
                        edge: LINE,
                        lines: Vec::new(),
                        shapes: Vec::new(),
                    },
                })
            })
            .collect();
        for (r, paint) in paint.iter_mut().enumerate() {
            if let Some(paint) = paint.as_mut().filter(|_| cycled(&roads[r])) {
                let lanes = cycle_lanes(&roads[r], phases[r], &meetings[r], paint.edge);
                paint.lines.extend(lanes);
            }
        }
        for line in &terrain.junction_lines {
            let road = &roads[line.road];
            if let Some(paint) = paint[line.road].as_mut() {
                paint.lines.extend(junction_line(
                    road,
                    layouts.get(line.road),
                    &meetings[line.road],
                    line.along,
                    line.stop,
                    paint.edge,
                ));
            }
        }
        for zebra in &terrain.zebras {
            if let Some(paint) = paint[zebra.road].as_mut() {
                let (bars, clear) = zebra_bars(&roads[zebra.road], zebra.along);
                for line in &mut paint.lines {
                    line.painted = cut(&line.painted, &[clear]);
                }
                paint.lines.retain(|l| !l.painted.is_empty());
                paint.lines.extend(bars);
            }
        }
        Self {
            roads: paint,
            layouts,
            drains: Drains::new(terrain, &houses),
            #[cfg(test)]
            phases,
        }
    }

    /// Whether road `r` has any paint.
    pub fn paints(&self, r: usize) -> bool {
        self.roads.get(r).is_some_and(Option::is_some)
    }

    /// The paint on one segment of a road's ribbon into `mesh`: on its rows (`rows`, as
    /// drawn), `LIFT` above, but where better roads cover it (`covered`).
    pub(crate) fn segment(
        &self,
        strip: &Strip,
        r: usize,
        rows: &[Vec<Vec3>],
        covered: &[Vec<Vec2>],
        mesh: &mut FlatMesh,
    ) {
        self.drains.segment(strip, r, rows, covered, mesh);
        let Some(paint) = self.roads.get(r).and_then(Option::as_ref) else {
            return;
        };
        let (road, i, fine, across) = (strip.road, strip.i, strip.fine, strip.across);
        let (a0, a1) = (road.along[i], road.along[i + 1]);
        if a1 - a0 < 1e-4 {
            return;
        }
        // Each row's distance along, and how far its edge lines' middles are from the
        // centreline.
        let row_along = |k: usize| {
            if k == fine {
                a1
            } else {
                a0 + (a1 - a0) * k as f32 / fine as f32
            }
        };
        let widths: Vec<f32> = (0..=fine).map(|k| road.width_at(row_along(k))).collect();
        // Per row, the layout's lines as shares of the half width.
        let layout = self.layouts.get(r);
        let shares: Vec<Vec<f32>> = (0..=fine)
            .map(|k| {
                let section = layout.section(road, row_along(k));
                let half = (widths[k] / 2.0).max(1e-3);
                section.lines.iter().map(|l| l.offset / half).collect()
            })
            .collect();
        let q = |k: usize, at: Pos| match at {
            Pos::Reach(q) => q,
            Pos::Line(i) => shares[k][i],
            Pos::Lane(i) => (shares[k][i] + shares[k][i + 1]) / 2.0,
        };
        // The point on row `k` at `x` right of the centreline, on the ribbon as drawn.
        let on_row = |k: usize, x: f32| {
            let u = (x / (widths[k] / 2.0)).clamp(-1.0, 1.0);
            let j = (u + 1.0) / 2.0 * across as f32;
            let j0 = (j.floor() as usize).min(across - 1);
            rows[k][j0].lerp(rows[k][j0 + 1], j - j0 as f32)
        };
        let reach = |k: usize| widths[k] / 2.0 - EDGE_GAP - paint.edge / 2.0;
        // The point at `t` along, `m` right of `at`.
        let point = |t: f32, at: Pos, m: f32| {
            let f = ((t - a0) / (a1 - a0) * fine as f32).clamp(0.0, fine as f32);
            let k = (f.floor() as usize).min(fine - 1);
            let w = f - k as f32;
            let x = |k: usize| q(k, at) * reach(k) + m;
            on_row(k, x(k)).lerp(on_row(k + 1, x(k + 1)), w) + Vec3::Y * LIFT
        };
        // A line's two sides at `t` along.
        let sides = |t: f32, line: &Across| [0, 1].map(|s| point(t, line.at[s], line.m[s]));
        for line in &paint.lines {
            let first = line.painted.partition_point(|p| p.1 <= a0);
            for &(from, to) in line.painted[first..].iter().take_while(|p| p.0 < a1) {
                let (from, to) = (from.max(a0), to.min(a1));
                if to - from < 1e-3 {
                    continue;
                }
                let mut stops = vec![from];
                stops.extend((1..fine).map(row_along).filter(|&t| t > from && t < to));
                stops.push(to);
                for pair in stops.windows(2) {
                    let [l0, r0] = sides(pair[0], &line.across);
                    let [l1, r1] = sides(pair[1], &line.across);
                    for tri in [[l0, r0, l1], [r0, r1, l1]] {
                        uncovered(tri, covered, |tri| mesh.triangle(tri, PAINT));
                    }
                }
            }
        }
        // Shapes: cut at the rows, so they lie on the ribbon.
        for shape in paint.shapes.iter().filter(|s| s.to > a0 && s.from < a1) {
            let mut stops = vec![a0];
            stops.extend((1..fine).map(row_along));
            stops.push(a1);
            for pair in stops.windows(2) {
                let piece = clip(&shape.corners, pair[0], pair[1]);
                if piece.len() < 3 {
                    continue;
                }
                let at = Pos::Lane(shape.lane);
                let v: Vec<Vec3> = piece.iter().map(|&(t, m)| point(t, at, m)).collect();
                for i in 1..v.len() - 1 {
                    uncovered([v[0], v[i], v[i + 1]], covered, |tri| {
                        mesh.triangle(tri, PAINT)
                    });
                }
            }
        }
    }
}

/// What of a convex polygon (as (along, across)) lies between `lo` and `hi` along.
fn clip(corners: &[(f32, f32)], lo: f32, hi: f32) -> Vec<(f32, f32)> {
    let cut = |points: Vec<(f32, f32)>, inside: &dyn Fn(f32) -> f32| {
        let mut out = Vec::new();
        for i in 0..points.len() {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            let (da, db) = (inside(a.0), inside(b.0));
            if da >= 0.0 {
                out.push(a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                let s = da / (da - db);
                out.push((a.0 + (b.0 - a.0) * s, a.1 + (b.1 - a.1) * s));
            }
        }
        out
    };
    let above = cut(corners.to_vec(), &|t| t - lo);
    if above.len() < 3 {
        return above;
    }
    cut(above, &|t| hi - t)
}

/// How another road for cars meets painted road `r` at its point `i`, if that's a
/// junction (`there`: every road for cars through the point, and its point there).
fn meeting(roads: &[Road], r: usize, i: usize, there: &[(usize, usize)]) -> Option<Meeting> {
    // The ways out of the point along each road: (road, direction).
    let arms = |r: usize, i: usize| {
        let points = &roads[r].points;
        let n = points.len();
        let out = |j: usize| (points[j] - points[i]).normalize_or_zero();
        [(i > 0).then(|| out(i - 1)), (i + 1 < n).then(|| out(i + 1))]
            .into_iter()
            .flatten()
            .filter(|d| *d != Vec2::ZERO)
            .map(move |d| (r, d))
    };
    let own: Vec<(usize, Vec2)> = arms(r, i).collect();
    let others: Vec<(usize, Vec2)> = (there.iter())
        .filter(|&&(b, _)| b != r)
        .flat_map(|&(b, j)| arms(b, j))
        .collect();
    // Two ways out in all: a road running on into the next, no junction.
    if own.len() + others.len() < 3 || own.is_empty() {
        return None;
    }
    let road = &roads[r];
    // Along the road (towards its last point).
    let ahead = match own.as_slice() {
        [(_, back), (_, on)] => (*on - *back).normalize_or(*on),
        [(_, d)] if i == 0 => *d,
        [(_, d)] => -*d,
        _ => return None,
    };
    // Where it ends here, the road straightest on from it (within 45°) continues it.
    let outward = if i == 0 { -ahead } else { ahead };
    let continuation = (own.len() == 1)
        .then(|| {
            (others.iter().enumerate())
                .map(|(k, (_, d))| (k, d.dot(outward)))
                .filter(|&(_, cos)| cos > std::f32::consts::FRAC_1_SQRT_2)
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(k, _)| k)
        })
        .flatten();
    let continues = own.len() == 2 || continuation.is_some();
    let right = Vec2::new(-ahead.y, ahead.x);
    let sides = (others.iter().enumerate())
        .filter(|&(k, _)| Some(k) != continuation)
        .map(|(_, &(b, d))| {
            let sine = ahead.perp_dot(d).abs().max(0.5);
            let half = roads[b].width / 2.0 / sine;
            (roads[b].class, half, d.dot(right) > 0.0, b)
        })
        .collect();
    Some(Meeting {
        along: road.along[i],
        continues,
        yields: None,
        sides,
    })
}

/// The paint of road `r` (with its lane layout, where its dash patterns stand, where other
/// roads meet it, and on a carriageway the ramps at its ends: how far along, the road).
#[allow(clippy::too_many_arguments)]
fn paint(
    roads: &[Road],
    r: usize,
    layout: &Layout,
    phase: Phase,
    meetings: &[Meeting],
    ramps: &[(f32, usize)],
    houses: &Houses,
    beside: &Beside,
) -> Paint {
    let two_way = roads[r].oneway == 0;
    // Where the centre line is solid though it may be crossed: where one can't see far
    // enough to overtake, and before stop and give-way lines.
    let no_overtaking: Vec<(f32, f32)> = if two_way && layout.centre().is_some() {
        let before_lines = (meetings.iter()).filter_map(|m| {
            let off = m.yields?;
            Some((m.along - off - YIELD_SOLID, m.along + off + YIELD_SOLID))
        });
        fill(
            merge(
                blind(roads, r, houses, beside)
                    .into_iter()
                    .chain(before_lines)
                    .collect(),
            ),
            SOLID_FILL,
        )
    } else {
        Vec::new()
    };
    let road = &roads[r];
    let ramp = |b: usize| ramps.iter().any(|&(_, c)| c == b);
    let length = road.along[road.along.len() - 1];
    let motorway = road.class == RoadClass::Motorway;
    // The blocks (along the road, sorted) and whether each is in a village (judged at its
    // middle).
    let block: Vec<(f32, f32)> = phase.pattern(length, BLOCK, (0.0, BLOCK));
    let village: Vec<bool> = (block.iter())
        .map(|&(a, b)| houses.built_up(point_at(road, (a + b) / 2.0)))
        .collect();
    let blocks = 0..block.len();
    // Unclassified roads are painted outside villages only.
    let bare = |b: usize| village[b] && road.class == RoadClass::Unclassified;
    let edge = if motorway { MOTORWAY_EDGE } else { LINE };
    let mut lines = Vec::new();
    // The lines between the lanes: dashed in the road's pattern, solid where the lanes
    // say so, Leitlinien along turn lanes.
    let width = if motorway { MOTORWAY_LANE } else { LINE };
    let unbare: Vec<(f32, f32)> = merge(
        blocks
            .clone()
            .filter(|&b| !bare(b))
            .map(|b| block[b])
            .collect(),
    );
    // Dashes at the start of each block (in `s`).
    let rural = phase.pattern(length, BLOCK, (0.0, RURAL_DASH));
    let in_village = merge(
        [0.0, BLOCK / 2.0]
            .into_iter()
            .flat_map(|at| phase.pattern(length, BLOCK, (at, at + VILLAGE_DASH)))
            .collect(),
    );
    let dashes: Vec<(f32, f32)> = merge(
        blocks
            .clone()
            .filter(|&b| !bare(b))
            .flat_map(|b| {
                let pattern = if village[b] && !motorway {
                    &in_village
                } else {
                    &rural
                };
                within(pattern, &[block[b]])
            })
            .collect(),
    );
    // Turn lanes end at a junction at this end (0 first point, 1 last).
    let pocket_ends = |along: f32| {
        let end = if along < 0.5 {
            0
        } else if along > length - 0.5 {
            1
        } else {
            return false;
        };
        let at = if end == 0 { 0.0 } else { length };
        (layout.lanes.iter()).any(|l| {
            turn_only(&l.lane) && Layout::exit(l.way) == Some(end) && l.open(at, length) > 0.5
        })
    };
    let gaps: Vec<(f32, f32)> = if two_way {
        meetings
            .iter()
            .flat_map(|m| {
                let pocket = pocket_ends(m.along);
                (m.sides.iter())
                    .filter(move |(class, ..)| {
                        !m.continues || m.yields.is_some() || *class <= road.class || pocket
                    })
                    .map(|&(_, half, ..)| {
                        let line = m
                            .yields
                            .map_or(0.0, |off| off + STOP_WIDTH / 2.0 + JUNCTION_GAP);
                        let half = (half + JUNCTION_GAP).max(line);
                        (m.along - half, m.along + half)
                    })
            })
            .collect()
    } else {
        Vec::new()
    };
    let pieces = layout.pieces();
    // Beside a merge or exit lane in the shoulder's place: broad dashes.
    let broad_dashes = phase.pattern(length, 2.0 * BROAD_DASH, (0.0, BROAD_DASH));
    // (How much of the centre line would be dashed, and how much of it is solid instead.)
    #[cfg(test)]
    let mut centre = (0.0, 0.0);
    for k in 1..layout.lanes.len() {
        let (mut solid, mut dashed, mut leit) = (Vec::new(), Vec::new(), Vec::new());
        let mut broad = false;
        for &(a, b) in &pieces {
            let mid = (a + b) / 2.0;
            let (kind, keep) = layout.line_in_piece(k, mid);
            // (Edges, also beside a shoulder, are painted below.)
            let Some(kind) = kind.filter(|&kind| kind != LineKind::Edge) else {
                continue;
            };
            let swap = |i: usize| layout.lanes[i].kind == Kind::Swap;
            let next = (k..layout.lanes.len()).find(|&i| layout.lanes[i].open(mid, length) > 0.0);
            let beside_swap = motorway && (swap(k - 1) || next.is_some_and(swap));
            broad |= beside_swap;
            let turns = |i: usize| turn_only(&layout.lanes[i].lane);
            // Beside a merge or exit lane always dashed, whatever `change:lanes` says (on
            // Gerach it marks the merge lanes' first stretch no-change).
            if keep && !beside_swap {
                solid.push((a, b));
            } else if kind == LineKind::Between && !beside_swap && (turns(k - 1) || turns(k)) {
                leit.extend(leitlinie(layout, layout.lanes[k - 1].way, a, b));
            } else if kind == LineKind::Centre {
                solid.extend(within(&[(a, b)], &no_overtaking));
                dashed.extend(cut(&[(a, b)], &no_overtaking));
                #[cfg(test)]
                {
                    let sum = |s: Vec<(f32, f32)>| s.iter().map(|(a, b)| b - a).sum::<f32>();
                    let shown = cut(&within(&[(a, b)], &unbare), &gaps);
                    centre.0 += sum(shown.clone());
                    centre.1 += sum(within(&shown, &no_overtaking));
                }
            } else {
                dashed.push((a, b));
            }
        }
        let pattern = if broad { &broad_dashes } else { &dashes };
        let painted = merge(
            within(pattern, &merge(dashed))
                .into_iter()
                .chain(within(&unbare, &merge(solid)))
                .chain(within(&leit, &unbare))
                .collect(),
        );
        let painted = cut(&painted, &gaps);
        if !painted.is_empty() {
            lines.push(Line {
                across: Across::line(Pos::Line(k), if broad { BROAD } else { width }),
                painted,
            });
        }
    }
    // Edge lines, outside villages and on motorways.
    if motorway || road.oneway != 0 || layout.centre().is_some() {
        let solid: Vec<(f32, f32)> = merge(
            blocks
                .clone()
                .filter(|&b| motorway || !village[b])
                .map(|b| block[b])
                .collect(),
        );
        for right in [false, true] {
            let mouths: Vec<(f32, f32)> = merge(
                meetings
                    .iter()
                    .filter(|m| m.continues)
                    .flat_map(|m| {
                        (m.sides.iter())
                            .filter(move |s| s.2 == right && !(right && ramp(s.3)))
                            .map(|&(_, half, ..)| {
                                let half = half + MOUTH_CORNER;
                                (m.along - half, m.along + half)
                            })
                    })
                    .collect(),
            );
            // Across a mouth, dashes counted from the road's start.
            let mouth_dashes: Vec<(f32, f32)> = mouths
                .iter()
                .flat_map(|&(a, b)| {
                    let first = (a / (2.0 * MOUTH_DASH)).floor() as i32;
                    let last = (b / (2.0 * MOUTH_DASH)).ceil() as i32;
                    (first..=last).filter_map(move |n| {
                        let start = n as f32 * 2.0 * MOUTH_DASH;
                        let (from, to) = (start.max(a), (start + MOUTH_DASH).min(b));
                        (to > from).then_some((from, to))
                    })
                })
                .collect();
            let painted = merge(
                cut(&solid, &mouths)
                    .into_iter()
                    .chain(within(&mouth_dashes, &solid))
                    .collect(),
            );
            // Which line is the edge: the outermost edge of the layout that side (on the
            // motorway the line beside the shoulder where it's open).
            let mut at: Vec<(usize, (f32, f32))> = Vec::new();
            for &(a, b) in &pieces {
                let mid = (a + b) / 2.0;
                let mut edges = (0..=layout.lanes.len())
                    .filter(|&k| layout.line_in_piece(k, mid).0 == Some(LineKind::Edge));
                let k = if right {
                    edges.next_back()
                } else {
                    edges.next()
                };
                // Where a ramp joins or leaves, the shoulder turns into the merge or exit
                // lane under the ramp's mouth: the edge stays at the road's edge (cut
                // where the ramp comes in, below) rather than swinging across the mouth.
                let n = layout.lanes.len();
                let k = k.map(|k| {
                    let shoulder = layout.lanes[n - 1].open(mid, length);
                    let at_ramp = ramps.iter().any(|&(end, _)| (mid - end).abs() < RAMP_REACH);
                    if right && road.shoulder && at_ramp && shoulder < 0.999 {
                        n
                    } else {
                        k
                    }
                });
                if let Some(k) = k {
                    at.push((k, (a, b)));
                }
            }
            // The road's edge isn't painted where a ramp's ribbon covers it.
            let inside = if right {
                under_ramps(roads, road, layout, ramps)
            } else {
                Vec::new()
            };
            let mut ks: Vec<usize> = at.iter().map(|a| a.0).collect();
            ks.sort_unstable();
            ks.dedup();
            for k in ks {
                let stretches = merge(at.iter().filter(|a| a.0 == k).map(|a| a.1).collect());
                let mut painted = within(&painted, &stretches);
                if k == layout.lanes.len() && !inside.is_empty() {
                    // (No stubs left between a ramp's mouth and where the edge moves.)
                    painted = cut(&painted, &inside);
                    painted.retain(|&(a, b)| {
                        b - a >= RAMP_STUB
                            || ramps.iter().all(|&(end, _)| (a - end).abs() > RAMP_REACH)
                    });
                }
                if !painted.is_empty() {
                    lines.push(Line {
                        across: Across::line(Pos::Line(k), edge),
                        painted,
                    });
                }
            }
        }
    }
    let shapes = (0..layout.lanes.len())
        .flat_map(|k| arrows(layout, k, &unbare))
        .collect();
    Paint {
        #[cfg(test)]
        lined: true,
        #[cfg(test)]
        centre,
        edge,
        lines,
        shapes,
    }
}

/// The lines of a road's cycle lanes (`Road::cycle`): `CYCLE_LANE` inside its edges (with
/// edge lines `edge` wide), dashed (counted in its `phase`) or solid, not across the mouths
/// of side roads on their side nor into a junction the road ends at.
fn cycle_lanes(road: &Road, phase: Phase, meetings: &[Meeting], edge: f32) -> Vec<Line> {
    let length = road.along[road.along.len() - 1];
    let mut lines = Vec::new();
    for (right, lane) in [false, true].into_iter().zip(road.cycle) {
        let (width, painted) = match lane {
            CycleLane::None => continue,
            CycleLane::Advisory => (
                LINE,
                phase.pattern(length, 2.0 * CYCLE_DASH, (0.0, CYCLE_DASH)),
            ),
            CycleLane::Exclusive => (CYCLE_BROAD, vec![(0.0, length)]),
        };
        let gaps: Vec<(f32, f32)> = (meetings.iter())
            .flat_map(|m| {
                (m.sides.iter())
                    .filter(move |side| !m.continues || side.2 == right)
                    .map(move |&(_, half, ..)| {
                        let half = half
                            + if m.continues {
                                MOUTH_CORNER
                            } else {
                                JUNCTION_GAP
                            };
                        (m.along - half, m.along + half)
                    })
            })
            .collect();
        let painted = cut(&painted, &gaps);
        if painted.is_empty() {
            continue;
        }
        // From the edge line's middle out to the road's edge, then in.
        let m = EDGE_GAP + edge / 2.0 - CYCLE_LANE;
        let (at, m) = if right {
            (Pos::Reach(1.0), m)
        } else {
            (Pos::Reach(-1.0), -m)
        };
        lines.push(Line {
            across: Across {
                at: [at; 2],
                m: [m - width / 2.0, m + width / 2.0],
            },
            painted,
        });
    }
    lines
}

/// A zebra crossing `along` a road: its bars across the whole road (as lines along it,
/// centred), and the stretch other paint keeps off.
fn zebra_bars(road: &Road, along: f32) -> (Vec<Line>, (f32, f32)) {
    let length = if road.class >= RoadClass::Residential {
        ZEBRA_SHORT
    } else {
        ZEBRA_LENGTH
    };
    let road_length = road.along[road.along.len() - 1];
    let half = length / 2.0;
    let along = along.clamp(half, (road_length - half).max(half));
    let painted = vec![(along - half, along + half)];
    let count = ((road.width_at(along) - 2.0 * ZEBRA_EDGE + ZEBRA_BAR) / (2.0 * ZEBRA_BAR))
        .floor()
        .max(0.0) as usize;
    let first = -(2.0 * count as f32 - 1.0) * ZEBRA_BAR / 2.0;
    let bars = (0..count)
        .map(|k| {
            let x = first + 2.0 * k as f32 * ZEBRA_BAR;
            Line {
                across: Across {
                    at: [Pos::Reach(0.0); 2],
                    m: [x, x + ZEBRA_BAR],
                },
                painted: painted.clone(),
            }
        })
        .collect();
    let clear = half + ZEBRA_CLEAR;
    (bars, (along - clear, along + clear))
}

/// A Leitlinie along a turn lane driving `way`, from `a` to `b` along the road: dashes
/// `TURN_DASH` long with gaps as long, `TURN_NEAR_DASH` within `TURN_NEAR` of the junction
/// ahead, counted from the junction (so the pattern runs on across the roads running on).
fn leitlinie(layout: &Layout, way: Way, a: f32, b: f32) -> Vec<(f32, f32)> {
    let (Some(da), Some(db)) = (layout.to_junction(way, a), layout.to_junction(way, b)) else {
        return vec![(a, b)];
    };
    let (lo, hi) = (da.min(db), da.max(db));
    // In distances to the junction.
    let mut out = Vec::new();
    let mut d = 0.0;
    while d < hi {
        let dash = if d < TURN_NEAR {
            TURN_NEAR_DASH
        } else {
            TURN_DASH
        };
        let (from, to) = (d.max(lo), (d + dash).min(hi));
        if to > from {
            out.push((from, to));
        }
        d += 2.0 * dash;
    }
    // Back to along the road.
    let t = |d: f32| a + (d - da) / (db - da) * (b - a);
    let mut out: Vec<(f32, f32)> = (out.into_iter())
        .map(|(x, y)| {
            let (p, q) = (t(x), t(y));
            (p.min(q), p.max(q))
        })
        .collect();
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    out
}

/// The turn arrows on lane `k` (from its `turn:lanes`: left, through, right and their
/// combinations): tips `ARROW_FIRST` and `ARROW_PITCH` further before the junction it
/// drives towards, where the lane is open all along the arrow, not where the road is bare
/// (`unbare`: where it's painted).
fn arrows(layout: &Layout, k: usize, unbare: &[(f32, f32)]) -> Vec<Shape> {
    let lane = &layout.lanes[k];
    let turns = lane.lane.turns;
    let drawn = turn::LEFT | turn::THROUGH | turn::RIGHT;
    if turns & drawn == 0 || turns & !drawn != 0 {
        return Vec::new();
    }
    let (sign, exit_along) = match lane.way {
        Way::Forward => (1.0, layout.length + layout.beyond[1]),
        Way::Backward => (-1.0, -layout.beyond[0]),
        Way::Both => return Vec::new(),
    };
    let length = layout.length;
    let mut shapes = Vec::new();
    for n in 0..2 {
        let tip = exit_along - sign * (ARROW_FIRST + n as f32 * ARROW_PITCH);
        let base = tip - sign * ARROW_LENGTH;
        let (from, to) = (tip.min(base), tip.max(base));
        if to <= 0.0 || from >= length {
            continue;
        }
        // Open all along it (on this road; the rest is the next road's), and painted.
        let open = (0..=4).all(|i| {
            let t = (from + (to - from) * i as f32 / 4.0).clamp(0.0, length);
            lane.open(t, length) > 0.99
        });
        let painted = (unbare.iter()).any(|&(a, b)| a <= from.max(0.0) && b >= to.min(length));
        if !open || !painted {
            continue;
        }
        for corners in arrow(turns) {
            // From the arrow's (forward, right) to (along, right of the lane's middle).
            let corners: Vec<(f32, f32)> = (corners.iter())
                .map(|&(u, v)| (base + sign * u, sign * v))
                .collect();
            shapes.push(Shape {
                lane: k,
                from,
                to,
                corners: wound(corners),
            });
        }
    }
    shapes
}

/// An arrow for `turns` as convex pieces, in (forward from its base, right) (m).
fn arrow(turns: u8) -> Vec<Vec<(f32, f32)>> {
    let half = ARROW_STEM / 2.0;
    let through = turns & turn::THROUGH != 0;
    let mut pieces = Vec::new();
    // The stem, with a head straight on.
    let head_at = ARROW_LENGTH - ARROW_HEAD_LENGTH;
    let stem = if through { head_at } else { head_at * 0.75 };
    pieces.push(vec![(0.0, -half), (stem, -half), (stem, half), (0.0, half)]);
    if through {
        let w = ARROW_HEAD / 2.0;
        pieces.push(vec![(head_at, -w), (ARROW_LENGTH, 0.0), (head_at, w)]);
    }
    // Arms to the side at 45°, each with a smaller head.
    for (bit, side) in [(turn::LEFT, -1.0), (turn::RIGHT, 1.0)] {
        if turns & bit == 0 {
            continue;
        }
        let from = Vec2::new(if through { head_at * 0.55 } else { stem - half }, 0.0);
        let dir = Vec2::new(1.0, side).normalize();
        let normal = Vec2::new(-dir.y, dir.x);
        let arm = 0.8;
        let end = from + dir * arm;
        let p = |v: Vec2| (v.x, v.y);
        pieces.push(vec![
            p(from - normal * half),
            p(end - normal * half),
            p(end + normal * half),
            p(from + normal * half),
        ]);
        let w = ARROW_HEAD * 0.45;
        let tip = end + dir * ARROW_HEAD_LENGTH * 0.6;
        pieces.push(vec![p(end - normal * w), p(tip), p(end + normal * w)]);
    }
    pieces
}

/// A polygon (along, across) wound as the lines' triangles are.
fn wound(mut corners: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let n = corners.len();
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (corners[i], corners[(i + 1) % n]);
            a.0 * b.1 - a.1 * b.0
        })
        .sum();
    if area > 0.0 {
        corners.reverse();
    }
    corners
}

/// The stop or give-way line `along` road `road`, across the half that drives towards the
/// junction it belongs to (the whole road where it's one way that way): none if there's no
/// junction near, the road is one way the other way, or it's tagged on a junction's own
/// point the road passes through (which way is in isn't known).
fn junction_line(
    road: &Road,
    layout: &Layout,
    meetings: &[Meeting],
    along: f32,
    stop: bool,
    edge: f32,
) -> Vec<Line> {
    let length = road.along[road.along.len() - 1];
    let Some(meeting) = junction_of(meetings, along).map(|m| &meetings[m]) else {
        return Vec::new();
    };
    let to_meeting = meeting.along - along;
    // Driving along the road (towards its last point) reaches the junction.
    let ahead = if to_meeting.abs() > 0.5 {
        to_meeting > 0.0
    } else if meeting.continues {
        return Vec::new();
    } else {
        meeting.along > length / 2.0
    };
    if (road.oneway == 1 && !ahead) || (road.oneway == -1 && ahead) {
        return Vec::new();
    }
    // Clear of the crossing road.
    let clear = (meeting.sides.iter()).fold(0.0f32, |c, s| c.max(s.1)) + JUNCTION_CLEAR;
    let mut at = along;
    if (meeting.along - at).abs() < clear {
        at = if ahead {
            meeting.along - clear
        } else {
            meeting.along + clear
        };
    }
    let half = STOP_WIDTH / 2.0;
    let at = at.clamp(half, (length - half).max(half));
    let painted = vec![(at - half, at + half)];
    // Across from the centre line (one way: the other edge) to the edge on the right
    // driving in, as far as the edge line's outer side.
    let outer = edge / 2.0;
    let centre = layout.centre().map_or(Pos::Reach(0.0), Pos::Line);
    let (at_q, m) = match (road.oneway != 0, ahead) {
        (true, _) => ([Pos::Reach(-1.0), Pos::Reach(1.0)], [-outer, outer]),
        (false, true) => ([centre, Pos::Reach(1.0)], [0.0, outer]),
        (false, false) => ([Pos::Reach(-1.0), centre], [-outer, 0.0]),
    };
    if stop {
        return vec![Line {
            across: Across { at: at_q, m },
            painted,
        }];
    }
    // Give way: blocks from that edge in, as many as fit at the line.
    let width = road.width_at(at);
    let reach = width / 2.0 - EDGE_GAP - edge / 2.0;
    let section = layout.section(road, at);
    let q = at_q.map(|p| match p {
        Pos::Reach(q) => q,
        Pos::Line(i) => section.lines[i].offset / (width / 2.0),
        Pos::Lane(_) => 0.0,
    });
    let span = (q[1] - q[0]) * reach + m[1] - m[0];
    let pitch = GIVE_WAY_BLOCK + GIVE_WAY_GAP;
    let count = ((span + GIVE_WAY_GAP) / pitch).floor() as usize;
    let right = ahead || road.oneway != 0;
    (0..count)
        .map(|n| {
            let inner = outer - n as f32 * pitch;
            let across = if right {
                Across {
                    at: [Pos::Reach(1.0); 2],
                    m: [inner - GIVE_WAY_BLOCK, inner],
                }
            } else {
                Across {
                    at: [Pos::Reach(-1.0); 2],
                    m: [-inner, -inner + GIVE_WAY_BLOCK],
                }
            };
            Line {
                across,
                painted: painted.clone(),
            }
        })
        .collect()
}

/// The junction (of a road's `meetings`) a stop or give-way line `along` it belongs to: the
/// nearest within `JUNCTION_REACH`.
fn junction_of(meetings: &[Meeting], along: f32) -> Option<usize> {
    (0..meetings.len())
        .filter(|&m| (meetings[m].along - along).abs() < JUNCTION_REACH)
        .min_by(|&a, &b| {
            let off = |m: usize| (meetings[m].along - along).abs();
            off(a).total_cmp(&off(b))
        })
}

/// The stretches of a carriageway along which its right edge lies on one of the ramps at
/// its ends (on its ribbon, within `RAMP_REACH` of the end).
fn under_ramps(
    roads: &[Road],
    road: &Road,
    layout: &Layout,
    ramps: &[(f32, usize)],
) -> Vec<(f32, f32)> {
    let length = road.along[road.along.len() - 1];
    let n = layout.lanes.len();
    let mut inside = Vec::new();
    for &(end, b) in ramps {
        let ramp = &roads[b];
        let on_ramp = |p: Vec2| {
            (0..ramp.points.len() - 1).any(|i| {
                let (a, c) = (ramp.points[i], ramp.points[i + 1]);
                let d = c - a;
                let t = ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
                let width = ramp.width_at(ramp.along[i] + t * (ramp.along[i + 1] - ramp.along[i]));
                p.distance(a + d * t) < width / 2.0
            })
        };
        let (from, to) = ((end - RAMP_REACH).max(0.0), (end + RAMP_REACH).min(length));
        let steps = ((to - from) / RAMP_STEP).ceil() as usize;
        for s in 0..steps {
            let (a, c) = (
                from + s as f32 * RAMP_STEP,
                (from + (s + 1) as f32 * RAMP_STEP).min(to),
            );
            let mid = (a + c) / 2.0;
            let ahead = (point_at(road, mid + 0.5) - point_at(road, mid - 0.5)).normalize_or_zero();
            let right = Vec2::new(-ahead.y, ahead.x);
            let offset = layout.section(road, mid).lines[n].offset;
            if on_ramp(point_at(road, mid) + right * offset) {
                inside.push((a, c));
            }
        }
    }
    merge(inside)
}

/// The point `along` metres along a road's centreline.
fn point_at(road: &Road, along: f32) -> Vec2 {
    let (points, at) = (&road.points, &road.along);
    let i = at
        .partition_point(|&a| a <= along)
        .clamp(1, points.len() - 1);
    let span = (at[i] - at[i - 1]).max(1e-6);
    points[i - 1].lerp(points[i], ((along - at[i - 1]) / span).clamp(0.0, 1.0))
}

/// Stretches sorted and joined where they touch or overlap.
fn merge(mut stretches: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    stretches.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (a, b) in stretches {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// What of the stretches `from` (sorted, apart) lies outside every one of `cuts`.
fn cut(from: &[(f32, f32)], cuts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let cuts = merge(cuts.to_vec());
    let mut out = Vec::new();
    for &(a, b) in from {
        let mut start = a;
        for &(c, d) in cuts.iter().filter(|c| c.1 > a && c.0 < b) {
            if c > start {
                out.push((start, c));
            }
            start = start.max(d);
        }
        if b > start {
            out.push((start, b));
        }
    }
    out
}

/// What of the stretches `from` lies inside `inside` (sorted, apart).
fn within(from: &[(f32, f32)], inside: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for &(a, b) in from {
        for &(c, d) in inside.iter().filter(|c| c.1 > a && c.0 < b) {
            out.push((a.max(c), b.min(d)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::RoadRibbons;

    /// Every chunk's paint, with the ribbons' triangles and the longest a chunk took (s).
    fn paint_everywhere(terrain: &Terrain) -> (FlatMesh, usize, f32, usize) {
        let (ribbons, markings) = (RoadRibbons::new(terrain), Markings::new(terrain));
        let (mut paint, mut roads, mut slowest, mut at) = (FlatMesh::default(), 0, 0.0, 0);
        for index in 0..terrain.chunk_count() {
            let (mut ribbon, mut structure, mut here) = Default::default();
            let start = std::time::Instant::now();
            let some = Some((&markings, &mut here));
            ribbons.mesh_painted(terrain, index, &mut ribbon, &mut structure, some);
            let took = start.elapsed().as_secs_f32();
            if took > slowest {
                (slowest, at) = (took, index);
            }
            roads += ribbon.triangles();
            paint.append(here);
        }
        (paint, roads, slowest, at)
    }

    /// A long left-hand curve (400 m along, from (0, 200) northwards) of a secondary road
    /// 6.5 m wide in open country.
    fn curve(radius: f32) -> Terrain {
        let points = (0..=400)
            .map(|k| {
                let angle = k as f32 / radius;
                radius * Vec2::new(angle.cos(), -angle.sin()) + Vec2::new(-radius, 200.0)
            })
            .collect();
        Terrain::flat().with_road(points, 6.5, RoadClass::Secondary, (0, 0))
    }

    /// The stretches (as angles around the curve's centre, in metres along its middle) of
    /// the paint whose vertices lie `offset` from the middle line of the curve of `radius`
    /// (± 2 cm).
    fn stretches_at(paint: &FlatMesh, radius: f32, offset: f32) -> Vec<(f32, f32)> {
        let centre = Vec2::new(-radius, 200.0);
        let mut pieces = Vec::new();
        for tri in paint.positions.chunks(3) {
            let flat: Vec<Vec2> = tri.iter().map(|p| Vec2::new(p[0], p[2]) - centre).collect();
            let on = flat
                .iter()
                .all(|p| (p.length() - radius - offset).abs() < 0.08);
            if on {
                let at = flat.iter().map(|p| (-p.y).atan2(p.x) * radius);
                let (lo, hi) = at.fold((f32::MAX, f32::MIN), |(l, h), a| (l.min(a), h.max(a)));
                pieces.push((lo, hi));
            }
        }
        pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
        merge_touching(pieces)
    }

    /// (A wide curve: one sees far enough round it to overtake.)
    #[test]
    fn dashes_keep_their_length_along_a_curve() {
        let radius = 1500.0;
        let (paint, ..) = paint_everywhere(&curve(radius));
        let dashes = stretches_at(&paint, radius, 0.0);
        assert!(dashes.len() >= 20, "{dashes:?}");
        for d in &dashes[..dashes.len() - 1] {
            assert!((d.1 - d.0 - RURAL_DASH).abs() < RURAL_DASH * 0.02, "{d:?}");
        }
        for pair in dashes.windows(2) {
            let gap = pair[1].0 - pair[0].1;
            assert!((gap - (BLOCK - RURAL_DASH)).abs() < 0.24, "{pair:?}");
        }
        // The edge lines are solid all the way (on the outside of the curve, the edge's
        // line runs a little longer than the middle).
        let reach = 6.5 / 2.0 - EDGE_GAP - LINE / 2.0;
        for side in [-reach, reach] {
            let edge = stretches_at(&paint, radius, side);
            assert_eq!(edge.len(), 1, "{edge:?}");
            assert!((edge[0].1 - edge[0].0 - 400.0).abs() < 0.5, "{edge:?}");
        }
    }

    /// The painted stretches of road `r`'s centre line.
    fn centre_line(markings: &Markings, r: usize) -> Vec<(f32, f32)> {
        let centre = markings.layouts.get(r).centre().unwrap();
        (markings.roads[r].as_ref().unwrap().lines.iter())
            .find(|l| matches!(l.across.at[0], Pos::Line(k) if k == centre))
            .map(|l| l.painted.clone())
            .unwrap_or_default()
    }

    /// A secondary road 6.5 m wide along x from −500 to 500, its heights `height(x)`.
    fn straight(height: impl Fn(f32) -> f32) -> Terrain {
        let points: Vec<Vec2> = (0..=1000)
            .map(|k| Vec2::new(k as f32 - 500.0, 0.0))
            .collect();
        let heights = points.iter().map(|p| height(p.x)).collect();
        let mut terrain = Terrain::flat().with_road(points, 6.5, RoadClass::Secondary, (0, 0));
        terrain.roads[0].heights = heights;
        terrain
    }

    /// Where one can't see 250 m ahead or back (a 100 km/h road), the centre line is
    /// solid: round a bend of 150 m radius, over a crest; a straight flat road is dashed.
    #[test]
    fn the_centre_line_is_solid_where_one_cant_see_to_overtake() {
        let long =
            |s: &[(f32, f32)], from: f32, to: f32| s.iter().any(|p| p.0 <= from && p.1 >= to);
        let dashed = |s: &[(f32, f32)]| s.iter().all(|p| p.1 - p.0 < RURAL_DASH + 0.01);
        // The bend: solid all round (looking back round it from near its ends too).
        let bend = Markings::new(&curve(150.0));
        let line = centre_line(&bend, 0);
        assert!(long(&line, 2.0, 398.0), "{line:?}");
        // The crest: a parabola over ±150 m (the sight over it 155 m), 5 % grades beyond.
        let crest = straight(|x| {
            let x = x.abs();
            if x < 150.0 {
                -x * x / 6000.0
            } else {
                -3.75 - 0.05 * (x - 150.0)
            }
        });
        let markings = Markings::new(&crest);
        let line = centre_line(&markings, 0);
        assert!(long(&line, 300.0, 700.0), "{line:?}");
        let (before, after): (Vec<_>, Vec<_>) = (line.iter())
            .filter(|p| p.1 < 150.0 || p.0 > 850.0)
            .partition(|p| p.1 < 150.0);
        assert!(before.len() >= 5 && dashed(&before), "{line:?}");
        assert!(after.len() >= 5 && dashed(&after), "{line:?}");
        let (made, solid) = markings.roads[0].as_ref().unwrap().centre;
        println!("crest: {solid:.0} m of {made:.0} m solid");
        // Flat and straight: dashed all along.
        let flat = Markings::new(&straight(|_| 0.1));
        let line = centre_line(&flat, 0);
        assert!(line.len() > 50 && dashed(&line), "{line:?}");
    }

    /// A cycle lane each side of a service road (bare but for them), 8 m wide: on the left
    /// a Schutzstreifen (dashed 1 m, 1 m), on the right a Radfahrstreifen (broad, solid),
    /// both with their middle 1.5 m inside the edge.
    #[test]
    fn cycle_lanes_are_painted_inside_the_edges() {
        let points = (0..=100).map(|k| Vec2::new(k as f32, 0.0)).collect();
        let mut terrain = Terrain::flat().with_road(points, 8.0, RoadClass::Service, (0, 0));
        terrain.roads[0].cycle = [CycleLane::Advisory, CycleLane::Exclusive];
        let (paint, ..) = paint_everywhere(&terrain);
        // Along x, z = 0 the middle: the left side (as along the points) is −z.
        let along = |z: f32, width: f32| {
            let mut pieces: Vec<(f32, f32)> = (paint.positions.chunks(3))
                .filter(|t| {
                    let (lo, hi) = (t.iter())
                        .fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[2]), h.max(p[2])));
                    lo > z - width / 2.0 - 0.01 && hi < z + width / 2.0 + 0.01
                })
                .map(|t| {
                    (t.iter()).fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[0]), h.max(p[0])))
                })
                .collect();
            pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
            merge_touching(pieces)
        };
        let left = along(-2.5, LINE);
        assert_eq!(left.len(), 50, "{left:?}");
        assert!(left.iter().all(|p| (p.1 - p.0 - CYCLE_DASH).abs() < 0.01));
        let right = along(2.5, CYCLE_BROAD);
        assert_eq!(right.len(), 1, "{right:?}");
        assert!(right[0].1 - right[0].0 > 99.9, "{right:?}");
        // Nothing else: a service road has no lines of its own.
        assert!(along(0.0, 3.0).is_empty());
        // A road 7 m wide leaves too little between them: none.
        terrain.roads[0].width = 7.0;
        assert!(!Markings::new(&terrain).paints(0));
    }

    /// Gerach's cycle lanes are in the map (three ways of a service road tagged
    /// `cycleway=lane`) and painted where the road is wide enough (none: those are 3.5 m).
    #[test]
    fn gerachs_cycle_lanes_are_painted_where_there_is_room() {
        let terrain = Terrain::baked();
        let markings = Markings::new(&terrain);
        let with: Vec<usize> = (0..terrain.roads.len())
            .filter(|&r| terrain.roads[r].cycle != [CycleLane::None; 2])
            .collect();
        assert!(with.len() >= 3, "{with:?}");
        let painted = with.iter().filter(|&&r| cycled(&terrain.roads[r])).count();
        println!("{} roads with cycle lanes, {painted} painted", with.len());
        for &r in &with {
            let road = &terrain.roads[r];
            let Some(paint) = markings.roads[r].as_ref() else {
                assert!(!cycled(road), "road {r}");
                continue;
            };
            let lines = &paint.lines;
            let sides = if cycled(road) {
                road.cycle.iter().filter(|c| **c != CycleLane::None).count()
            } else {
                0
            };
            let cycle = (lines.iter())
                .filter(|l| matches!(l.across.at[0], Pos::Reach(q) if q.abs() == 1.0))
                .filter(|l| l.across.m[0].abs() > 1.0 && l.painted.iter().any(|p| p.1 - p.0 > 0.9))
                .count();
            assert_eq!(
                cycle,
                sides,
                "road {r} ({:?}, {} m wide, {} m long): {:?}",
                road.points[0],
                road.width,
                road.along[road.along.len() - 1],
                lines
                    .iter()
                    .map(|l| (l.across, l.painted.len()))
                    .collect::<Vec<_>>()
            );
        }
    }

    /// A zebra on a residential street 6 m wide (3 m long, 6 bars) and on a secondary
    /// road 7 m wide (4 m long, 7 bars, its centre and edge lines cut 1 m either side).
    #[test]
    fn zebras_are_bars_across_the_road() {
        let points = || {
            (0..=200)
                .map(|k| Vec2::new(k as f32, 0.0))
                .collect::<Vec<_>>()
        };
        let mut terrain = Terrain::flat()
            .with_road(points(), 6.0, RoadClass::Residential, (0, 0))
            .with_road(
                points().into_iter().map(|p| p + Vec2::Y * 100.0).collect(),
                7.0,
                RoadClass::Secondary,
                (0, 0),
            );
        for road in 0..2 {
            terrain
                .zebras
                .push(crate::terrain::Zebra { road, along: 100.0 });
        }
        let markings = Markings::new(&terrain);
        for (r, bars, length) in [(0, 6, ZEBRA_SHORT), (1, 7, ZEBRA_LENGTH)] {
            let lines = &markings.roads[r].as_ref().unwrap().lines;
            let zebra: Vec<&Line> = (lines.iter())
                .filter(|l| matches!(l.across.at[0], Pos::Reach(q) if q == 0.0))
                .collect();
            assert_eq!(zebra.len(), bars, "road {r}");
            for bar in &zebra {
                assert!((bar.across.m[1] - bar.across.m[0] - ZEBRA_BAR).abs() < 1e-4);
                let edge = 7.0f32.min(terrain.roads[r].width) / 2.0 - ZEBRA_EDGE;
                assert!(
                    bar.across.m[0] >= -edge && bar.across.m[1] <= edge,
                    "{bar:?}"
                );
                assert_eq!(
                    bar.painted,
                    vec![(100.0 - length / 2.0, 100.0 + length / 2.0)]
                );
            }
            // Centred.
            let (lo, hi) = (zebra[0].across.m[0], zebra[bars - 1].across.m[1]);
            assert!((lo + hi).abs() < 1e-4, "{lo} {hi}");
            // Nothing else on it.
            let clear = length / 2.0 + ZEBRA_CLEAR;
            for line in lines
                .iter()
                .filter(|l| !zebra.iter().any(|z| std::ptr::eq(*z, *l)))
            {
                assert!(
                    line.painted
                        .iter()
                        .all(|p| p.1 <= 100.0 - clear + 1e-3 || p.0 >= 100.0 + clear - 1e-3),
                    "road {r}: {line:?}"
                );
            }
            if r == 1 {
                assert!(
                    lines.len() >= bars + 3,
                    "the centre and edge lines are there"
                );
            }
        }
        // It builds on the ribbon.
        let (paint, ..) = paint_everywhere(&terrain);
        assert!(paint.triangles() > 0);
    }

    /// Gerach's zebras: the one marked crossing without lights (`crossing=uncontrolled`,
    /// `crossing:markings=yes`) is where three tracks meet, so it's baked on each and painted
    /// on none (not asphalt).
    #[test]
    fn gerachs_zebras_are_painted_on_asphalt() {
        let terrain = Terrain::baked();
        let markings = Markings::new(&terrain);
        let painted = (terrain.zebras.iter())
            .filter(|z| {
                let lines = markings.roads[z.road].as_ref().map(|p| &p.lines);
                let bars = (lines.into_iter().flatten())
                    .filter(|l| matches!(l.across.at[0], Pos::Reach(q) if q == 0.0))
                    .count();
                let road = &terrain.roads[z.road];
                assert_eq!(bars > 0, paintable(road), "{z:?}");
                let at = point_at(road, z.along);
                println!(
                    "  road {} ({:?}, {:?}) at ({:.0}, {:.0}): {bars} bars",
                    z.road, road.class, road.kind, at.x, at.y
                );
                bars > 0
            })
            .count();
        println!("{} zebras, {painted} painted", terrain.zebras.len());
        assert!(!terrain.zebras.is_empty());
    }

    /// The centre line is solid over the last 30 m before a give-way line.
    #[test]
    fn the_centre_line_is_solid_before_a_give_way_line() {
        let markings = Markings::new(&junction());
        let line = centre_line(&markings, 1);
        let gap = 6.0 + STOP_WIDTH / 2.0 + JUNCTION_GAP;
        assert!((line[0].0 - gap).abs() < 0.01, "{line:?}");
        assert!(line[0].1 >= 6.0 + YIELD_SOLID - 0.01, "{line:?}");
        assert!(
            line[1..].iter().all(|p| p.1 - p.0 < RURAL_DASH + 0.01),
            "{line:?}"
        );
    }

    /// How much of Gerach's centre lines is solid for want of sight or before stop and
    /// give-way lines, and where the most is.
    #[test]
    fn gerachs_centre_lines_are_solid_where_blind() {
        let terrain = Terrain::baked();
        let start = std::time::Instant::now();
        let markings = Markings::new(&terrain);
        let took = start.elapsed().as_secs_f32() * 1000.0;
        let mut by_road: Vec<(f32, f32, usize)> = (markings.roads.iter().enumerate())
            .filter_map(|(r, p)| p.as_ref().map(|p| (p.centre.0, p.centre.1, r)))
            .filter(|c| c.0 > 0.0)
            .collect();
        let (all, solid) = (by_road.iter()).fold((0.0, 0.0), |a, c| (a.0 + c.0, a.1 + c.1));
        let share = solid / all;
        println!(
            "markings planned in {took:.0} ms; centre lines: {:.1} km would be dashed, {:.1} km \
             ({:.0} %) solid",
            all / 1000.0,
            solid / 1000.0,
            share * 100.0
        );
        by_road.sort_by(|a, b| b.1.total_cmp(&a.1));
        for &(all, solid, r) in by_road.iter().take(12) {
            let road = &terrain.roads[r];
            let middle = point_at(road, all / 2.0);
            println!(
                "  road {r} ({:?}, {:.1} m wide) at ({:.0}, {:.0}): {solid:.0} of {all:.0} m",
                road.class, road.width, middle.x, middle.y
            );
        }
        assert!((0.2..0.7).contains(&share), "{share}");
    }

    /// Two ways of a secondary road along x, joined end to end at x = 0 (`runs_into`): the
    /// first 100 m from x = −100, the second 200 m long, its points running back from
    /// x = 200 to the joint.
    #[test]
    fn dashes_run_on_across_a_joint() {
        let first = (0..=100)
            .map(|k| Vec2::new(k as f32 - 100.0, 0.0))
            .collect();
        let second = (0..=200)
            .map(|k| Vec2::new(200.0 - k as f32, 0.0))
            .collect();
        let mut terrain = Terrain::flat()
            .with_road(first, 6.5, RoadClass::Secondary, (0, 0))
            .with_road(second, 6.5, RoadClass::Secondary, (0, 0));
        terrain.roads[0].runs_into[1] = Some((1, 1));
        terrain.roads[1].runs_into[1] = Some((0, 1));
        let markings = Markings::new(&terrain);
        assert_eq!(
            markings.phases[0],
            Phase {
                offset: 0.0,
                sign: 1.0
            }
        );
        assert_eq!(
            markings.phases[1],
            Phase {
                offset: 300.0,
                sign: -1.0
            }
        );
        let (paint, ..) = paint_everywhere(&terrain);
        // The centre line's dashes, by x, joined across the joint.
        let mut pieces: Vec<(f32, f32)> = (paint.positions.chunks(3))
            .filter(|t| t.iter().all(|p| p[2].abs() < 0.1))
            .map(|t| (t.iter()).fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[0]), h.max(p[0]))))
            .collect();
        pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
        let dashes = merge_touching(pieces);
        assert!(dashes.len() >= 15, "{dashes:?}");
        for d in &dashes[..dashes.len() - 1] {
            assert!((d.1 - d.0 - RURAL_DASH).abs() < 0.05, "{d:?} in {dashes:?}");
        }
        for pair in dashes.windows(2) {
            let gap = pair[1].0 - pair[0].1;
            assert!((gap - (BLOCK - RURAL_DASH)).abs() < 0.05, "{pair:?}");
        }
        // The first way's last dash is 90 to 96 m along it, the second's first 8 m past
        // the joint (starting afresh, it would be at the joint).
        assert!(
            dashes.iter().any(|d| (d.0 + 10.0).abs() < 0.05),
            "{dashes:?}"
        );
    }

    /// Stretches joined where they touch (a dash is several quads).
    fn merge_touching(pieces: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
        let mut out: Vec<(f32, f32)> = Vec::new();
        for (a, b) in pieces {
            match out.last_mut() {
                Some(last) if a <= last.1 + 1e-3 => last.1 = last.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out
    }

    /// A secondary road along x and a tertiary leaving it southwards at x = 0, with a
    /// give-way line 6 m down it.
    fn junction() -> Terrain {
        let main = (0..=400)
            .map(|k| Vec2::new(k as f32 - 200.0, 0.0))
            .collect();
        let side = (0..=200).map(|k| Vec2::new(0.0, k as f32)).collect();
        let mut terrain = Terrain::flat()
            .with_road(main, 7.0, RoadClass::Secondary, (0, 0))
            .with_road(side, 6.0, RoadClass::Tertiary, (0, 0));
        terrain.junction_lines.push(crate::terrain::JunctionLine {
            road: 1,
            along: 6.0,
            stop: false,
        });
        terrain
    }

    #[test]
    fn the_minor_roads_centre_line_stops_short_of_the_junction() {
        let terrain = junction();
        let (paint, ..) = paint_everywhere(&terrain);
        let vertices = || paint.positions.iter().map(|p| Vec3::from_array(*p));
        // The side road's centre line: none within the main road's half width and the gap.
        let gap = 7.0 / 2.0 + JUNCTION_GAP;
        let centre = |v: &Vec3| v.x.abs() < 0.1 && v.z > 4.0 && (v.z - 6.0).abs() > 0.5;
        assert!(vertices().filter(centre).all(|v| v.z >= gap - 1e-3));
        assert!(vertices().filter(centre).any(|v| v.z > 20.0));
        // The main road's runs through (the side road is less important)...
        assert!(vertices().any(|v| v.z.abs() < 0.1 && v.x.abs() < 1.0));
        // ...its edge line on the side road's side is dashed across the mouth, the other
        // solid.
        let reach = 7.0 / 2.0 - EDGE_GAP - LINE / 2.0;
        let mouth = 3.0 + MOUTH_CORNER;
        let edge_at = |z: f32, x: f32| {
            paint.positions.chunks(3).any(|t| {
                t.iter().all(|p| (p[2] - z).abs() < 0.1) && {
                    let (lo, hi) = t
                        .iter()
                        .fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[0]), h.max(p[0])));
                    lo <= x && x <= hi
                }
            })
        };
        let along_edge = |z: f32| (-60..60).filter(move |&x| edge_at(z, x as f32 + 0.5));
        let near = along_edge(reach).filter(|x| (*x as f32 + 0.5).abs() < mouth - 0.5);
        let near: Vec<i32> = near.collect();
        assert!(!near.is_empty() && near.len() < 9, "{near:?}");
        assert_eq!(along_edge(-reach).count(), 120);
        // The give-way line is across the half driving north to the junction (east),
        // 6 m down, in blocks (beside the side road's west edge line).
        let line: Vec<Vec3> = (vertices())
            .filter(|v| (v.z - 6.0).abs() < 0.26 && v.x > -2.6)
            .collect();
        assert!(line.iter().all(|v| v.x > -0.07), "{line:?}");
        assert!(line.iter().any(|v| v.x > 2.5) && line.iter().any(|v| v.x < 0.6));
        assert!(line.len() >= 3 * 6 * 3);
    }

    /// The B 279's pockets: a solid centre line along them, a Leitlinie between the turn
    /// and the through lane (dashes shorter near the junction), arrows on both lanes.
    #[test]
    fn pockets_are_painted_from_their_lanes() {
        let terrain = Terrain::baked();
        let markings = Markings::new(&terrain);
        let mut seen = 0;
        for (r, road) in terrain.roads.iter().enumerate() {
            let pocket = |l: &crate::terrain::Lanes| {
                let lanes = l.lanes();
                lanes.len() == 2 && lanes[0].turns == turn::LEFT && lanes[1].turns != 0
            };
            let forward = pocket(&road.forward);
            if road.class != RoadClass::Primary || !(forward || pocket(&road.backward)) {
                continue;
            }
            let exit = if forward { 1 } else { 0 };
            if road.runs_into[exit].is_some() || road.along[road.along.len() - 1] < 40.0 {
                continue;
            }
            let layout = markings.layouts.get(r);
            let paint = markings.roads[r].as_ref().unwrap();
            let centre = layout.centre().unwrap();
            // The line between the turn and the through lane.
            let between = if forward { centre + 1 } else { centre - 1 };
            let on = |k: usize| {
                (paint.lines.iter())
                    .find(|l| matches!(l.across.at[0], Pos::Line(i) if i == k))
                    .map(|l| l.painted.clone())
                    .unwrap_or_default()
            };
            // Solid: one long stretch (but for the junction's gap) over the pocket's middle.
            let length = road.along[road.along.len() - 1];
            let middle = length / 2.0;
            let solid = on(centre);
            assert!(
                solid
                    .iter()
                    .any(|s| s.0 < middle - 10.0 && s.1 > middle + 10.0),
                "road {r}: {solid:?}"
            );
            // Dashed: 1.5 m dashes near the junction, 3 m further back.
            let dashes = on(between);
            let near = |s: &(f32, f32)| {
                let d = if forward { length - s.1 } else { s.0 };
                d < TURN_NEAR - TURN_NEAR_DASH
            };
            let short = dashes.iter().filter(|s| near(s));
            assert!(short.clone().count() >= 2, "road {r}: {dashes:?}");
            assert!(short.into_iter().all(|s| s.1 - s.0 < TURN_NEAR_DASH + 0.01));
            assert!(
                (dashes.iter().filter(|s| !near(s))).any(|s| (s.1 - s.0 - TURN_DASH).abs() < 0.01),
                "road {r}: {dashes:?}"
            );
            // Arrows on both lanes.
            let lanes: std::collections::HashSet<usize> =
                paint.shapes.iter().map(|s| s.lane).collect();
            assert_eq!(lanes.len(), 2, "road {r}");
            seen += 1;
        }
        assert!(seen >= 10, "{seen} pockets");
    }

    /// The motorway's carriageways: a broad edge line beside the hard shoulder and none
    /// beyond it, at the road's edge where a merge or exit lane has taken its place, and
    /// broad dashes (6 m, 6 m apart) between the through lane and the merge or exit lane;
    /// the left edge at the left edge.
    #[test]
    fn the_motorway_is_painted_with_its_shoulder() {
        let terrain = Terrain::baked();
        let markings = Markings::new(&terrain);
        let (mut beside, mut at_edge, mut broad) = (0, 0, 0);
        for (r, road) in terrain.roads.iter().enumerate() {
            if !road.shoulder {
                continue;
            }
            let layout = markings.layouts.get(r);
            let paint = markings.roads[r].as_ref().unwrap();
            let n = layout.lanes.len();
            assert_eq!(
                road.oneway, 1,
                "road {r}: the test reads lanes along the points"
            );
            let lines = |k: usize| {
                (paint.lines.iter())
                    .filter(move |l| matches!(l.across.at[0], Pos::Line(i) if i == k))
            };
            let width = |l: &Line| l.across.m[1] - l.across.m[0];
            let length = layout.length;
            for line in lines(0) {
                assert!((width(line) - MOTORWAY_EDGE).abs() < 1e-4, "road {r}");
            }
            // The shoulder's inner side is the edge where it's open (its middle third,
            // say), the road's edge where it's closed.
            let shoulder_open = |a: f32| layout.lanes[n - 1].open(a, length);
            // An edge line painted there.
            let painted = |k: usize, a: f32| {
                lines(k).any(|l| {
                    (width(l) - MOTORWAY_EDGE).abs() < 1e-4
                        && l.painted.iter().any(|p| p.0 <= a && a <= p.1)
                })
            };
            for i in 1..20 {
                let a = length * i as f32 / 20.0;
                let section = layout.section(road, a);
                let edge = (0..=n)
                    .rfind(|&k| section.lines[k].kind == Some(LineKind::Edge))
                    .unwrap();
                if !painted(edge, a) {
                    continue;
                }
                let open = shoulder_open(a);
                if open > 0.99 {
                    assert!(edge < n, "road {r} at {a}");
                    assert!(
                        !painted(n, a),
                        "road {r} at {a}: a line beyond the shoulder"
                    );
                    beside += 1;
                } else if open < 0.01 {
                    assert_eq!(edge, n, "road {r} at {a}");
                    at_edge += 1;
                }
            }
            for k in 1..n - 1 {
                for line in lines(k).filter(|l| (width(l) - BROAD).abs() < 1e-4) {
                    // (Cut short where the merge lane starts to open.)
                    // (Dashed even where the lanes may not be changed.)
                    for p in &line.painted {
                        // (Counted in the road's `s`, running on from the way before.)
                        let on = |a: f32| {
                            let f = (a / (2.0 * BROAD_DASH)).rem_euclid(1.0);
                            f < 1e-3 || f > 1.0 - 1e-3
                        };
                        let phase = markings.phases[r];
                        let s = |a: f32| phase.offset + phase.sign * a;
                        let (s0, s1) = (s(p.0).min(s(p.1)), s(p.0).max(s(p.1)));
                        assert!(p.1 - p.0 < BROAD_DASH + 0.01, "road {r}: {p:?}");
                        assert!(on(s0) || on(s1 - BROAD_DASH), "road {r}: {p:?}");
                        broad += usize::from((p.1 - p.0 - BROAD_DASH).abs() < 0.01);
                    }
                }
            }
        }
        assert!(
            beside > 50 && at_edge > 20 && broad > 20,
            "{beside} beside the shoulder, {at_edge} at the edge, {broad} broad dashes"
        );
    }

    /// Where a ramp joins or leaves the motorway, the carriageway's edge line neither
    /// swings across the ramp's mouth nor runs over the ramp: it stays at the road's edge
    /// and stops where the ramp comes in, so the ramp's own lines meet it.
    #[test]
    fn the_ramps_mouths_are_left_open() {
        let terrain = Terrain::baked();
        let markings = Markings::new(&terrain);
        let roads = &terrain.roads;
        let (mut ends, mut open) = (0, 0.0);
        for (r, road) in roads.iter().enumerate().filter(|(_, road)| road.shoulder) {
            let length = road.along[road.along.len() - 1];
            let mut ramps = Vec::new();
            for (p, end) in [
                (road.points[0], 0.0),
                (*road.points.last().unwrap(), length),
            ] {
                for (b, other) in roads.iter().enumerate() {
                    let at = |q: Vec2| q.distance(p) < 0.01;
                    if b != r
                        && !other.shoulder
                        && other.for_cars()
                        && (at(other.points[0]) || at(*other.points.last().unwrap()))
                    {
                        ramps.push((end, b));
                    }
                }
            }
            if ramps.is_empty() {
                continue;
            }
            ends += ramps.len();
            let layout = markings.layouts.get(r);
            let n = layout.lanes.len();
            let paint = markings.roads[r].as_ref().unwrap();
            let inside = under_ramps(roads, road, layout, &ramps);
            // (A ramp leaving at a carriageway's end may lie over the next one only.)
            open += inside.iter().map(|(a, b)| b - a).sum::<f32>();
            let near = |a: f32| ramps.iter().any(|&(end, _)| (a - end).abs() < RAMP_REACH);
            for line in paint
                .lines
                .iter()
                .filter(|l| l.across.m[1] - l.across.m[0] == MOTORWAY_EDGE)
            {
                let Pos::Line(k) = line.across.at[0] else {
                    continue;
                };
                for &(a, b) in &line.painted {
                    if k == n {
                        assert!(
                            cut(&[(a, b)], &inside) == vec![(a, b)],
                            "road {r}: edge over a ramp at {a}–{b}"
                        );
                    } else if k + 1 == n || k + 2 == n {
                        // No edge line swinging out beside the shoulder near the ramp.
                        let mid = (a + b) / 2.0;
                        let shoulder = layout.lanes[n - 1].open(mid, length);
                        assert!(
                            !(near(mid) && shoulder < 0.999 && shoulder > 0.001),
                            "road {r}: edge swings at {a}–{b}"
                        );
                    }
                }
            }
        }
        assert!(
            ends >= 8 && open > 50.0,
            "{ends} ramp ends, {open} m of edge left open"
        );
    }

    #[test]
    fn only_asphalt_main_roads_are_lined() {
        let terrain = Terrain::baked();
        let start = std::time::Instant::now();
        let markings = Markings::new(&terrain);
        println!(
            "markings planned in {:.1} ms",
            start.elapsed().as_secs_f32() * 1000.0
        );
        // (Zebras are marks across a road as stop and give-way lines are.)
        let with_junction_line: std::collections::HashSet<usize> = (terrain.junction_lines.iter())
            .map(|l| l.road)
            .chain(terrain.zebras.iter().map(|z| z.road))
            .collect();
        let mut count = 0;
        for (r, road) in terrain.roads.iter().enumerate() {
            let main = road.class <= RoadClass::Unclassified;
            let ok = road.kind == RoadKind::Asphalt && road.for_cars() && !road.raised;
            let lined = markings.roads[r].as_ref().is_some_and(|p| p.lined);
            assert_eq!(lined, main && ok, "road {r}");
            let junction = with_junction_line.contains(&r);
            let cycle = cycled(road);
            assert_eq!(
                markings.paints(r),
                ok && (main || junction || cycle),
                "road {r}"
            );
            count += usize::from(lined);
        }
        assert!(count > 300, "{count}");
        // Residential streets, tracks and paths are there, and bare (but for stop and
        // give-way lines on asphalt).
        for class in [RoadClass::Residential, RoadClass::Track, RoadClass::Other] {
            let some = (terrain.roads.iter().enumerate()).filter(|(_, r)| r.class == class);
            assert!(some.clone().count() > 50);
            let bare = some.filter(|(r, _)| !with_junction_line.contains(r));
            assert!(bare.into_iter().all(|(r, _)| !markings.paints(r)));
        }
    }

    /// The paint lies on the drawn roads: every vertex 1 to 10 mm over the ribbon (the
    /// ground and the asphalt's lift) inside a painted road; every painted segment of the
    /// map builds (so every chunk does).
    #[test]
    fn the_whole_map_is_painted_on_the_ribbons() {
        let terrain = Terrain::baked();
        let markings = Markings::new(&terrain);
        let lift = RoadKind::Asphalt.lift();
        let mut per_chunk = vec![0; terrain.chunk_count()];
        let (mut worst, mut off, mut vertices) = ((0.0f32, 1.0f32), 0, 0);
        for (r, road) in terrain.roads.iter().enumerate() {
            if !markings.paints(r) {
                continue;
            }
            for i in 0..road.points.len() - 1 {
                let strip = Strip::new(&terrain, r, i);
                let rows: Vec<Vec<Vec3>> = (0..=strip.fine)
                    .map(|k| strip.row(k, 0..=strip.across))
                    .collect();
                let mut paint = FlatMesh::default();
                markings.segment(&strip, r, &rows, &strip.covered(r), &mut paint);
                per_chunk[terrain.chunk_at(road.points[i])] += paint.triangles();
                let (p, q) = (road.points[i], road.points[i + 1]);
                let reach = road.widest() / 2.0 / 0.7 + 0.01;
                for v in paint.positions.iter().map(|p| Vec3::from_array(*p)) {
                    let over = v.y - terrain.ground(v.x, v.z, v.y).height - lift;
                    worst = (worst.0.max(over), worst.1.min(over));
                    off += usize::from(!(0.001..0.010).contains(&over));
                    vertices += 1;
                    // Inside the road (mitred ends stretch up to 1/0.7).
                    let t = ((v.xz() - p).dot(q - p) / p.distance_squared(q)).clamp(0.0, 1.0);
                    assert!(v.xz().distance(p.lerp(q, t)) <= reach, "{v} on road {r}");
                }
            }
        }
        let total: usize = per_chunk.iter().sum();
        // The ribbon itself lies off `ground` by a few mm (it's looked up a little inside
        // its edges, and linear between its vertices), at junctions by a few cm.
        println!(
            "{total} paint triangles; paint over the ground: {:.4} to {:.4} m, {off} of \
             {vertices} vertices outside 1 to 10 mm",
            worst.1, worst.0
        );
        assert!(total > 100_000);
        assert!(off < vertices / 200, "{off} of {vertices}");
        // (Below by up to 7.5 cm only at two vertices on the Autobahn corridor's
        // carriageways near (8690, -5705): in the backlog.)
        assert!(worst.1 > -0.08 && worst.0 < 0.08, "{worst:?}");
        // What the paint costs the chunk with the most of it.
        let most = (0..per_chunk.len()).max_by_key(|&c| per_chunk[c]).unwrap();
        let ribbons = RoadRibbons::new(&terrain);
        let best = |f: &mut dyn FnMut()| {
            (0..5)
                .map(|_| {
                    let start = std::time::Instant::now();
                    f();
                    start.elapsed().as_secs_f32() * 1000.0
                })
                .fold(f32::MAX, f32::min)
        };
        let (mut a, mut b, mut c) = (
            FlatMesh::default(),
            FlatMesh::default(),
            FlatMesh::default(),
        );
        let plain = best(&mut || ribbons.mesh(&terrain, most, &mut a, &mut b));
        let painted = best(&mut || {
            let some = Some((&markings, &mut c));
            ribbons.mesh_painted(&terrain, most, &mut a, &mut b, some);
        });
        println!(
            "chunk {most}: {} paint triangles, ribbons {plain:.2} ms, with paint {painted:.2} ms",
            per_chunk[most]
        );
    }
}
