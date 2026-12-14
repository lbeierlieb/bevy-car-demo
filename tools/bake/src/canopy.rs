//! The trees, hedges and bushes of the survey's surface model (DOM20, 20 cm, from aerial
//! photos matched in stereo) over its ground (DGM1): boiled down once per tile into a
//! small cached product (`tools/bake/cache/canopy_<e>_<n>.bin`), which the bake reads
//! (`country.rs` places them).
//!
//! Per tile: the canopy height model (the surface over the ground, `CELL` cells, each the
//! mean of 2 × 2 pixels), the map's houses (and the survey's footprints the bake adds)
//! masked (`MASK_ROOM` round them); segments
//! grown downhill from the local maxima of the smoothed heights (a marker-controlled
//! watershed: a top's window widens with its height, `top_window`; a segment reaches down
//! to `FLOOR` of its top and `reach` from it). Segments mostly smooth inside (planes:
//! roofs the map lacks, cars, bales; `ROOF_SHARE` of their inner cells under
//! `SMOOTH_RESIDUAL`) are left out. Chains of low segments (`HEDGE_TALLEST`) touching one
//! another that are long and narrow (`HEDGE_SHORTEST`, `HEDGE_WIDEST`, `HEDGE_SLENDER`)
//! are hedges: a line through their middles, their height and width (but hedges in rows,
//! `ROWS`: solar tables, poly tunnels); every other segment is a crown: its top, height, radius (of its area) and how pointed its top is.
//!
//! A cached tile is kept while its version (`VERSION`, bumped with any change to these
//! rules) and the houses on it (`key`) are the same. Tiles are boiled on several threads.
//! `bake canopy` draws a tile's window with what it boils down to, for tuning.

use std::collections::{BTreeMap, BinaryHeap};
use std::io::Cursor;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::survey::Product;
use crate::{Error, Point};

/// Bumped with every change to the boil-down's rules or its file: the cached tiles are
/// boiled again.
const VERSION: u32 = 2;

/// The canopy height model's cell (m): 2 × 2 of the DOM20's pixels.
pub const CELL: f64 = 0.4;
/// A tile's side (m), its DOM20 pixels and its cells along it.
const TILE: f64 = 1000.0;
const PIXELS: usize = 5000;
const SIDE: usize = 2500;

/// Vegetation is this high over the ground at least (m).
const LOWEST: f32 = 1.0;
/// The map's houses are masked this far round (m): their eaves, and the walls' blur.
const MASK_ROOM: f64 = 0.6;
/// The heights are smoothed with a Gaussian this wide (cells) before the tops are found.
const BLUR: f32 = 1.5;
/// A top is the highest point within this far of it (m) at its height `h`.
fn top_window(h: f32) -> f32 {
    1.0 + 0.06 * h
}
/// A segment reaches down to this share of its top's height, this far from it at most
/// (m; a low one's far enough to meet the next along a hedge), and uphill by `UPHILL` at
/// most (m, the smoothed heights' noise).
const FLOOR: f32 = 0.3;
fn reach(h: f32) -> f32 {
    (1.5 + 0.4 * h).max(4.0)
}
const UPHILL: f32 = 0.3;
/// Planes: a cell is smooth when a plane fitted to the cells within `ROUGH_WINDOW` of it
/// is off by under `SMOOTH_RESIDUAL` (m, RMS); a segment with `ROOF_LEAST` inner cells or
/// more, `ROOF_SHARE` of them smooth, is a roof, a car or a bale.
const ROUGH_WINDOW: i64 = 2;
const SMOOTH_RESIDUAL: f32 = 0.05;
const ROOF_LEAST: usize = 10;
const ROOF_SHARE: f32 = 0.4;
/// Hedges: chains of segments this tall at most (m), this long at least (m), this wide at
/// most (m, their area over their length), at least this many times as long as wide.
const HEDGE_TALLEST: f32 = 5.0;
const HEDGE_SHORTEST: f64 = 12.0;
const HEDGE_WIDEST: f64 = 5.0;
const HEDGE_SLENDER: f64 = 4.0;
/// Hedges in rows (`ROWS` or more others running alongside within `ROWS_APART` m of its
/// middle, `ROWS_TURN` degrees at most askew) are solar tables, poly tunnels or a
/// nursery's rows, not hedges: left out (nor are they crowns).
const ROWS: usize = 2;
const ROWS_APART: f64 = 20.0;
const ROWS_TURN: f64 = 10.0;
/// A hedge's line is simplified to this (m).
const HEDGE_TOLERANCE: f64 = 0.5;
/// A crown covers this many cells at least.
const SMALLEST: usize = 5;

/// A tree's or bush's crown (UTM metres, or a grid's metres while boiled).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crown {
    /// Its top.
    pub at: Point,
    /// Its height over the ground (m).
    pub height: f32,
    /// The radius of its area (m).
    pub radius: f32,
    /// How far its top stands over the crown 1.0–1.6 m round it (m): a conifer's pointed
    /// top stands out, a broadleaf's dome doesn't.
    pub drop: f32,
}

/// A hedge: a line through its middle, its height and width (m).
#[derive(Clone, Debug, PartialEq)]
pub struct Hedge {
    pub points: Vec<Point>,
    pub height: f32,
    pub width: f32,
}

/// What a tile boils down to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Canopy {
    pub crowns: Vec<Crown>,
    pub hedges: Vec<Hedge>,
    /// Segments left out as planes (roofs, cars, bales).
    pub planes: usize,
    /// Hedges left out as rows (`ROWS`).
    pub rows: usize,
}

/// A square grid of heights over the ground (m), `CELL` cells, rows from north to south;
/// positions in metres east and south of its north-west corner.
pub struct Chm {
    pub side: usize,
    pub heights: Vec<f32>,
}

impl Chm {
    /// The cell's middle.
    fn at(&self, c: usize) -> Point {
        (
            ((c % self.side) as f64 + 0.5) * CELL,
            ((c / self.side) as f64 + 0.5) * CELL,
        )
    }

    /// The residual (RMS, m) of a plane fitted over the (2r+1)² cells round each cell
    /// (0 at the border and under `LOWEST`).
    fn roughness(&self, r: i64) -> Vec<f32> {
        let (h, s) = (&self.heights, self.side as i64);
        let mut out = vec![0.0f32; h.len()];
        let n = ((2 * r + 1) * (2 * r + 1)) as f32;
        let su2: f32 = (-r..=r).map(|u| (u * u) as f32).sum::<f32>() * (2 * r + 1) as f32;
        for j in r..s - r {
            for i in r..s - r {
                let c = (j * s + i) as usize;
                if h[c] < LOWEST {
                    continue;
                }
                let (mut s1, mut s2, mut su, mut sv) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for v in -r..=r {
                    for u in -r..=r {
                        let z = h[((j + v) * s + i + u) as usize] - h[c];
                        s1 += z;
                        s2 += z * z;
                        su += u as f32 * z;
                        sv += v as f32 * z;
                    }
                }
                let residual = s2 - s1 * s1 / n - (su * su + sv * sv) / su2;
                out[c] = (residual.max(0.0) / n).sqrt();
            }
        }
        out
    }

    /// Gaussian blur, `sigma` cells wide.
    fn blurred(&self, sigma: f32) -> Vec<f32> {
        let s = self.side as i64;
        let r = (sigma * 2.5).ceil() as i64;
        let k: Vec<f32> = (-r..=r)
            .map(|d| (-(d * d) as f32 / (2.0 * sigma * sigma)).exp())
            .collect();
        let sum: f32 = k.iter().sum();
        let k: Vec<f32> = k.iter().map(|v| v / sum).collect();
        let pass = |from: &[f32], (dx, dy): (i64, i64)| {
            let mut out = vec![0.0f32; from.len()];
            for j in 0..s {
                for i in 0..s {
                    let mut v = 0.0;
                    for d in -r..=r {
                        let (x, y) = ((i + d * dx).clamp(0, s - 1), (j + d * dy).clamp(0, s - 1));
                        v += k[(d + r) as usize] * from[(y * s + x) as usize];
                    }
                    out[(j * s + i) as usize] = v;
                }
            }
            out
        };
        pass(&pass(&self.heights, (1, 0)), (0, 1))
    }

    /// Ground (0) inside and within `room` of these outlines (grid metres).
    fn mask(&mut self, outlines: &[Vec<Point>], room: f64) {
        let s = self.side;
        let cell = |v: f64| ((v / CELL).floor().max(0.0) as usize).min(s - 1);
        for outline in outlines.iter().filter(|o| o.len() >= 3) {
            let (lo, hi) = bounds(outline);
            for j in cell(lo.1 - room)..=cell(hi.1 + room) {
                for i in cell(lo.0 - room)..=cell(hi.0 + room) {
                    let p = ((i as f64 + 0.5) * CELL, (j as f64 + 0.5) * CELL);
                    let n = outline.len();
                    let near =
                        (0..n).any(|k| to_segment(p, outline[k], outline[(k + 1) % n]) < room);
                    if near || crate::terrain::inside(outline, p) {
                        self.heights[j * s + i] = 0.0;
                    }
                }
            }
        }
    }
}

fn bounds(points: &[Point]) -> (Point, Point) {
    points.iter().fold(
        ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
        |(lo, hi), p| {
            (
                (lo.0.min(p.0), lo.1.min(p.1)),
                (hi.0.max(p.0), hi.1.max(p.1)),
            )
        },
    )
}

fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dz * dz).max(1e-12);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dz) / len2).clamp(0.0, 1.0);
    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dz * t)
}

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// A segment: one crown, a piece of a hedge, or a plane.
#[derive(Clone, Debug, Default)]
struct Segment {
    top: usize,
    /// The highest cell's height.
    height: f32,
    cells: usize,
    /// Sums of its cells' columns and rows, for its middle.
    sum: (f64, f64),
    /// The cells 1.0–1.6 m from the top: their heights' sum, and how many.
    shoulder: (f32, usize),
    /// Cells with all four neighbours in it, and how many of them smooth.
    inner: usize,
    smooth: usize,
}

impl Segment {
    fn middle(&self) -> Point {
        let n = self.cells.max(1) as f64;
        ((self.sum.0 / n + 0.5) * CELL, (self.sum.1 / n + 0.5) * CELL)
    }

    fn area(&self) -> f64 {
        self.cells as f64 * CELL * CELL
    }

    fn plane(&self) -> bool {
        self.inner >= ROOF_LEAST && self.smooth as f32 >= ROOF_SHARE * self.inner as f32
    }
}

/// The segments of a grid, and each cell's (`u32::MAX`: none).
fn segments(chm: &Chm) -> (Vec<u32>, Vec<Segment>) {
    let (h, side) = (&chm.heights, chm.side);
    let s = side as i64;
    let smooth = chm.blurred(BLUR);
    let mut labels = vec![u32::MAX; h.len()];
    let mut segs: Vec<Segment> = Vec::new();
    let mut heap = BinaryHeap::new();
    // (Heights are positive: their bits order as they do.)
    let ordered = |v: f32| v.max(0.0).to_bits();
    for j in 0..s {
        for i in 0..s {
            let c = (j * s + i) as usize;
            let v = smooth[c];
            if h[c] < LOWEST || v < LOWEST {
                continue;
            }
            let window = top_window(v);
            let r = (window / CELL as f32).ceil() as i64;
            let top = (-r..=r).all(|dj| {
                (-r..=r).all(|di| {
                    let (x, y) = (i + di, j + dj);
                    let far = ((di * di + dj * dj) as f32).sqrt() * CELL as f32 > window;
                    if (di, dj) == (0, 0) || far || x < 0 || y < 0 || x >= s || y >= s {
                        return true;
                    }
                    let o = smooth[(y * s + x) as usize];
                    // (Of a plateau, the first cell in reading order.)
                    o < v || (o == v && (dj, di) > (0, 0))
                })
            });
            if top {
                labels[c] = segs.len() as u32;
                segs.push(Segment {
                    top: c,
                    ..Default::default()
                });
                heap.push((ordered(v), std::cmp::Reverse(c)));
            }
        }
    }
    // Grown downhill, highest first (ties broken by the cell: the same every time).
    while let Some((_, std::cmp::Reverse(c))) = heap.pop() {
        let l = labels[c];
        let seg = &mut segs[l as usize];
        let (i, j) = ((c % side) as i64, (c / side) as i64);
        let (ti, tj) = ((seg.top % side) as i64, (seg.top / side) as i64);
        let top = h[seg.top];
        let d = |x: i64, y: i64| (((x - ti).pow(2) + (y - tj).pow(2)) as f32).sqrt() * CELL as f32;
        seg.cells += 1;
        seg.sum.0 += i as f64;
        seg.sum.1 += j as f64;
        seg.height = seg.height.max(h[c]);
        if (1.0..1.6).contains(&d(i, j)) {
            seg.shoulder.0 += h[c];
            seg.shoulder.1 += 1;
        }
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (x, y) = (i + di, j + dj);
            if x < 0 || y < 0 || x >= s || y >= s {
                continue;
            }
            let o = (y * s + x) as usize;
            let low = h[o] < LOWEST || h[o] < FLOOR * top;
            if labels[o] != u32::MAX
                || low
                || smooth[o] > smooth[c] + UPHILL
                || d(x, y) > reach(top)
            {
                continue;
            }
            labels[o] = l;
            heap.push((ordered(smooth[o]), std::cmp::Reverse(o)));
        }
    }
    // How smooth each is inside.
    let rough = chm.roughness(ROUGH_WINDOW);
    for j in 1..s - 1 {
        for i in 1..s - 1 {
            let c = (j * s + i) as usize;
            let l = labels[c];
            if l == u32::MAX
                || [c - 1, c + 1, c - side, c + side]
                    .iter()
                    .any(|&o| labels[o] != l)
            {
                continue;
            }
            let seg = &mut segs[l as usize];
            seg.inner += 1;
            if rough[c] > 0.0 && rough[c] < SMOOTH_RESIDUAL {
                seg.smooth += 1;
            }
        }
    }
    (labels, segs)
}

/// Boils a grid down (positions in its metres).
pub fn boil(chm: &Chm) -> Canopy {
    let side = chm.side;
    let (labels, segs) = segments(chm);
    let low = |l: u32| {
        l != u32::MAX && !segs[l as usize].plane() && segs[l as usize].height <= HEDGE_TALLEST
    };
    // The low segments touching each other.
    let mut pairs = Vec::new();
    for c in 0..labels.len() {
        let a = labels[c];
        if !low(a) {
            continue;
        }
        let right = ((c + 1) % side != 0).then_some(c + 1);
        for o in right.into_iter().chain(Some(c + side)) {
            if let Some(&b) = labels.get(o)
                && b != a
                && low(b)
            {
                pairs.push((a.min(b), a.max(b)));
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    let mut next: Vec<Vec<u32>> = vec![Vec::new(); segs.len()];
    for &(a, b) in &pairs {
        next[a as usize].push(b);
        next[b as usize].push(a);
    }
    let mut out = Canopy::default();
    let mut in_hedge = vec![false; segs.len()];
    let mut done = vec![false; segs.len()];
    for start in 0..segs.len() {
        if done[start] || next[start].is_empty() {
            continue;
        }
        let chain = connected(&next, start as u32, |_| true);
        for &l in &chain {
            done[l as usize] = true;
        }
        hedges(&segs, &next, chain, &mut in_hedge, &mut out.hedges);
    }
    let all = out.hedges.len();
    out.hedges = without_rows(std::mem::take(&mut out.hedges));
    out.rows = all - out.hedges.len();
    for (l, seg) in segs.iter().enumerate() {
        if seg.plane() {
            out.planes += 1;
        } else if !in_hedge[l] && seg.cells >= SMALLEST {
            let top = chm.heights[seg.top];
            let drop = match seg.shoulder {
                (sum, n) if n > 0 => (top - sum / n as f32).max(0.0),
                _ => 0.0,
            };
            out.crowns.push(Crown {
                at: chm.at(seg.top),
                height: seg.height,
                radius: (seg.area() / std::f64::consts::PI).sqrt() as f32,
                drop,
            });
        }
    }
    out
}

/// The segments reached from `from` through those `keep` keeps, in the order reached.
fn connected(next: &[Vec<u32>], from: u32, keep: impl Fn(u32) -> bool) -> Vec<u32> {
    let mut seen = std::collections::BTreeSet::from([from]);
    let mut out = vec![from];
    let mut k = 0;
    while k < out.len() {
        for &b in &next[out[k] as usize] {
            if keep(b) && seen.insert(b) {
                out.push(b);
            }
        }
        k += 1;
    }
    out
}

/// The hedges in a chain of low segments: its longest path while that's long and narrow
/// enough, then the same on each chain left.
fn hedges(
    segs: &[Segment],
    next: &[Vec<u32>],
    chain: Vec<u32>,
    in_hedge: &mut [bool],
    out: &mut Vec<Hedge>,
) {
    let mut todo = vec![chain];
    while let Some(chain) = todo.pop() {
        if chain.len() < 2 {
            continue;
        }
        let set: std::collections::BTreeSet<u32> = chain.iter().copied().collect();
        // The farthest from the first, then the farthest from that: the path between.
        let (far, _) = farthest(segs, next, &set, chain[0]);
        let (end, before) = farthest(segs, next, &set, far);
        let mut path = vec![end];
        while let Some(&b) = before.get(&path[path.len() - 1]) {
            path.push(b);
        }
        let points: Vec<Point> = path.iter().map(|&l| segs[l as usize].middle()).collect();
        let along: f64 = points.windows(2).map(|w| distance(w[0], w[1])).sum();
        // What the path holds: its segments, and those within half the widest of it.
        let held: Vec<u32> = (chain.iter().copied())
            .filter(|&l| {
                let m = segs[l as usize].middle();
                path.contains(&l)
                    || (points.windows(2)).any(|w| to_segment(m, w[0], w[1]) <= HEDGE_WIDEST / 2.0)
            })
            .collect();
        let area: f64 = held.iter().map(|&l| segs[l as usize].area()).sum();
        // (Its ends reach on past their segments' middles by about half its width.)
        let width = area / along.max(1e-6);
        let length = along + width;
        let width = area / length;
        if length < HEDGE_SHORTEST || width > HEDGE_WIDEST || length < HEDGE_SLENDER * width {
            continue;
        }
        let mut heights: Vec<f32> = held.iter().map(|&l| segs[l as usize].height).collect();
        heights.sort_by(f32::total_cmp);
        out.push(Hedge {
            points: simplified(&points, HEDGE_TOLERANCE),
            height: heights[heights.len() / 2],
            width: width as f32,
        });
        for &l in &held {
            in_hedge[l as usize] = true;
        }
        // What's left may be several chains (branches).
        let mut left: std::collections::BTreeSet<u32> =
            set.into_iter().filter(|l| !held.contains(l)).collect();
        while let Some(&first) = left.iter().next() {
            let piece = connected(next, first, |b| left.contains(&b));
            for l in &piece {
                left.remove(l);
            }
            todo.push(piece);
        }
    }
}

/// The segment of `set` farthest from `from` along the chain (between middles), and the
/// way back from each segment reached.
fn farthest(
    segs: &[Segment],
    next: &[Vec<u32>],
    set: &std::collections::BTreeSet<u32>,
    from: u32,
) -> (u32, BTreeMap<u32, u32>) {
    let mut best: BTreeMap<u32, f64> = BTreeMap::from([(from, 0.0)]);
    let mut before = BTreeMap::new();
    let mut heap = BinaryHeap::new();
    heap.push((std::cmp::Reverse(0u64), from));
    let (mut far, mut most) = (from, 0.0);
    while let Some((std::cmp::Reverse(d), l)) = heap.pop() {
        let d = f64::from_bits(d);
        if d > best[&l] {
            continue;
        }
        if d > most {
            (far, most) = (l, d);
        }
        for &b in next[l as usize].iter().filter(|b| set.contains(b)) {
            let nd = d + distance(segs[l as usize].middle(), segs[b as usize].middle());
            if best.get(&b).is_none_or(|&o| nd < o) {
                best.insert(b, nd);
                before.insert(b, l);
                heap.push((std::cmp::Reverse(nd.to_bits()), b));
            }
        }
    }
    (far, before)
}

/// The hedges but those in rows (`ROWS`).
fn without_rows(hedges: Vec<Hedge>) -> Vec<Hedge> {
    let way = |h: &Hedge| {
        let (a, b) = (h.points[0], h.points[h.points.len() - 1]);
        let l = distance(a, b).max(1e-9);
        ((b.0 - a.0) / l, (b.1 - a.1) / l)
    };
    let middle = |h: &Hedge| {
        let (a, b) = (h.points[0], h.points[h.points.len() - 1]);
        ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
    };
    let in_rows: Vec<bool> = (hedges.iter())
        .map(|h| {
            let (w, m) = (way(h), middle(h));
            let alongside = (hedges.iter())
                .filter(|o| !std::ptr::eq(*o, h))
                .filter(|o| {
                    let v = way(o);
                    (w.0 * v.0 + w.1 * v.1).abs() > ROWS_TURN.to_radians().cos()
                        && (o.points.windows(2)).any(|s| to_segment(m, s[0], s[1]) < ROWS_APART)
                })
                .count();
            alongside >= ROWS
        })
        .collect();
    (hedges.into_iter().zip(in_rows))
        .filter(|(_, rows)| !rows)
        .map(|(h, _)| h)
        .collect()
}

/// Douglas–Peucker.
fn simplified(points: &[Point], tolerance: f64) -> Vec<Point> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let (a, b) = (points[0], points[points.len() - 1]);
    let (k, d) = (1..points.len() - 1)
        .map(|k| (k, to_segment(points[k], a, b)))
        .fold((0, 0.0), |m, x| if x.1 > m.1 { x } else { m });
    if d <= tolerance {
        return vec![a, b];
    }
    let mut out = simplified(&points[..=k], tolerance);
    out.pop();
    out.extend(simplified(&points[k..], tolerance));
    out
}

/// A tile's canopy height model: the surface model's pixels over the ground's (1 m,
/// 1000², rows from north to south), its houses (grid metres) masked.
fn tile_chm(dom: &[f32], ground: &[f32], houses: &[Vec<Point>]) -> Chm {
    let g = |x: f64, y: f64| {
        // Bilinear between the 1 m pixels' middles.
        let (x, y) = ((x - 0.5).clamp(0.0, 998.999), (y - 0.5).clamp(0.0, 998.999));
        let (ix, iy) = (x as usize, y as usize);
        let (fx, fy) = ((x - ix as f64) as f32, (y - iy as f64) as f32);
        let at = |i: usize, j: usize| ground[j * 1000 + i];
        let row = |j| at(ix, j) * (1.0 - fx) + at(ix + 1, j) * fx;
        row(iy) * (1.0 - fy) + row(iy + 1) * fy
    };
    let mut heights = vec![0.0f32; SIDE * SIDE];
    for j in 0..SIDE {
        for i in 0..SIDE {
            let (mut sum, mut n) = (0.0, 0.0);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let v = dom[(2 * j + dy) * PIXELS + 2 * i + dx];
                // (No data: the ground.)
                if v.is_finite() && v > -100.0 {
                    sum += v;
                    n += 1.0;
                }
            }
            let ground = g((i as f64 + 0.5) * CELL, (j as f64 + 0.5) * CELL);
            if n > 0.0 && ground.is_finite() {
                heights[j * SIDE + i] = (sum / n - ground).max(0.0);
            }
        }
    }
    let mut chm = Chm {
        side: SIDE,
        heights,
    };
    chm.mask(houses, MASK_ROOM);
    chm
}

/// A float32 GeoTIFF's pixels.
fn floats(bytes: Vec<u8>, what: &str) -> Result<Vec<f32>, Error> {
    let mut decoder = tiff::decoder::Decoder::new(Cursor::new(bytes))?;
    match decoder.read_image()? {
        tiff::decoder::DecodingResult::F32(v) => Ok(v),
        _ => Err(format!("{what}: expected float32 heights").into()),
    }
}

/// The surface model's tile, rows from north to south. Some tiles' LZW chunks lack
/// their end code, which the tiff crate refuses: such a tile is read chunk by chunk,
/// those chunks decoded as far as they go (`lenient`).
fn dom(tile: (i64, i64)) -> Result<Vec<f32>, Error> {
    use tiff::decoder::DecodingResult;
    let what = format!("dom20 {}_{}", tile.0, tile.1);
    let bytes = Product::Dom20.tile(tile)?;
    let mut decoder = tiff::decoder::Decoder::new(Cursor::new(&bytes[..]))?;
    if decoder.dimensions()? != (PIXELS as u32, PIXELS as u32) {
        return Err(format!("{what}: expected {PIXELS}² pixels").into());
    }
    if let Ok(DecodingResult::F32(heights)) = decoder.read_image() {
        return Ok(heights);
    }
    let mut decoder = tiff::decoder::Decoder::new(Cursor::new(&bytes[..]))?;
    let (cw, ch) = decoder.chunk_dimensions();
    let (cw, ch) = (cw as usize, ch as usize);
    let offsets = decoder.get_tag_u64_vec(tiff::tags::Tag::TileOffsets)?;
    let counts = decoder.get_tag_u64_vec(tiff::tags::Tag::TileByteCounts)?;
    let little = bytes.starts_with(b"II");
    let across = PIXELS.div_ceil(cw);
    let mut out = vec![f32::NAN; PIXELS * PIXELS];
    for (i, (&at, &count)) in offsets.iter().zip(&counts).enumerate() {
        let (dw, dh) = decoder.chunk_data_dimensions(i as u32);
        let (dw, dh) = (dw as usize, dh as usize);
        // Rows `stride` long.
        let (floats, stride) = match decoder.read_chunk(i as u32) {
            Ok(DecodingResult::F32(v)) => (v, dw),
            _ => {
                let raw = bytes
                    .get(at as usize..(at + count) as usize)
                    .ok_or_else(|| format!("{what}: chunk {i} past the file's end"))?;
                (lenient(raw, cw * ch, little), cw)
            }
        };
        let (x0, y0) = ((i % across) * cw, (i / across) * ch);
        for y in 0..dh {
            for x in 0..dw {
                if let Some(&v) = floats.get(y * stride + x) {
                    out[(y0 + y) * PIXELS + x0 + x] = v;
                }
            }
        }
    }
    Ok(out)
}

/// An LZW chunk of `count` floats decoded as far as it goes (the rest NaN: no data).
fn lenient(raw: &[u8], count: usize, little: bool) -> Vec<f32> {
    let mut decoder = weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8);
    let mut bytes = vec![0u8; count * 4];
    let (mut read, mut written) = (0, 0);
    while read < raw.len() && written < bytes.len() {
        let result = decoder.decode_bytes(&raw[read..], &mut bytes[written..]);
        read += result.consumed_in;
        written += result.consumed_out;
        if result.status.is_err() || result.consumed_in + result.consumed_out == 0 {
            break;
        }
    }
    (bytes.chunks(4).enumerate())
        .map(|(k, b)| {
            let b = [b[0], b[1], b[2], b[3]];
            match (k * 4 < written, little) {
                (false, _) => f32::NAN,
                (true, true) => f32::from_le_bytes(b),
                (true, false) => f32::from_be_bytes(b),
            }
        })
        .collect()
}

/// What a cached tile is of: the version and the houses on it (to the centimetre).
fn key(houses: &[Vec<Point>]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ u64::from(VERSION);
    let mut eat = |v: u64| {
        for b in v.to_le_bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for outline in houses {
        eat(outline.len() as u64);
        for p in outline {
            eat((p.0 * 100.0).round() as i64 as u64);
            eat((p.1 * 100.0).round() as i64 as u64);
        }
    }
    h
}

/// A tile's canopy as cached (grid metres to the decimetre, heights to the centimetre),
/// deflated.
fn encode(canopy: &Canopy, key: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let dm = |v: f64| ((v * 10.0).round().clamp(0.0, 65535.0) as u16).to_le_bytes();
    let cm = |v: f32| ((v * 100.0).round().clamp(0.0, 65535.0) as u16).to_le_bytes();
    out.extend(b"CNPY");
    out.extend(VERSION.to_le_bytes());
    out.extend(key.to_le_bytes());
    out.extend((canopy.planes as u32).to_le_bytes());
    out.extend((canopy.rows as u32).to_le_bytes());
    out.extend((canopy.crowns.len() as u32).to_le_bytes());
    for c in &canopy.crowns {
        for bytes in [
            dm(c.at.0),
            dm(c.at.1),
            cm(c.height),
            cm(c.radius),
            cm(c.drop),
        ] {
            out.extend(bytes);
        }
    }
    out.extend((canopy.hedges.len() as u32).to_le_bytes());
    for hedge in &canopy.hedges {
        out.extend(cm(hedge.height));
        out.extend(cm(hedge.width));
        out.extend((hedge.points.len() as u32).to_le_bytes());
        for p in &hedge.points {
            out.extend(dm(p.0));
            out.extend(dm(p.1));
        }
    }
    miniz_oxide::deflate::compress_to_vec(&out, 6)
}

/// A cached tile's canopy, if it's of this version and key.
fn decode(file: &[u8], key: u64) -> Option<Canopy> {
    let raw = miniz_oxide::inflate::decompress_to_vec(file).ok()?;
    let mut at = 0;
    let mut take = |n: usize| -> Option<&[u8]> {
        let bytes = raw.get(at..at + n)?;
        at += n;
        Some(bytes)
    };
    let u16_at = |b: &[u8], k: usize| u16::from_le_bytes([b[2 * k], b[2 * k + 1]]);
    let u32_ = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    if take(4)? != b"CNPY" || u32_(take(4)?) != VERSION {
        return None;
    }
    if u64::from_le_bytes(take(8)?.try_into().ok()?) != key {
        return None;
    }
    let mut canopy = Canopy {
        planes: u32_(take(4)?) as usize,
        rows: u32_(take(4)?) as usize,
        ..Default::default()
    };
    let (dm, cm) = (|v: u16| f64::from(v) / 10.0, |v: u16| f32::from(v) / 100.0);
    for _ in 0..u32_(take(4)?) {
        let b = take(10)?;
        canopy.crowns.push(Crown {
            at: (dm(u16_at(b, 0)), dm(u16_at(b, 1))),
            height: cm(u16_at(b, 2)),
            radius: cm(u16_at(b, 3)),
            drop: cm(u16_at(b, 4)),
        });
    }
    for _ in 0..u32_(take(4)?) {
        let b = take(8)?;
        let (height, width, n) = (cm(u16_at(b, 0)), cm(u16_at(b, 1)), u32_(&b[4..]));
        let points = (0..n)
            .map(|_| take(4).map(|b| (dm(u16_at(b, 0)), dm(u16_at(b, 1)))))
            .collect::<Option<_>>()?;
        canopy.hedges.push(Hedge {
            points,
            height,
            width,
        });
    }
    Some(canopy)
}

/// The DGM1's pixels of a tile (rows from north to south), if the bake has it.
pub type Ground<'a> = dyn Fn((i64, i64)) -> Option<&'a [f32]> + Sync + 'a;

/// The canopy of these tiles (`(e, n)` in km), in UTM metres: each from the cache while
/// its version and houses are the same, else boiled down from the surface model and the
/// ground, on several threads. `houses`: their outlines in UTM metres.
pub fn canopy(
    tiles: &[(i64, i64)],
    houses: &[Vec<Point>],
    ground: &Ground,
) -> Result<Vec<Canopy>, Error> {
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(8);
    let next = AtomicUsize::new(0);
    let boiled = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Result<Canopy, String>>>> = Mutex::new(vec![None; tiles.len()]);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&tile) = tiles.get(k) else { break };
                    let result = one(tile, houses, ground, &boiled).map_err(|e| e.to_string());
                    results.lock().unwrap()[k] = Some(result);
                }
            });
        }
    });
    eprintln!(
        "canopy: {} tiles, {} boiled down now",
        tiles.len(),
        boiled.load(Ordering::Relaxed)
    );
    (results.into_inner().unwrap().into_iter())
        .map(|r| r.expect("every tile is done").map_err(Error::from))
        .collect()
}

/// A tile's south-west corner in UTM metres, and the conversions between its grid metres
/// (east and south of its north-west corner) and UTM.
fn grid_to_utm(tile: (i64, i64)) -> impl Fn(Point) -> Point {
    let (west, north) = (tile.0 as f64 * TILE, (tile.1 + 1) as f64 * TILE);
    move |p| (west + p.0, north - p.1)
}

/// One tile's canopy (UTM metres).
fn one(
    tile: (i64, i64),
    houses: &[Vec<Point>],
    ground: &Ground,
    boiled: &AtomicUsize,
) -> Result<Canopy, Error> {
    let (west, north) = (tile.0 as f64 * TILE, (tile.1 + 1) as f64 * TILE);
    // Its houses in grid metres.
    let near = |p: &Point| {
        (west - 5.0..west + TILE + 5.0).contains(&p.0)
            && (north - TILE - 5.0..north + 5.0).contains(&p.1)
    };
    let mine: Vec<Vec<Point>> = (houses.iter())
        .filter(|o| o.iter().any(near))
        .map(|o| o.iter().map(|p| (p.0 - west, north - p.1)).collect())
        .collect();
    let key = key(&mine);
    let path = std::path::Path::new(crate::CACHE).join(format!("canopy_{}_{}.bin", tile.0, tile.1));
    let grid = match std::fs::read(&path).ok().and_then(|f| decode(&f, key)) {
        Some(canopy) => canopy,
        None => {
            let ground =
                ground(tile).ok_or_else(|| format!("no dgm1 tile {}_{}", tile.0, tile.1))?;
            let chm = tile_chm(&dom(tile)?, ground, &mine);
            let canopy = boil(&chm);
            std::fs::create_dir_all(crate::CACHE)?;
            std::fs::write(&path, encode(&canopy, key))?;
            boiled.fetch_add(1, Ordering::Relaxed);
            canopy
        }
    };
    let utm = grid_to_utm(tile);
    Ok(Canopy {
        crowns: (grid.crowns.iter())
            .map(|c| Crown {
                at: utm(c.at),
                ..*c
            })
            .collect(),
        hedges: (grid.hedges.iter())
            .map(|h| Hedge {
                points: h.points.iter().map(|&p| utm(p)).collect(),
                ..*h
            })
            .collect(),
        planes: grid.planes,
        rows: grid.rows,
    })
}

/// `bake canopy <e>_<n> <x> <y> <size> <out.png>`: a picture of a tile's window (`size`
/// cells from cell `(x, y)`, from its north-west corner): the heights in grey, the crowns'
/// discs (conifers' in blue: `drop` over 1 m), the hedges in yellow. No houses masked.
pub fn picture(tile: &str, x0: usize, y0: usize, size: usize, out: &str) -> Result<(), Error> {
    let (e, n) = tile
        .split_once('_')
        .and_then(|(e, n)| Some((e.parse::<i64>().ok()?, n.parse::<i64>().ok()?)))
        .ok_or("a tile is <east km>_<north km>")?;
    let ground = floats(Product::Dgm1.tile((e, n))?, "dgm1")?;
    let chm = tile_chm(&dom((e, n))?, &ground, &[]);
    let canopy = boil(&chm);
    eprintln!(
        "{} crowns, {} hedges; {} planes and {} rows left out",
        canopy.crowns.len(),
        canopy.hedges.len(),
        canopy.planes,
        canopy.rows
    );
    let size = size.min(SIDE - x0).min(SIDE - y0);
    let mut rgb = vec![0u8; size * size * 3];
    for y in 0..size {
        for x in 0..size {
            let v = (chm.heights[(y0 + y) * SIDE + x0 + x].clamp(0.0, 30.0) * 6.0) as u8;
            rgb[(y * size + x) * 3..][..3].copy_from_slice(&[v, v, v]);
        }
    }
    let mut dot = |p: Point, colour: [u8; 3]| {
        let (x, y) = (
            (p.0 / CELL) as i64 - x0 as i64,
            (p.1 / CELL) as i64 - y0 as i64,
        );
        if (0..size as i64).contains(&x) && (0..size as i64).contains(&y) {
            rgb[(y as usize * size + x as usize) * 3..][..3].copy_from_slice(&colour);
        }
    };
    for c in &canopy.crowns {
        let colour = if c.drop > 1.0 {
            [80, 140, 255]
        } else {
            [60, 220, 60]
        };
        let steps = (c.radius / CELL as f32 * 7.0) as usize + 8;
        for k in 0..steps {
            let a = k as f64 / steps as f64 * std::f64::consts::TAU;
            let r = f64::from(c.radius);
            dot((c.at.0 + r * a.cos(), c.at.1 + r * a.sin()), colour);
        }
        dot(c.at, [255, 40, 40]);
    }
    for hedge in &canopy.hedges {
        for w in hedge.points.windows(2) {
            let steps = (distance(w[0], w[1]) / CELL * 2.0) as usize + 1;
            for k in 0..=steps {
                let t = k as f64 / steps as f64;
                dot(
                    (
                        w[0].0 + (w[1].0 - w[0].0) * t,
                        w[0].1 + (w[1].1 - w[0].1) * t,
                    ),
                    [255, 230, 0],
                );
            }
        }
    }
    png(out, size, size, &rgb)
}

/// Writes an RGB picture as a PNG.
pub fn png(path: &str, width: usize, height: usize, rgb: &[u8]) -> Result<(), Error> {
    let mut raw = Vec::with_capacity((width * 3 + 1) * height);
    for row in rgb.chunks(width * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let crc = |bytes: &[u8]| {
        let mut c = 0xffff_ffffu32;
        for &b in bytes {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    };
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], body: &[u8]| {
        file.extend((body.len() as u32).to_be_bytes());
        let tagged = [kind, body].concat();
        file.extend_from_slice(&tagged);
        file.extend(crc(&tagged).to_be_bytes());
    };
    let head = [
        (width as u32).to_be_bytes().as_slice(),
        &(height as u32).to_be_bytes(),
        &[8, 2, 0, 0, 0],
    ]
    .concat();
    chunk(b"IHDR", &head);
    chunk(
        b"IDAT",
        &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6),
    );
    chunk(b"IEND", &[]);
    std::fs::write(path, file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A noise in [-1, 1] per cell (the surface model's crowns are rough).
    fn noise(c: usize) -> f32 {
        crate::gardens::roll(c as u64, 7) as f32 * 2.0 - 1.0
    }

    /// A small surface over flat ground: three trees (rough domes), a flat roof the map
    /// lacks, a hedge 40 m long, three rows of solar tables. The trees are found where
    /// they stand with their heights and widths, the roof and the rows are left out, the
    /// hedge is one line; the cached file keeps it.
    #[test]
    fn crowns_and_a_hedge_are_found_and_a_flat_roof_left_out() {
        let side = 250;
        let mut heights = vec![0.0f32; side * side];
        let trees = [
            ((20.0, 20.0), 12.0f32),
            ((40.0, 22.0), 8.0),
            ((70.0, 70.0), 15.0),
        ];
        let radius = 4.0;
        for (c, h) in heights.iter_mut().enumerate() {
            let p = (
                (c % side) as f64 * CELL + 0.2,
                (c / side) as f64 * CELL + 0.2,
            );
            for &(at, top) in &trees {
                let r = distance(p, at) / radius;
                if r < 1.0 {
                    // (An ellipsoid's cap, as a broadleaf's crown.)
                    *h = h.max(top * (1.0 - r * r).sqrt() as f32 + 0.25 * noise(c));
                }
            }
            // The roof: 10 × 8 m, 4 m high.
            if (60.0..70.0).contains(&p.0) && (10.0..18.0).contains(&p.1) {
                *h = 4.0 + 0.005 * noise(c);
            }
            // The hedge: along z = 50 from x = 10 to 50, 2.5 m wide, 2 m high.
            if (10.0..50.0).contains(&p.0) && (p.1 - 50.0).abs() < 1.25 {
                *h = 2.0 + 0.3 * noise(c);
            }
            // Three rows of solar tables (or poly tunnels) 6 m apart.
            let row = [82.0, 88.0, 94.0].iter().any(|z| (p.1 - z).abs() < 1.0);
            if (10.0..60.0).contains(&p.0) && row {
                *h = 2.5 + 0.3 * noise(c);
            }
        }
        let chm = Chm { side, heights };
        let canopy = boil(&chm);
        println!("{canopy:?}");
        assert!(canopy.planes >= 1);
        // No crown on the roof.
        for c in &canopy.crowns {
            assert!(
                !((59.0..71.0).contains(&c.at.0) && (9.0..19.0).contains(&c.at.1)),
                "{c:?}"
            );
        }
        for &(at, top) in &trees {
            let found: Vec<&Crown> = (canopy.crowns.iter())
                .filter(|c| distance(c.at, at) < radius)
                .collect();
            assert_eq!(found.len(), 1, "{at:?}: {found:?}");
            let c = found[0];
            assert!(distance(c.at, at) < 0.8, "{c:?}");
            assert!((c.height - top).abs() < 0.5, "{c:?}");
            // (The crown reaches down to `FLOOR` of its top: r = R √(1 - FLOOR²).)
            assert!((3.3..4.1).contains(&c.radius), "{c:?}");
            assert!(c.drop < 1.0, "a dome: {c:?}");
        }
        assert_eq!((canopy.hedges.len(), canopy.rows), (1, 3));
        assert!(canopy.crowns.iter().all(|c| c.at.1 < 78.0), "{canopy:?}");
        let hedge = &canopy.hedges[0];
        let length: f64 = hedge.points.windows(2).map(|w| distance(w[0], w[1])).sum();
        assert!(length > 34.0, "{hedge:?}");
        assert!(
            hedge.points.iter().all(|p| (p.1 - 50.0).abs() < 0.8),
            "{hedge:?}"
        );
        assert!((1.8..2.5).contains(&hedge.height), "{hedge:?}");
        assert!((1.5..4.0).contains(&hedge.width), "{hedge:?}");
        // As cached (to the decimetre and centimetre).
        let back = decode(&encode(&canopy, 42), 42).unwrap();
        assert_eq!(back.crowns.len(), canopy.crowns.len());
        assert!(
            back.crowns.iter().zip(&canopy.crowns).all(|(a, b)| {
                distance(a.at, b.at) < 0.08 && (a.height - b.height).abs() < 0.006
            })
        );
        assert_eq!(back.hedges.len(), 1);
        assert!(decode(&encode(&canopy, 42), 43).is_none());
    }
}
