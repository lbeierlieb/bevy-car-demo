//! The borders between the classes of the traced parcels' ground (`yards::Ground`, half a
//! metre a cell) as lines: straight or evenly curved between their corners in place of the
//! cells' steps, and exactly on the property lines where they run along them.
//!
//! - Under houses and drives (and a cell round) the ground takes what's nearest beyond, so a
//!   border runs up to a wall or a slab, never along it in slivers.
//! - The cells' edges between two classes are chains from node to node (`chains`: where
//!   three classes meet, where a border leaves a property line, else round in a ring). Along
//!   a property line a chain is the line (`follow`); the others are straightened to within
//!   `REACH` and their corners rounded (`smooth`).
//! - The cells then go by the lines (`Outlined::kinds`: each by the nearest's side), and every
//!   cell a line crosses has it from rim to rim (`Outlined::borders`, `format::village::RIM`):
//!   what the game draws.

use std::collections::HashMap;

use crate::Point;
use crate::format::village;
use crate::geometry::to_segment;
use crate::parcels::{Line, straighten};

/// A border not on a property line is straightened to within this (m).
const REACH: f64 = 0.55;
/// Its corners are rounded from this far off (m) at most, sharp ones (more than `SHARP`, as
/// the cosine of the turn) from `CORNER`.
const ROUND: f64 = 1.6;
const CORNER: f64 = 0.35;
const SHARP: f64 = 0.55;
/// A cell's edge this near a property line between its two sides' zones is on it (m).
const NEAR: f64 = 0.8;
/// No line moves a border farther than this (cells).
const MOVED: i64 = 3;
/// Property lines are straightened to within this for the ground (m).
const LINE_REACH: f64 = 0.12;

/// The ground to outline.
pub struct Cells<'a> {
    pub lo: Point,
    pub size: (usize, usize),
    /// A cell's side (m).
    pub cell: f64,
    /// Per cell its class, `NONE` where it isn't known.
    pub kinds: &'a [u8],
    /// Per cell its zone: the street or which yard.
    pub zone: &'a [u32],
    /// Whether a cell is under something.
    pub covered: &'a [bool],
}

/// A cell's line: the class beyond it, its ends round the rim (`village::RIM`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Border {
    pub other: u8,
    pub from: u8,
    pub to: u8,
}

pub struct Outlined {
    pub kinds: Vec<u8>,
    pub borders: HashMap<u32, Border>,
    /// The lines along property lines: (the classes on the +z side of a line towards +x and
    /// on the other, the points).
    pub along: Vec<([u8; 2], Vec<Point>)>,
}

/// A chain of cells' edges: its corners, the classes on the side towards +z of a way
/// towards +x and on the other, and whether it's on property lines.
struct Chain {
    nodes: Vec<u32>,
    classes: [u8; 2],
    fixed: bool,
}

/// The property lines (straightened) by 2 m squares.
struct Near {
    lines: Vec<Line>,
    /// (line, stretch)
    squares: HashMap<(i64, i64), Vec<(u32, u32)>>,
}

const SQUARE: f64 = 2.0;

impl Near {
    /// `lines` with their sides' zones.
    fn new(lines: Vec<Line>) -> Self {
        let lines: Vec<Line> = (lines.into_iter())
            .map(|l| Line {
                points: straighten(&l.points, LINE_REACH),
                ..l
            })
            .collect();
        let mut squares: HashMap<(i64, i64), Vec<(u32, u32)>> = HashMap::new();
        for (i, l) in lines.iter().enumerate() {
            for (k, s) in l.points.windows(2).enumerate() {
                let at = |v: f64| (v / SQUARE).floor() as i64;
                let (a, b) = (s[0], s[1]);
                for z in at(a.1.min(b.1) - NEAR)..=at(a.1.max(b.1) + NEAR) {
                    for x in at(a.0.min(b.0) - NEAR)..=at(a.0.max(b.0) + NEAR) {
                        squares
                            .entry((x, z))
                            .or_default()
                            .push((i as u32, k as u32));
                    }
                }
            }
        }
        Self { lines, squares }
    }

    /// The nearest place on a line between two zones within `NEAR` of `p`: the line, how
    /// far along it (stretches), where.
    fn find(&self, p: Point, zones: Option<[u32; 2]>) -> Option<(u32, f64, Point)> {
        let at = |v: f64| (v / SQUARE).floor() as i64;
        let near = self.squares.get(&(at(p.0), at(p.1)))?;
        (near.iter())
            .filter(|&&(i, _)| {
                let s = self.lines[i as usize].sides;
                zones.is_none_or(|z| s == z || s == [z[1], z[0]])
            })
            .map(|&(i, k)| {
                let l = &self.lines[i as usize].points[k as usize..];
                let (d, t) = onto(p, l[0], l[1]);
                let at = (
                    l[0].0 + (l[1].0 - l[0].0) * t,
                    l[0].1 + (l[1].1 - l[0].1) * t,
                );
                (d, i, f64::from(k) + t, at)
            })
            .filter(|f| f.0 <= NEAR)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, i, t, at)| (i, t, at))
    }
}

/// How far `p` is from the stretch from `a` to `b`, and where along it (0 to 1).
fn onto(p: Point, a: Point, b: Point) -> (f64, f64) {
    let d = (b.0 - a.0, b.1 - a.1);
    let along = (p.0 - a.0) * d.0 + (p.1 - a.1) * d.1;
    let t = (along / (d.0 * d.0 + d.1 * d.1).max(1e-12)).clamp(0.0, 1.0);
    (to_segment(p, a, b), t)
}

/// The class of what's covered, and a cell round it, from the nearest beyond in its zone.
fn uncovered(cells: &Cells) -> Vec<u8> {
    let nx = cells.size.0;
    let all = cells.kinds.len();
    let mut kinds = cells.kinds.to_vec();
    let mut open: Vec<bool> = (0..all)
        .map(|k| kinds[k] == village::NONE || !cells.covered[k])
        .collect();
    let covered = open.clone();
    for k in 0..all {
        if !covered[k] {
            for d in around(k, nx, all) {
                open[d] = kinds[d] == village::NONE;
            }
        }
    }
    let mut now: Vec<usize> = (0..all)
        .filter(|&k| open[k] && kinds[k] != village::NONE)
        .collect();
    while !now.is_empty() {
        let mut next = Vec::new();
        for k in now {
            for d in around(k, nx, all) {
                if !open[d] && cells.zone[d] == cells.zone[k] {
                    open[d] = true;
                    kinds[d] = kinds[k];
                    next.push(d);
                }
            }
        }
        now = next;
    }
    kinds
}

fn around(k: usize, nx: usize, all: usize) -> impl Iterator<Item = usize> {
    let x = k % nx;
    [
        (x > 0).then(|| k - 1),
        (x + 1 < nx).then(|| k + 1),
        k.checked_sub(nx),
        (k + nx < all).then_some(k + nx),
    ]
    .into_iter()
    .flatten()
}

/// The grid's corners' ways: +x, +z, -x, -z.
const WAYS: [(i64, i64); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

/// The outlines of `cells`; `lines` the property lines with their sides' zones.
pub fn outline(cells: &Cells, lines: Vec<Line>) -> Outlined {
    let (nx, nz) = cells.size;
    let raw = uncovered(cells);
    let near = Near::new(lines);
    let wide = nx + 1;
    let at = |n: u32| -> Point {
        (
            cells.lo.0 + (n as usize % wide) as f64 * cells.cell,
            cells.lo.1 + (n as usize / wide) as f64 * cells.cell,
        )
    };
    // The two cells beside the edge from a corner one way: on the side towards +z of a way
    // towards +x (its left, seen with +z down), and the other.
    let sides = |n: usize, way: usize| -> Option<[usize; 2]> {
        let (x, z) = (n % wide, n / wide);
        let cell = |x: usize, z: usize| z * nx + x;
        match way {
            0 if x < nx && z > 0 && z < nz => Some([cell(x, z), cell(x, z - 1)]),
            2 if x > 0 && z > 0 && z < nz => Some([cell(x - 1, z - 1), cell(x - 1, z)]),
            1 if z < nz && x > 0 && x < nx => Some([cell(x - 1, z), cell(x, z)]),
            3 if z > 0 && x > 0 && x < nx => Some([cell(x, z - 1), cell(x - 1, z - 1)]),
            _ => None,
        }
    };
    let step = |n: usize, way: usize| {
        let (dx, dz) = WAYS[way];
        (n as i64 + dx + dz * wide as i64) as usize
    };
    // An edge's classes, and whether it's on a property line.
    let edge = |n: usize, way: usize| -> Option<([u8; 2], bool)> {
        let [a, b] = sides(n, way)?;
        if raw[a] == raw[b] {
            return None;
        }
        let zones = [cells.zone[a], cells.zone[b]];
        let fixed = zones[0] != zones[1] && {
            let (p, q) = (at(n as u32), at(step(n, way) as u32));
            let middle = ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
            near.find(middle, Some(zones)).is_some()
        };
        Some(([raw[a], raw[b]], fixed))
    };
    let corners = wide * (nz + 1);
    // A corner in the middle of a chain: two edges alike.
    let ways = |n: usize| -> Vec<(usize, ([u8; 2], bool))> {
        (0..4).filter_map(|w| Some((w, edge(n, w)?))).collect()
    };
    let through = |found: &[(usize, ([u8; 2], bool))]| {
        found.len() == 2
            && found[0].1.1 == found[1].1.1
            && (found[0].1.0 == found[1].1.0 || found[0].1.0 == [found[1].1.0[1], found[1].1.0[0]])
    };
    let mut done: Vec<u8> = vec![0; corners];
    let mut chains: Vec<Chain> = Vec::new();
    let back = |way: usize| (way + 2) % 4;
    let mut walk = |start: usize, way: usize, done: &mut Vec<u8>| {
        let Some((classes, fixed)) = edge(start, way) else {
            return;
        };
        if done[start] >> way & 1 != 0 {
            return;
        }
        let mut nodes = vec![start as u32];
        let (mut n, mut way) = (start, way);
        loop {
            done[n] |= 1 << way;
            n = step(n, way);
            done[n] |= 1 << back(way);
            nodes.push(n as u32);
            let found = ways(n);
            if n == start || !through(&found) {
                break;
            }
            way = if found[0].0 == back(way) {
                found[1].0
            } else {
                found[0].0
            };
        }
        chains.push(Chain {
            nodes,
            classes,
            fixed,
        });
    };
    let edgy: Vec<usize> = (0..corners)
        .filter(|&n| (0..4).any(|w| edge(n, w).is_some()))
        .collect();
    for &n in &edgy {
        let found = ways(n);
        if !through(&found) {
            for (w, _) in found {
                walk(n, w, &mut done);
            }
        }
    }
    for &n in &edgy {
        for w in 0..4 {
            walk(n, w, &mut done);
        }
    }
    // Where each end stands: on the property line if a chain there is on one.
    let mut ends: HashMap<u32, Point> = HashMap::new();
    for chain in chains.iter().filter(|c| c.fixed) {
        for n in [chain.nodes[0], chain.nodes[chain.nodes.len() - 1]] {
            let p = at(n);
            ends.entry(n)
                .or_insert_with(|| near.find(p, None).map_or(p, |f| f.2));
        }
    }
    let end = |n: u32| ends.get(&n).copied().unwrap_or_else(|| at(n));
    let paths: Vec<([u8; 2], bool, Vec<Point>)> = (chains.iter())
        .map(|c| {
            let ring = c.nodes[0] == c.nodes[c.nodes.len() - 1];
            // (The middles of the cells' edges lie nearer the border than their corners.)
            let mut points = vec![end(c.nodes[0])];
            points.extend(c.nodes.windows(2).map(|n| {
                let (a, b) = (at(n[0]), at(n[1]));
                ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
            }));
            points.push(end(c.nodes[c.nodes.len() - 1]));
            let points = if c.fixed {
                follow(&near, &points)
            } else if ring && !ends.contains_key(&c.nodes[0]) {
                points.pop();
                points.remove(0);
                smooth_ring(&points)
            } else {
                smooth(&straighten(&points, REACH))
            };
            (c.classes, c.fixed, points)
        })
        .collect();
    let kinds = filled(cells, &raw, &paths);
    let mut out = Outlined {
        kinds,
        borders: HashMap::new(),
        along: Vec::new(),
    };
    crossings(cells, &paths, &mut out);
    out.along = (paths.into_iter())
        .filter(|p| p.1)
        .map(|(classes, _, points)| (classes, points))
        .collect();
    out
}

/// The property lines along `points`: each point on its line, the lines' own corners
/// between.
fn follow(near: &Near, points: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    let mut last: Option<(u32, f64)> = None;
    for &p in points {
        let Some((line, t, q)) = near.find(p, None) else {
            out.push(p);
            last = None;
            continue;
        };
        if let Some((_, before)) = last.filter(|l| l.0 == line) {
            let l = &near.lines[line as usize].points;
            let n = l.len() - 1;
            // How long the line is between two places on it.
            let long = |from: f64, to: f64| -> f64 {
                (from as usize..to.ceil() as usize)
                    .map(|k| {
                        let part = to.min(k as f64 + 1.0) - from.max(k as f64);
                        part * (l[k + 1].0 - l[k].0).hypot(l[k + 1].1 - l[k].1)
                    })
                    .sum()
            };
            let (low, high) = (t.min(before), t.max(before));
            if (l[0].0 - l[n].0).hypot(l[0].1 - l[n].1) < 1e-6
                && long(0.0, low) + long(high, n as f64) < long(low, high)
            {
                // (All round a parcel: over where the line starts and ends.)
                if t < before {
                    out.extend(&l[before.floor() as usize + 1..]);
                    out.extend(&l[1..=t as usize]);
                } else {
                    out.extend(l[..before.ceil() as usize].iter().rev());
                    out.extend(l[t.ceil() as usize..n].iter().rev());
                }
            } else if t > before {
                out.extend((before.floor() as usize + 1..=t as usize).map(|k| l[k]));
            } else {
                out.extend(
                    (t.ceil() as usize..before.ceil() as usize)
                        .rev()
                        .map(|k| l[k]),
                );
            }
        }
        out.push(q);
        last = Some((line, t));
    }
    // (No turning back: the steps' points may lie a little out of order.)
    let mut kept: Vec<Point> = Vec::new();
    for p in out {
        while let [.., a, b] = kept[..]
            && (b.0 - a.0) * (p.0 - b.0) + (b.1 - a.1) * (p.1 - b.1) < 0.0
            && to_segment(b, a, p) < 0.3
        {
            kept.pop();
        }
        if kept
            .last()
            .is_none_or(|l| (l.0 - p.0).hypot(l.1 - p.1) > 1e-6)
        {
            kept.push(p);
        }
    }
    if kept.len() < 2 {
        return points.to_vec();
    }
    straighten(&kept, 0.01)
}

/// A ring straightened and rounded, its first point again at its end.
fn smooth_ring(points: &[Point]) -> Vec<Point> {
    // From the point farthest from the first on, halved at the point farthest from that.
    let far = |from: Point| {
        (0..points.len())
            .max_by(|&a, &b| {
                let d = |k: usize| (points[k].0 - from.0).hypot(points[k].1 - from.1);
                d(a).total_cmp(&d(b))
            })
            .unwrap()
    };
    let a = far(points[0]);
    let n = points.len();
    let b = (far(points[a]) + n - a) % n;
    let turned: Vec<Point> = (0..=n).map(|k| points[(a + k) % n]).collect();
    let mut ring = straighten(&turned[..=b], REACH);
    ring.extend(&straighten(&turned[b..], REACH)[1..]);
    if ring.len() < 4 {
        // (A sliver: as it is.)
        return turned;
    }
    // Opened in the middle of its first stretch, so every corner is rounded.
    let middle = ((ring[0].0 + ring[1].0) / 2.0, (ring[0].1 + ring[1].1) / 2.0);
    let mut open = vec![middle];
    open.extend(&ring[1..]);
    open.push(middle);
    smooth(&open)
}

/// A line with its corners rounded.
fn smooth(points: &[Point]) -> Vec<Point> {
    let n = points.len();
    let mut out = vec![points[0]];
    for k in 1..n.max(2) - 1 {
        let (a, p, b) = (points[k - 1], points[k], points[k + 1]);
        let length = |q: Point| (q.0 - p.0).hypot(q.1 - p.1).max(1e-9);
        let (la, lb) = (length(a), length(b));
        let turn = ((p.0 - a.0) * (b.0 - p.0) + (p.1 - a.1) * (b.1 - p.1)) / (la * lb);
        // (The stretch at an end of the line is this corner's alone.)
        let room = |l: f64, end: bool| if end { l } else { l / 2.0 };
        let most = if turn < SHARP { CORNER } else { ROUND };
        let cut = most.min(room(la, k == 1)).min(room(lb, k + 2 == n));
        let toward = |q: Point, l: f64| {
            let t = cut / l;
            (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t)
        };
        let (from, to) = (toward(a, la), toward(b, lb));
        const PIECES: usize = 6;
        for i in 0..=PIECES {
            let t = i as f64 / PIECES as f64;
            let (u, v, w) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
            out.push((
                u * from.0 + v * p.0 + w * to.0,
                u * from.1 + v * p.1 + w * to.1,
            ));
        }
    }
    out.push(points[n - 1]);
    out
}

/// Every cell's class by the lines: near one (`MOVED`) the class on its middle's side of the
/// nearest, elsewhere, and round a line's end, its own.
fn filled(cells: &Cells, raw: &[u8], paths: &[([u8; 2], bool, Vec<Point>)]) -> Vec<u8> {
    let nx = cells.size.0;
    let mut kinds = raw.to_vec();
    // (A band of rows at a time, for the memory.)
    for (band, kinds) in kinds.chunks_mut(BAND * nx).enumerate() {
        let sides = band_sides(cells, paths, band * BAND..band * BAND + kinds.len() / nx);
        for (own, class) in kinds.iter_mut().zip(sides) {
            if *own != village::NONE && class != village::NONE {
                *own = class;
            }
        }
    }
    kinds
}

/// Rows of cells `filled` at once.
const BAND: usize = 256;

/// The class of each cell of some rows by the nearest line, `NONE` with none near or its end.
fn band_sides(
    cells: &Cells,
    paths: &[([u8; 2], bool, Vec<Point>)],
    rows: std::ops::Range<usize>,
) -> Vec<u8> {
    let nx = cells.size.0;
    let reach = MOVED as f64;
    let local = |p: Point| {
        (
            (p.0 - cells.lo.0) / cells.cell - 0.5,
            (p.1 - cells.lo.1) / cells.cell - 0.5,
        )
    };
    // Per cell how far the nearest line is, how far off its stretch's own way (of two
    // stretches meeting at the nearest point the one more to the side tells), the class.
    let mut nearest = vec![(f32::MAX, 0.0f32, village::NONE); nx * rows.len()];
    for (classes, _, points) in paths {
        let ring = points[0] == points[points.len() - 1];
        for (n, s) in points.windows(2).enumerate() {
            let (a, b) = (local(s[0]), local(s[1]));
            let d = (b.0 - a.0, b.1 - a.1);
            let length = d.0.hypot(d.1);
            if length < 1e-9 {
                continue;
            }
            let span = |a: f64, b: f64, n: std::ops::Range<usize>| {
                let within = |v: f64| (v.max(0.0) as usize).clamp(n.start, n.end);
                within((a.min(b) - reach).ceil())..within((a.max(b) + reach).floor() + 1.0)
            };
            for z in span(a.1, b.1, rows.clone()) {
                for x in span(a.0, b.0, 0..nx) {
                    let p = (x as f64 - a.0, z as f64 - a.1);
                    let along = (p.0 * d.0 + p.1 * d.1) / length;
                    let side = (d.0 * p.1 - d.1 * p.0) / length;
                    let past = along - along.clamp(0.0, length);
                    let far = side.hypot(past) as f32;
                    if f64::from(far) > reach {
                        continue;
                    }
                    let end =
                        !ring && (n == 0 && past < 0.0 || n + 2 == points.len() && past > 0.0);
                    let class = match side > 0.0 {
                        _ if end => village::NONE,
                        true => classes[0],
                        false => classes[1],
                    };
                    let best = &mut nearest[(z - rows.start) * nx + x];
                    let off = side.abs() as f32;
                    if far < best.0 - 1e-4 || far < best.0 + 1e-4 && off > best.1 {
                        *best = (far, off, class);
                    }
                }
            }
        }
    }
    nearest.into_iter().map(|n| n.2).collect()
}

/// Where round a cell's rim (`village::RIM` steps a side) a point (in cells from its corner)
/// lies nearest.
fn rim(p: Point) -> u8 {
    let side = f64::from(village::RIM);
    let (x, z) = (p.0.clamp(0.0, 1.0), p.1.clamp(0.0, 1.0));
    let (k, t) = [(z, x), (1.0 - x, z), (1.0 - z, 1.0 - x), (x, 1.0 - z)]
        .into_iter()
        .enumerate()
        .min_by(|a, b| a.1.0.total_cmp(&b.1.0))
        .map(|(k, (_, t))| (k, t))
        .unwrap();
    ((k as f64 * side + (t * side).round()) as u32 % (4 * village::RIM)) as u8
}

/// The point of a rim place, in cells from its cell's corner (as the game's shader has it).
fn on_rim(at: u8) -> Point {
    let t = f64::from(u32::from(at) % village::RIM) / f64::from(village::RIM);
    match u32::from(at) / village::RIM {
        0 => (t, 0.0),
        1 => (1.0, t),
        2 => (1.0 - t, 1.0),
        _ => (0.0, 1.0 - t),
    }
}

/// The lines through each cell, the longest where there are several.
fn crossings(cells: &Cells, paths: &[([u8; 2], bool, Vec<Point>)], out: &mut Outlined) {
    let (nx, nz) = cells.size;
    let mut best: HashMap<u32, f64> = HashMap::new();
    let mut found: Vec<(u32, Point, Point, [u8; 2], f64)> = Vec::new();
    for (classes, _, points) in paths {
        if classes.contains(&village::NONE) {
            continue;
        }
        let local: Vec<Point> = (points.iter())
            .map(|p| {
                (
                    (p.0 - cells.lo.0) / cells.cell,
                    (p.1 - cells.lo.1) / cells.cell,
                )
            })
            .collect();
        // The path cut at the cells' borders, its pieces in one cell joined.
        let mut now: Option<((i64, i64), Point, Point)> = None;
        let mut pieces = Vec::new();
        for s in local.windows(2) {
            let (a, b) = (s[0], s[1]);
            let mut cuts = vec![0.0, 1.0];
            for (p, q) in [(a.0, b.0), (a.1, b.1)] {
                let mut line = p.min(q).ceil();
                while line < p.max(q) {
                    cuts.push((line - p) / (q - p));
                    line += 1.0;
                }
            }
            cuts.sort_by(f64::total_cmp);
            let at = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            for t in cuts.windows(2).filter(|t| t[1] - t[0] > 1e-9) {
                let m = at((t[0] + t[1]) / 2.0);
                let cell = (m.0.floor() as i64, m.1.floor() as i64);
                match &mut now {
                    Some((c, _, to)) if *c == cell => *to = at(t[1]),
                    _ => pieces.extend(now.replace((cell, at(t[0]), at(t[1])))),
                }
            }
        }
        pieces.extend(now);
        for ((x, z), from, to) in pieces {
            if x < 0 || z < 0 || x >= nx as i64 || z >= nz as i64 {
                continue;
            }
            let of = |p: Point| (p.0 - x as f64, p.1 - z as f64);
            let (from, to) = (of(from), of(to));
            let length = (to.0 - from.0).hypot(to.1 - from.1);
            if length < 0.05 {
                continue;
            }
            // (A line that ends in the cell goes on to its rim.)
            let way = ((to.0 - from.0) / length, (to.1 - from.1) / length);
            let out = |p: Point, sign: f64| -> Point {
                let reach = |v: f64, d: f64| {
                    if d > 1e-9 {
                        (1.0 - v) / d
                    } else if d < -1e-9 {
                        -v / d
                    } else {
                        f64::MAX
                    }
                };
                let (dx, dz) = (way.0 * sign, way.1 * sign);
                let t = reach(p.0, dx).min(reach(p.1, dz)).max(0.0);
                (p.0 + dx * t, p.1 + dz * t)
            };
            let on = |p: Point| {
                [p.0, 1.0 - p.0, p.1, 1.0 - p.1]
                    .iter()
                    .any(|d| d.abs() < 1e-6)
            };
            let from = if on(from) { from } else { out(from, -1.0) };
            let to = if on(to) { to } else { out(to, 1.0) };
            let k = z as u32 * nx as u32 + x as u32;
            let longest = best.entry(k).or_insert(0.0);
            if length > *longest {
                *longest = length;
                found.push((k, from, to, *classes, length));
            }
        }
    }
    for (k, from, to, classes, length) in found {
        if best[&k] != length || cells.kinds[k as usize] == village::NONE {
            continue;
        }
        let (a, b) = (rim(from), rim(to));
        let (from, to) = (on_rim(a), on_rim(b));
        let side = (to.0 - from.0) * (0.5 - from.1) - (to.1 - from.1) * (0.5 - from.0);
        if a == b || (from.0 - to.0).hypot(from.1 - to.1) < 0.05 {
            continue;
        }
        let border = if side >= 0.0 {
            out.kinds[k as usize] = classes[0];
            Border {
                other: classes[1],
                from: a,
                to: b,
            }
        } else {
            out.kinds[k as usize] = classes[1];
            Border {
                other: classes[0],
                from: b,
                to: a,
            }
        };
        out.borders.insert(k, border);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: usize = 80;

    /// Outlines cells of a class each by `kind`, in one yard but for those past x 30 m.
    fn made(kind: impl Fn(Point) -> u8, lines: Vec<Line>) -> Outlined {
        let middle = |k: usize| ((k % N) as f64 * 0.5 + 0.25, (k / N) as f64 * 0.5 + 0.25);
        let kinds: Vec<u8> = (0..N * N).map(|k| kind(middle(k))).collect();
        let zone: Vec<u32> = (0..N * N)
            .map(|k| u32::from(middle(k).0 > 30.0 + 0.1 * middle(k).1))
            .collect();
        let cells = Cells {
            lo: (0.0, 0.0),
            size: (N, N),
            cell: 0.5,
            kinds: &kinds,
            zone: &zone,
            covered: &vec![false; N * N],
        };
        outline(&cells, lines)
    }

    /// Per cell with a line its middle and whether the line, on in both ways, stays within
    /// `reach` m of what `off` (m) measures in it.
    fn farthest(out: &Outlined, off: impl Fn(Point) -> f64, only: impl Fn(Point) -> bool) -> f64 {
        let mut most: f64 = 0.0;
        let mut count = 0;
        for (&k, b) in &out.borders {
            let corner = ((k as usize % N) as f64, (k as usize / N) as f64);
            for at in [b.from, b.to] {
                let p = on_rim(at);
                let p = ((corner.0 + p.0) * 0.5, (corner.1 + p.1) * 0.5);
                if only(p) {
                    most = most.max(off(p).abs());
                    count += 1;
                }
            }
        }
        assert!(count > 20, "{count} ends");
        most
    }

    /// Two lines close by each other may cross once straightened: no class runs on along a
    /// row from there to where there's none of it near.
    #[test]
    fn no_class_runs_on_past_its_lines() {
        for (slope, wide) in [(0.13, 0.5), (0.3, 0.6), (0.71, 0.7), (1.4, 0.8), (2.3, 1.2)] {
            let of = |p: Point| {
                let off = p.0 - 8.0 - slope * p.1;
                if off < 0.0 {
                    village::ASPHALT
                } else if off < wide {
                    village::LAWN
                } else if off < 2.0 * wide {
                    village::GRAVEL
                } else {
                    village::PAVERS
                }
            };
            let out = made(of, Vec::new());
            for (k, &kind) in out.kinds.iter().enumerate() {
                let (x, z) = ((k % N) as i64, (k / N) as i64);
                let near = (-MOVED..=MOVED).any(|v| {
                    (-MOVED..=MOVED).any(|u| {
                        of(((x + u) as f64 * 0.5 + 0.25, (z + v) as f64 * 0.5 + 0.25)) == kind
                    })
                });
                assert!(near, "{kind} at {x}, {z} (slope {slope})");
            }
        }
    }

    /// A slanted border's steps become one straight line, the class either side right.
    #[test]
    fn a_slanted_border_is_a_straight_line() {
        let off = |p: Point| (p.1 - 10.0 - 0.3 * p.0) / 1.044;
        let out = made(
            |p| {
                if off(p) > 0.0 {
                    village::LAWN
                } else {
                    village::PAVERS
                }
            },
            Vec::new(),
        );
        // (At the grid's own edge the line is the cells'.)
        assert!(farthest(&out, off, |p| (1.0..39.0).contains(&p.0)) < 0.3);
        // All the ends on one line: their distances to it alike.
        let ends: Vec<f64> = (out.borders.iter())
            .map(|(&k, b)| {
                let p = on_rim(b.from);
                off((
                    ((k as usize % N) as f64 + p.0) * 0.5,
                    ((k as usize / N) as f64 + p.1) * 0.5,
                ))
            })
            .collect();
        let (lo, hi) = (ends.iter()).fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        assert!(hi - lo < 0.35, "{lo} to {hi}");
        for (&k, b) in &out.borders {
            let own = out.kinds[k as usize];
            assert!(own != b.other && own != village::NONE);
            let (a, c) = (on_rim(b.from), on_rim(b.to));
            // The lawn is towards +z.
            let lawn_first = (c.0 > a.0) == (own == village::LAWN);
            assert!(lawn_first, "{b:?} of a cell of {own}");
        }
    }

    /// Where two yards' grounds differ the border is the property line itself.
    #[test]
    fn a_border_on_a_property_line_is_the_line() {
        let line = Line {
            points: vec![(30.0, 0.0), (34.0, 40.0)],
            sides: [0, 1],
        };
        let out = made(
            |p| {
                if p.0 > 30.0 + 0.1 * p.1 {
                    village::LAWN
                } else {
                    village::ASPHALT
                }
            },
            vec![line],
        );
        let off = |p: Point| (p.0 - 30.0 - 0.1 * p.1) / 1.005;
        assert!(farthest(&out, off, |_| true) < 0.02);
        assert_eq!(out.along.len(), 1);
    }

    /// A round bed stays round: its line within a cell of the circle, closed.
    #[test]
    fn a_line_all_round_a_parcel_is_followed_over_its_start() {
        let ring = vec![
            (20.0, 10.0),
            (28.0, 12.0),
            (26.0, 30.0),
            (12.0, 28.0),
            (13.0, 9.0),
            (20.0, 10.0),
        ];
        for turned in [false, true] {
            let mut points = ring.clone();
            if turned {
                points.reverse();
            }
            let near = Near::new(vec![Line {
                points,
                sides: [0, 1],
            }]);
            for ways in [[(18.0, 9.6), (22.0, 10.4)], [(22.0, 10.4), (18.0, 9.6)]] {
                let line = follow(&near, &ways);
                let long: f64 = (line.windows(2))
                    .map(|w| (w[0].0 - w[1].0).hypot(w[0].1 - w[1].1))
                    .sum();
                assert!(long < 4.3, "{line:?}");
            }
        }
    }

    #[test]
    fn a_round_bed_is_evenly_curved() {
        let off = |p: Point| (p.0 - 15.1).hypot(p.1 - 20.2) - 6.0;
        let out = made(
            |p| {
                if off(p) < 0.0 {
                    village::SOIL
                } else {
                    village::LAWN
                }
            },
            Vec::new(),
        );
        assert!(farthest(&out, off, |_| true) < 0.6);
        // Every end is another cell's too.
        let mut ends: HashMap<(i64, i64), usize> = HashMap::new();
        for (&k, b) in &out.borders {
            for at in [b.from, b.to] {
                let p = on_rim(at);
                let whole = |v: f64| (v * 64.0).round() as i64;
                *ends
                    .entry((
                        whole((k as usize % N) as f64 + p.0),
                        whole((k as usize / N) as f64 + p.1),
                    ))
                    .or_default() += 1;
            }
        }
        let single = ends.values().filter(|&&c| c == 1).count();
        assert!(single <= ends.len() / 10, "{single} of {} open", ends.len());
    }
}
