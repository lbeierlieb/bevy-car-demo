//! Which chunks the bake bakes: the chunk list (`map/<name>.chunks`, written by the map
//! editor's chunk view; see "Chunks" in `src/editor/CLAUDE.md`), or a whole rectangle round
//! the centre for a map without one. The grid is fixed by the list's `origin` line (chunk
//! (0, 0)'s corner, metres from the frame's centre), so positions never move whichever
//! chunks are on the map. The bake works on the rectangle round the listed chunks and writes
//! only those; roads and fences are clipped at their outline (`exit`), the open country
//! keeps off it (`distance_out`).

use crate::{CELL, CHUNK_CELLS, Error, Point};

/// A chunk's side (m).
pub const SIDE: f64 = CELL * CHUNK_CELLS as f64;
/// How far `distance_out` looks, in chunks (farther reads as this many sides): the game's
/// `terrain::grid::LOOK`.
const LOOK: i64 = crate::format::LOOK as i64;

/// The chunks on the map: the grid's origin, the rectangle round them and which are in.
#[derive(Clone, Debug)]
pub struct Chunks {
    /// The corner of chunk (0, 0), in cells from the frame's centre.
    pub origin: (i64, i64),
    /// The rectangle: its first chunk on the grid, and chunks along x and z.
    pub first: (i64, i64),
    pub chunks_x: usize,
    pub chunks_z: usize,
    /// Per chunk of the rectangle (row-major, rows along z): on the map or not.
    on: Vec<bool>,
}

impl Chunks {
    /// A whole rectangle of chunks round the centre (a map without a list): the grid's
    /// origin at its corner.
    pub fn rectangle(chunks_x: usize, chunks_z: usize) -> Chunks {
        let half = |chunks: usize| -((chunks * CHUNK_CELLS) as i64) / 2;
        Chunks {
            origin: (half(chunks_x), half(chunks_z)),
            first: (0, 0),
            chunks_x,
            chunks_z,
            on: vec![true; chunks_x * chunks_z],
        }
    }

    /// The chunks of a list file's text: an `origin x z` line (metres, whole cells) and
    /// rectangles of chunk indices on that grid, `x0 z0 x1 z1` a line, inclusive; `#`
    /// comments.
    pub fn parse(text: &str) -> Result<Chunks, Error> {
        let (origin, rects) = parse_list(text)?;
        let origin = origin.ok_or("the chunk list has no `origin x z` line")?;
        Chunks::from_rects(origin, &rects)
    }

    /// The chunks in these rectangles on the grid with that origin (cells).
    pub fn from_rects(origin: (i64, i64), rects: &[[i64; 4]]) -> Result<Chunks, Error> {
        let mut lo = (i64::MAX, i64::MAX);
        let mut hi = (i64::MIN, i64::MIN);
        for &[x0, z0, x1, z1] in rects {
            lo = (lo.0.min(x0), lo.1.min(z0));
            hi = (hi.0.max(x1), hi.1.max(z1));
        }
        if rects.is_empty() {
            return Err("no chunks in the chunk list".into());
        }
        let (chunks_x, chunks_z) = ((hi.0 - lo.0 + 1) as usize, (hi.1 - lo.1 + 1) as usize);
        let mut chunks = Chunks {
            origin,
            first: lo,
            chunks_x,
            chunks_z,
            on: vec![false; chunks_x * chunks_z],
        };
        for &[x0, z0, x1, z1] in rects {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let i = chunks.index_of((x, z)).expect("in the rectangle");
                    chunks.on[i] = true;
                }
            }
        }
        Ok(chunks)
    }

    /// The rectangle's cells along x and z.
    pub fn cells(&self) -> (usize, usize) {
        (self.chunks_x * CHUNK_CELLS, self.chunks_z * CHUNK_CELLS)
    }

    /// The rectangle's lower corner (m from the centre).
    pub fn lo(&self) -> Point {
        (
            (self.origin.0 + self.first.0 * CHUNK_CELLS as i64) as f64 * CELL,
            (self.origin.1 + self.first.1 * CHUNK_CELLS as i64) as f64 * CELL,
        )
    }

    /// The rectangle's upper corner.
    #[cfg(test)]
    pub fn hi(&self) -> Point {
        let (lo, (cx, cz)) = (self.lo(), self.cells());
        (lo.0 + cx as f64 * CELL, lo.1 + cz as f64 * CELL)
    }

    /// The rectangle's index of a chunk on the grid, if it's in the rectangle.
    fn index_of(&self, (x, z): (i64, i64)) -> Option<usize> {
        let (i, j) = (x - self.first.0, z - self.first.1);
        (i >= 0 && j >= 0 && (i as usize) < self.chunks_x && (j as usize) < self.chunks_z)
            .then(|| j as usize * self.chunks_x + i as usize)
    }

    /// Whether chunk (x, z) of the grid is on the map.
    pub fn on(&self, c: (i64, i64)) -> bool {
        self.index_of(c).is_some_and(|i| self.on[i])
    }

    /// Whether chunk `index` of the rectangle is on the map.
    pub fn on_index(&self, index: usize) -> bool {
        self.on[index]
    }

    /// How many chunks are on the map.
    pub fn count(&self) -> usize {
        self.on.iter().filter(|o| **o).count()
    }

    /// The chunks on the map, on the grid.
    pub fn iter(&self) -> impl Iterator<Item = (i64, i64)> + '_ {
        (0..self.on.len())
            .filter(|&i| self.on[i])
            .map(|i| self.grid_chunk(i))
    }

    /// The grid's chunk of the rectangle's chunk `index`.
    pub fn grid_chunk(&self, index: usize) -> (i64, i64) {
        (
            self.first.0 + (index % self.chunks_x) as i64,
            self.first.1 + (index / self.chunks_x) as i64,
        )
    }

    /// The grid's chunk a point is in.
    pub fn chunk_at(&self, (x, z): Point) -> (i64, i64) {
        let o = (self.origin.0 as f64 * CELL, self.origin.1 as f64 * CELL);
        (
            ((x - o.0) / SIDE).floor() as i64,
            ((z - o.1) / SIDE).floor() as i64,
        )
    }

    /// A grid chunk's corners (m).
    pub fn square(&self, (x, z): (i64, i64)) -> (Point, Point) {
        let lo = (
            (self.origin.0 + x * CHUNK_CELLS as i64) as f64 * CELL,
            (self.origin.1 + z * CHUNK_CELLS as i64) as f64 * CELL,
        );
        (lo, (lo.0 + SIDE, lo.1 + SIDE))
    }

    /// Whether a point is on the map (in a chunk on it).
    pub fn has(&self, p: Point) -> bool {
        self.on(self.chunk_at(p))
    }

    /// Whether the rectangle's chunk (cx, cz) is on the map, also for indices past its
    /// sides (out).
    pub fn on_cell_chunk(&self, cx: i64, cz: i64) -> bool {
        self.on((self.first.0 + cx, self.first.1 + cz))
    }

    /// Whether a chunk of the grid is on the map or beside one on it (the ring the bake's
    /// work reaches into).
    pub fn near(&self, (x, z): (i64, i64)) -> bool {
        (-1..=1).any(|dz| (-1..=1).any(|dx| self.on((x + dx, z + dz))))
    }

    /// Whether a grid vertex (of the rectangle's cells) is on a chunk on the map: a corner
    /// of one, or in one.
    pub fn vertex_on(&self, i: usize, j: usize) -> bool {
        let touching = |v: usize| {
            let c = (v / CHUNK_CELLS) as i64;
            if v.is_multiple_of(CHUNK_CELLS) {
                [c - 1, c]
            } else {
                [c, c]
            }
        };
        let (xs, zs) = (touching(i), touching(j));
        zs.iter()
            .any(|&cz| xs.iter().any(|&cx| self.on_cell_chunk(cx, cz)))
    }

    /// How far `p` is from the nearest chunk that's out (m; 0 in one), up to `LOOK` chunks
    /// (farther reads as that): the game's `terrain::grid::distance_out`.
    pub fn distance_out(&self, p: Point) -> f64 {
        let at = self.chunk_at(p);
        if !self.on(at) {
            return 0.0;
        }
        let mut nearest = LOOK as f64 * SIDE;
        for dz in -LOOK..=LOOK {
            for dx in -LOOK..=LOOK {
                let c = (at.0 + dx, at.1 + dz);
                if !self.on(c) {
                    nearest = nearest.min(to_square(self.square(c), p));
                }
            }
        }
        nearest
    }

    /// The nearest point to `p` on the map's chunks grown by `margin` (under a chunk): `p`
    /// itself on them, and as it is where no chunk on the map is within a chunk of it. On
    /// a plain rectangle: `p` clamped to it grown by `margin`.
    pub fn clamp_onto(&self, p: Point, margin: f64) -> Point {
        let at = self.chunk_at(p);
        if self.on(at) {
            return p;
        }
        let mut best: Option<(f64, Point)> = None;
        for dz in -1..=1 {
            for dx in -1..=1 {
                let c = (at.0 + dx, at.1 + dz);
                if !self.on(c) {
                    continue;
                }
                let (lo, hi) = self.square(c);
                let q = (
                    p.0.clamp(lo.0 - margin, hi.0 + margin),
                    p.1.clamp(lo.1 - margin, hi.1 + margin),
                );
                let d = (q.0 - p.0).hypot(q.1 - p.1);
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, q));
                }
            }
        }
        best.map_or(p, |(_, q)| q)
    }

    /// Whether `p` is more than `margin` in from the map's edge (`margin` under `LOOK`
    /// chunks).
    pub fn inside(&self, p: Point, margin: f64) -> bool {
        self.distance_out(p) > margin
    }

    /// Where the segment from `a` (inside: more than `margin` in from the edge) towards `b`
    /// first comes within `margin` of a chunk that's out: exact, the nearest entry into
    /// any out chunk's square grown by `margin` with rounded corners (on a plain rectangle,
    /// where it crosses the side `margin` in). `b` if it never does.
    pub fn exit(&self, a: Point, b: Point, margin: f64) -> Point {
        let lo = self.chunk_at((a.0.min(b.0) - margin, a.1.min(b.1) - margin));
        let hi = self.chunk_at((a.0.max(b.0) + margin, a.1.max(b.1) + margin));
        let mut t = f64::INFINITY;
        for cz in lo.1..=hi.1 {
            for cx in lo.0..=hi.0 {
                if !self.on((cx, cz)) {
                    t = t.min(entry(self.square((cx, cz)), margin, a, b));
                }
            }
        }
        if t.is_finite() {
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        } else {
            b
        }
    }

    /// The chunks on the map that aren't in `done`, in boxes of the grid (`[x0, z0, x1,
    /// z1]`, inclusive) to fetch each at once: per connected group its bounding box, halved
    /// along its longer side while under half of it is wanted and it's more than 64 chunks.
    pub fn boxes(&self, done: impl Fn((i64, i64)) -> bool) -> Vec<[i64; 4]> {
        let wanted: Vec<(i64, i64)> = self.iter().filter(|&c| !done(c)).collect();
        let set: std::collections::BTreeSet<(i64, i64)> = wanted.iter().copied().collect();
        // Connected groups (sides only).
        let mut seen = std::collections::BTreeSet::new();
        let mut groups = Vec::new();
        for &start in &wanted {
            if !seen.insert(start) {
                continue;
            }
            let mut members = vec![start];
            let mut k = 0;
            while k < members.len() {
                let (x, z) = members[k];
                k += 1;
                for c in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                    if set.contains(&c) && seen.insert(c) {
                        members.push(c);
                    }
                }
            }
            groups.push(members);
        }
        let mut boxes = Vec::new();
        while let Some(group) = groups.pop() {
            let (mut lo, mut hi) = ((i64::MAX, i64::MAX), (i64::MIN, i64::MIN));
            for &(x, z) in &group {
                lo = (lo.0.min(x), lo.1.min(z));
                hi = (hi.0.max(x), hi.1.max(z));
            }
            let (w, h) = (hi.0 - lo.0 + 1, hi.1 - lo.1 + 1);
            if (group.len() as i64) * 2 >= w * h || w * h <= 64 {
                boxes.push([lo.0, lo.1, hi.0, hi.1]);
                continue;
            }
            let (low, high): (Vec<_>, Vec<_>) = if w >= h {
                group.into_iter().partition(|c| c.0 < lo.0 + w / 2)
            } else {
                group.into_iter().partition(|c| c.1 < lo.1 + h / 2)
            };
            groups.extend([low, high].into_iter().filter(|g| !g.is_empty()));
        }
        boxes.sort();
        boxes
    }
}

/// A list file's `origin` (cells, if given) and rectangles.
pub fn parse_list(text: &str) -> Result<(Option<(i64, i64)>, Vec<[i64; 4]>), Error> {
    let mut origin = None;
    let mut rects = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let wrong = || format!("chunk list line {}: not `x0 z0 x1 z1`: {line}", n + 1);
        if let Some(rest) = line.strip_prefix("origin") {
            let metres: Vec<f64> = (rest.split_whitespace().map(str::parse))
                .collect::<Result<_, _>>()
                .map_err(|_| wrong())?;
            let [x, z] = metres[..] else {
                return Err(wrong().into());
            };
            let cells = |m: f64| {
                let c = m / CELL;
                (c.fract() == 0.0)
                    .then_some(c as i64)
                    .ok_or_else(|| format!("chunk list origin {m} isn't whole cells"))
            };
            origin = Some((cells(x)?, cells(z)?));
            continue;
        }
        let numbers: Vec<i64> = (line.split_whitespace().map(str::parse))
            .collect::<Result<_, _>>()
            .map_err(|_| wrong())?;
        let [x0, z0, x1, z1] = numbers[..] else {
            return Err(wrong().into());
        };
        if x1 < x0 || z1 < z0 {
            return Err(wrong().into());
        }
        rects.push([x0, z0, x1, z1]);
    }
    Ok((origin, rects))
}

/// The distance from `p` to a square (0 inside).
fn to_square((lo, hi): (Point, Point), p: Point) -> f64 {
    let dx = (lo.0 - p.0).max(p.0 - hi.0).max(0.0);
    let dz = (lo.1 - p.1).max(p.1 - hi.1).max(0.0);
    dx.hypot(dz)
}

/// Where the segment from `a` (outside) to `b` first enters the square grown by `margin`
/// with rounded corners (0..=1), if it does.
fn entry((lo, hi): (Point, Point), margin: f64, a: Point, b: Point) -> f64 {
    let d = (b.0 - a.0, b.1 - a.1);
    // The grown box's slabs: the entry and exit along each axis.
    let slab = |from: f64, step: f64, lo: f64, hi: f64| -> (f64, f64) {
        if step == 0.0 {
            if from >= lo && from <= hi {
                (f64::NEG_INFINITY, f64::INFINITY)
            } else {
                (f64::INFINITY, f64::NEG_INFINITY)
            }
        } else {
            let (t0, t1) = ((lo - from) / step, (hi - from) / step);
            (t0.min(t1), t0.max(t1))
        }
    };
    let (x_in, x_out) = slab(a.0, d.0, lo.0 - margin, hi.0 + margin);
    let (z_in, z_out) = slab(a.1, d.1, lo.1 - margin, hi.1 + margin);
    let (t_in, t_out) = (x_in.max(z_in), x_out.min(z_out));
    if t_in > t_out || t_out < 0.0 || t_in > 1.0 {
        return f64::INFINITY;
    }
    let mut best = f64::INFINITY;
    let at = |t: f64| (a.0 + d.0 * t, a.1 + d.1 * t);
    // Entering through a side's straight part.
    let q = at(t_in);
    if (0.0..=1.0).contains(&t_in) && ((q.0 >= lo.0 && q.0 <= hi.0) || (q.1 >= lo.1 && q.1 <= hi.1))
    {
        best = t_in;
    }
    // Or round a corner.
    for (cx, cz) in [(lo.0, lo.1), (hi.0, lo.1), (lo.0, hi.1), (hi.0, hi.1)] {
        let (fx, fz) = (a.0 - cx, a.1 - cz);
        let qa = d.0 * d.0 + d.1 * d.1;
        let qb = 2.0 * (fx * d.0 + fz * d.1);
        let qc = fx * fx + fz * fz - margin * margin;
        let disc = qb * qb - 4.0 * qa * qc;
        if qa == 0.0 || disc < 0.0 {
            continue;
        }
        let t = (-qb - disc.sqrt()) / (2.0 * qa);
        let p = at(t);
        let in_corner = (p.0 < lo.0 || p.0 > hi.0) && (p.1 < lo.1 || p.1 > hi.1);
        if (0.0..=1.0).contains(&t) && in_corner {
            best = best.min(t);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An L: 3 × 1 chunks along x and 1 × 2 down from its left end, origin at (0, 0).
    fn l() -> Chunks {
        Chunks::from_rects((0, 0), &[[0, 0, 2, 0], [0, 1, 0, 2]]).unwrap()
    }

    #[test]
    fn a_list_reads_its_origin_and_rectangles_and_writes_them_back() {
        let text = "# c\norigin -4800 -4224\n0 0 2 0\n0 1 0 2 # d\n";
        let (origin, rects) = parse_list(text).unwrap();
        assert_eq!(origin, Some((-2400, -2112)));
        assert_eq!(rects, vec![[0, 0, 2, 0], [0, 1, 0, 2]]);
        let chunks = Chunks::parse(text).unwrap();
        assert_eq!(
            (chunks.chunks_x, chunks.chunks_z, chunks.count()),
            (3, 3, 5)
        );
        assert_eq!(chunks.lo(), (-4800.0, -4224.0));
        assert!(Chunks::parse("0 0 1 1\n").is_err(), "no origin");
        assert!(parse_list("origin 1 0\n").is_err(), "not whole cells");
    }

    /// Today's rectangle: the grid's origin at its corner, every chunk on.
    #[test]
    fn a_rectangle_is_centred() {
        let r = Chunks::rectangle(100, 88);
        assert_eq!((r.lo(), r.hi()), ((-4800.0, -4224.0), (4800.0, 4224.0)));
        assert!(r.has((4799.0, 0.0)) && !r.has((4801.0, 0.0)));
        assert_eq!(r.distance_out((4790.0, 0.0)), 10.0);
    }

    /// On an L the edge distance follows the outline, round the inner corner too, and a
    /// segment leaving it is cut where it comes within the margin.
    #[test]
    fn the_edge_follows_an_l() {
        let c = l();
        assert!(c.has((150.0, 50.0)) && !c.has((150.0, 150.0)));
        assert_eq!(c.distance_out((150.0, 90.0)), 6.0);
        let corner = c.distance_out((92.0, 92.0));
        assert!((corner - 4f64.hypot(4.0)).abs() < 1e-9, "{corner}");
        assert!(c.inside((150.0, 50.0), 4.0) && !c.inside((150.0, 94.0), 4.0));
        // Straight out of the arm along x: 4 m short of its side.
        let p = c.exit((150.0, 50.0), (150.0, 300.0), 4.0);
        assert!(
            (p.0 - 150.0).abs() < 1e-9 && (p.1 - 92.0).abs() < 1e-9,
            "{p:?}"
        );
        // Out past the end of the arm.
        let p = c.exit((250.0, 50.0), (400.0, 50.0), 4.0);
        assert!((p.0 - 284.0).abs() < 1e-9, "{p:?}");
        // Diagonally into the inner corner (96, 96): round it, 4 m off.
        let p = c.exit((50.0, 50.0), (150.0, 150.0), 4.0);
        let d = (p.0 - 96.0).hypot(p.1 - 96.0);
        assert!((d - 4.0).abs() < 1e-9, "{p:?}");
    }

    /// Groups far apart are fetched apart; a thin diagonal group is halved.
    #[test]
    fn new_chunks_are_fetched_in_boxes() {
        let c = Chunks::from_rects((0, 0), &[[0, 0, 9, 9], [20, 0, 21, 1]]).unwrap();
        assert_eq!(c.boxes(|_| false), vec![[0, 0, 9, 9], [20, 0, 21, 1]]);
        assert_eq!(c.boxes(|(x, _)| x < 10), vec![[20, 0, 21, 1]]);
        let rects: Vec<[i64; 4]> = (0..40).map(|i| [i, i, i + 1, i]).collect();
        let diagonal = Chunks::from_rects((0, 0), &rects).unwrap();
        let boxes = diagonal.boxes(|_| false);
        assert!(boxes.len() > 2);
        let area: i64 = boxes
            .iter()
            .map(|b| (b[2] - b[0] + 1) * (b[3] - b[1] + 1))
            .sum();
        assert!(area <= 2 * 80 + 64 * boxes.len() as i64);
    }
}
