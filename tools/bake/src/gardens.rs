//! Front gardens: the front part of a house's plot (`plots.rs`), between the house's
//! side facing the road and the road (or its sidewalk): a lawn with a bush or two (its
//! trees are the survey's, `country.rs`), edged along the road by a low fence, wall or hedge
//! `OFF_EDGE` off a sidewalk's edge or `OFF_ROAD` off a road's (a verge), from one side
//! of the plot to the other, with a gap at the drive and a gate before the door, from
//! which a paved path leads to the door. The rest of the plot is lawn too. Where the
//! aerial photo shows the front (`Map::ground`) it decides: no lawn and no bush where it
//! shows hard ground (`plots::hard`), and the fence stands only along stretches seen as
//! lawn behind it (`along_lawn`; a front unseen throughout keeps the rule). Farms get a
//! gravel yard in front and no fence instead. None for a building tagged `garden=no`,
//! and no fence where the map has a barrier already. Everything is hashed from the
//! houses' ids, so every bake makes the same gardens.

use std::collections::HashMap;

use crate::Point;
use crate::fences::Fence;
use crate::plots::{
    CORNER_ROOM, DEEPEST, Drive, DriveIndex, Frame, GATE, Map, OFF_ROAD, Plots, ROOM, SHALLOWEST,
    STEP, Span, front_style, hard, thickness,
};

/// No fence where a mapped barrier is this near (m).
const MAPPED_REACH: f64 = 3.0;
/// A piece of fence has this many points at least (`STEP` apart: 3 m), no stubs.
const FEWEST: usize = 7;
const CELL: f64 = 8.0;

/// A bush or tree the bake places (in a garden, a cemetery, or the survey's:
/// `country.rs`).
pub struct Plant {
    pub at: Point,
    pub kind: PlantKind,
    /// Its height (m).
    pub size: f64,
    /// Its crown's radius (m; 0: its kind's at its height, as the game draws it).
    pub crown: f64,
}

/// What a plant is (the game's `PlantKind`; its byte in the map file).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlantKind {
    Bush = 0,
    /// A broadleaf.
    Broadleaf = 2,
    /// A fruit tree (in an orchard).
    Fruit = 3,
    /// A tree on a stream's bank (alder, willow).
    Bank = 4,
    /// A cemetery's thuja or cypress column.
    Column = 5,
    /// A conifer (spruce, pine).
    Conifer = 6,
}

/// What a house is for the gardens.
pub struct House<'a> {
    pub id: u64,
    pub outline: &'a [Point],
    pub kind: u8,
    /// When it was built, a home's (`format::looks`).
    pub age: u8,
    /// Not a piece of a split outline, nor tagged `garden=no`.
    pub may: bool,
    /// The way to the road (unit), if one is near.
    pub front: Option<Point>,
}

fn hash(n: u64) -> f64 {
    let mut h = n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^= h >> 31;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 29;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

pub fn roll(id: u64, salt: u64) -> f64 {
    hash(id ^ salt.wrapping_mul(0x632b_e59b_d9b4_e019))
}

/// An id to `roll` from for something with no id of its own (a road piece, a sidewalk):
/// its point `p`'s bits. Never an index into a list: one change to the list (a road split
/// in two pieces less) would roll everything after it anew, all over the map.
pub fn point_id(p: Point) -> u64 {
    p.0.to_bits() ^ p.1.to_bits().rotate_left(29)
}

pub fn add(a: Point, b: Point) -> Point {
    (a.0 + b.0, a.1 + b.1)
}

pub fn scale(a: Point, s: f64) -> Point {
    (a.0 * s, a.1 * s)
}

pub fn dot(a: Point, b: Point) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

pub fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dz * dz).max(1e-12);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dz) / len2).clamp(0.0, 1.0);
    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dz * t)
}

/// A rectangle fitted to an outline as the game does (`buildings::Footprint`): centre,
/// axis along its length, half length and half width.
pub fn fit(outline: &[Point]) -> (Point, Point, f64, f64) {
    let n = outline.len();
    let longest = (0..n)
        .map(|i| {
            (
                outline[(i + 1) % n].0 - outline[i].0,
                outline[(i + 1) % n].1 - outline[i].1,
            )
        })
        .max_by(|a, b| dot(*a, *a).total_cmp(&dot(*b, *b)))
        .unwrap_or((1.0, 0.0));
    let len = dot(longest, longest).sqrt().max(1e-9);
    let mut axis = (longest.0 / len, longest.1 / len);
    let extent = |dir: Point| {
        outline
            .iter()
            .map(|p| dot(*p, dir))
            .fold((f64::MAX, f64::MIN), |(lo, hi), d| (lo.min(d), hi.max(d)))
    };
    let perp = |a: Point| (-a.1, a.0);
    let ((a0, a1), (p0, p1)) = (extent(axis), extent(perp(axis)));
    let centre = add(
        scale(axis, (a0 + a1) / 2.0),
        scale(perp(axis), (p0 + p1) / 2.0),
    );
    let (mut hl, mut hw) = ((a1 - a0) / 2.0, (p1 - p0) / 2.0);
    if hw > hl {
        (hl, hw, axis) = (hw, hl, perp(axis));
    }
    (centre, axis, hl, hw)
}

/// Segments of lines in an 8 m grid.
pub struct Index(HashMap<(i64, i64), Vec<(usize, usize)>>);

impl Index {
    pub fn new<'a>(lines: impl Iterator<Item = (usize, &'a [Point], bool)>) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
        for (k, p, closed) in lines {
            let n = p.len();
            let segments = if closed { n } else { n.saturating_sub(1) };
            for i in 0..segments {
                let (a, b) = (p[i], p[(i + 1) % n]);
                for cx in cell(a.0.min(b.0) - 8.0)..=cell(a.0.max(b.0) + 8.0) {
                    for cz in cell(a.1.min(b.1) - 8.0)..=cell(a.1.max(b.1) + 8.0) {
                        cells.entry((cx, cz)).or_default().push((k, i));
                    }
                }
            }
        }
        Self(cells)
    }

    pub fn near(&self, p: Point) -> &[(usize, usize)] {
        self.0
            .get(&(cell(p.0), cell(p.1)))
            .map_or(&[], Vec::as_slice)
    }
}

fn cell(v: f64) -> i64 {
    (v / CELL).floor() as i64
}

/// The gardens: the front fences, plants, and the ground: (points, lawn or yard).
pub struct Gardens {
    pub fences: Vec<Fence>,
    pub plants: Vec<Plant>,
    pub lawn: Vec<Point>,
    pub yard: Vec<Point>,
    pub count: usize,
    /// Front fences the photo took away (the front seen paved or gravel), wholly and in
    /// part, and their metres.
    pub fronts_dropped: usize,
    pub fronts_cut: usize,
    pub front_metres_dropped: f64,
}

/// The gardens of `plots`.
pub fn gardens(map: &Map, plots: &Plots) -> Gardens {
    let mut made = Gardens {
        fences: Vec::new(),
        plants: Vec::new(),
        lawn: Vec::new(),
        yard: Vec::new(),
        count: 0,
        fronts_dropped: 0,
        fronts_cut: 0,
        front_metres_dropped: 0.0,
    };
    // Every drive and path.
    let all: Vec<Drive> = plots.drives.iter().chain(&plots.paths).copied().collect();
    let drives = DriveIndex::new(&all);
    for plot in &plots.plots {
        let h = plot.house;
        let house = &map.houses[h];
        let id = house.id;
        let frame = &plot.frame;
        let Span(hs0, hs1, hd0, _) = plot.house_span;
        // The ground: lawn over the plot (a farm's yard in front), on a 1 m lattice.
        let local: Vec<(f64, f64)> = plot.ring.iter().map(|&(p, _)| frame.local(p)).collect();
        let (s_lo, s_hi, d_lo, d_hi) = local.iter().fold(
            (f64::MAX, f64::MIN, f64::MAX, f64::MIN),
            |(a, b, c, d), &(s, t)| (a.min(s), b.max(s), c.min(t), d.max(t)),
        );
        // On a traced parcel with a barn the paved ground all round is the farm's yard.
        let barn = |k: u8| crate::houses::farm(k) || k == crate::houses::OUTLYING;
        let paved_yard = plot.yard.is_some()
            && (plot.farm || (plot.outbuildings.iter()).any(|&o| barn(map.houses[o].kind)));
        let mut d = d_lo.ceil();
        while d <= d_hi {
            let mut s = s_lo.ceil();
            while s <= s_hi {
                let p = frame.at(s, d);
                if plot.holds(p, 0.0) && map.road_at(p, 0.0, usize::MAX).is_none() {
                    let paved = (map.ground)(p).is_some_and(hard);
                    if !plot.farm && !(paved_yard && paved) {
                        // (Not where the photo shows hard ground: it stays as it is.)
                        if !paved {
                            made.lawn.push(p);
                        }
                    } else if d < hd0 || (paved_yard && paved) {
                        made.yard.push(p);
                    }
                }
                s += 1.0;
            }
            d += 1.0;
        }
        if plot.far || !house.may {
            continue;
        }
        let mid = (hs0 + hs1) / 2.0;
        let Some((e_mid, _)) = map.edge(frame, mid, hd0, DEEPEST + 2.0) else {
            continue;
        };
        let depth = hd0 - e_mid;
        if depth < SHALLOWEST && plot.farm {
            continue;
        }
        made.count += 1;
        let (kind, height) = front_style(id, house.age);
        let thick = thickness(kind);
        // Along the road's edge, from one side of the plot to the other.
        let fence_at = |s: f64| -> Option<(f64, usize)> {
            let (e, r) = map.edge(frame, s, hd0 + 1.0, DEEPEST + 3.0)?;
            (r == plot.road || map.roads[r].raised).then_some((e + map.off(r) + thick / 2.0, r))
        };
        // (A traced parcel's stands on the property line: `yards::borders`.)
        let mut run: Vec<Point> = Vec::new();
        let mut runs: Vec<Vec<Point>> = Vec::new();
        let mut s = if plot.yard.is_some() { f64::MAX } else { s_lo };
        while s <= s_hi + 1e-9 {
            let in_front = (hs0 - 0.3..=hs1 + 0.3).contains(&s);
            let keep = fence_at(s).filter(|&(fd, r)| {
                let at = frame.at(s, fd);
                let room = if in_front {
                    fd <= hd0 - 1.0
                } else {
                    fd <= hd0 + 1.0
                };
                room && plot.holds(at, -0.01)
                    && !plot.farm
                    && plot.gate.is_none_or(|gs| (s - gs).abs() >= GATE / 2.0)
                    && !drives.near(&all, at, ROOM + thick / 2.0)
                    && map.road_at(at, ROOM, r).is_none()
                    && !map.on_corner(at, CORNER_ROOM)
                    && map.house_at(at, ROOM, |_| false).is_none()
                    && !map.mapped(at, MAPPED_REACH)
            });
            match keep {
                Some((fd, _)) => run.push(frame.at(s, fd)),
                None if run.len() >= FEWEST => runs.push(std::mem::take(&mut run)),
                None => run.clear(),
            }
            s += STEP;
        }
        if run.len() >= FEWEST {
            runs.push(run);
        }
        // Only along what the photo shows as lawn by the road: none where the front is
        // paved or gravel (unseen points as the nearest seen; a front unseen throughout
        // as by rule).
        let before = runs.iter().map(Vec::len).sum::<usize>();
        let runs = along_lawn(map, frame, hd0, runs);
        let after = runs.iter().map(Vec::len).sum::<usize>();
        if after < before {
            made.front_metres_dropped += (before - after) as f64 * STEP;
            if after == 0 {
                made.fronts_dropped += 1;
            } else {
                made.fronts_cut += 1;
            }
        }
        for points in runs {
            made.fences.push(Fence {
                way: 0,
                home: None,
                kind,
                height,
                width: 0.0,
                points,
            });
        }
        // A bush or two, off the way to the door and the drive.
        if !plot.farm && depth >= SHALLOWEST {
            let half = (hs1 - hs0) / 2.0;
            let centre = plot.gate.unwrap_or(mid);
            let count = 1 + (roll(id, 3) * 2.0) as usize;
            for k in 0..count {
                let side = if k % 2 == 0 { -1.0 } else { 1.0 };
                let s = centre + side * (1.5 + roll(id, 10 + k as u64) * (half - 1.5).max(0.0));
                let t = 0.8 + roll(id, 20 + k as u64) * (depth - OFF_ROAD - 1.6).max(0.0);
                let at = frame.at(s, hd0 - t);
                let clear = map.road_at(at, 0.8, usize::MAX).is_none()
                    && map.house_at(at, 0.8, |_| false).is_none()
                    && !drives.near(&all, at, 1.2)
                    && !(map.ground)(at).is_some_and(hard)
                    && (plot.yard.is_none() || plot.holds(at, 0.5));
                if clear {
                    made.plants.push(Plant {
                        at,
                        kind: PlantKind::Bush,
                        size: 0.7 + 0.6 * roll(id, 41),
                        crown: 0.0,
                    });
                }
            }
        }
    }
    made
}

/// What the photo shows behind a front fence's point, towards the house (up to `hd0`,
/// its front): `Some(true)` hard ground, `Some(false)` lawn, `None` too little seen.
fn behind(map: &Map, frame: &Frame, hd0: f64, p: Point) -> Option<bool> {
    let (s, fd) = frame.local(p);
    let (mut hard_seen, mut told) = (0usize, 0usize);
    let mut d = fd + 0.5;
    while d <= (fd + 3.0).min(hd0 - 0.3) {
        for k in [-0.5, 0.0, 0.5] {
            if let Some(c) = (map.ground)(frame.at(s + k, d)) {
                told += 1;
                hard_seen += usize::from(hard(c));
            }
        }
        d += 0.5;
    }
    (told >= 4).then_some(hard_seen as f64 >= 0.6 * told as f64)
}

/// A front's fence runs, kept only where the photo shows lawn behind them (`behind`;
/// an unseen point as the nearest seen within 3 m of it along the run, else kept; a
/// front unseen throughout kept as it is), in runs of `FEWEST` points at least.
fn along_lawn(map: &Map, frame: &Frame, hd0: f64, runs: Vec<Vec<Point>>) -> Vec<Vec<Point>> {
    let labels: Vec<Vec<Option<bool>>> = (runs.iter())
        .map(|run| run.iter().map(|&p| behind(map, frame, hd0, p)).collect())
        .collect();
    if labels.iter().flatten().all(Option::is_none) {
        return runs;
    }
    let reach = (3.0 / STEP).round() as usize;
    let mut out = Vec::new();
    for (run, labels) in runs.into_iter().zip(labels) {
        let hard_at = |i: usize| -> bool {
            (0..=reach)
                .find_map(|k| {
                    let left = i.checked_sub(k).and_then(|j| labels[j]);
                    let right = labels.get(i + k).copied().flatten();
                    left.or(right)
                })
                .unwrap_or(false)
        };
        let mut piece = Vec::new();
        for (i, p) in run.into_iter().enumerate() {
            if hard_at(i) {
                if piece.len() >= FEWEST {
                    out.push(std::mem::take(&mut piece));
                }
                piece.clear();
            } else {
                piece.push(p);
            }
        }
        if piece.len() >= FEWEST {
            out.push(piece);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::class;
    use crate::plots::plots;
    use crate::roads::{Road, RoadKind};

    /// A road along x, a house 6 m off its edge with its front to it, a driveway beside:
    /// a fence 1.8 m off the road's edge with a gate at the door, a path from it to the
    /// door, a gap at the drive, a lawn and plants.
    #[test]
    fn a_house_by_the_road_gets_a_front_garden() {
        let way: Vec<(i64, Point)> = (0..=60).map(|i| (i as i64 + 1, (i as f64, 0.0))).collect();
        let mut road = Road::new(RoadKind::Asphalt, 6.0, false, &way);
        road.widths = vec![6.0; road.points.len()];
        let roads = [road];
        let outline = [(20.0, 9.0), (32.0, 9.0), (32.0, 18.0), (20.0, 18.0)];
        let houses = [House {
            id: 5,
            age: 0,
            outline: &outline,
            kind: 0,
            may: true,
            front: Some((0.0, -1.0)),
        }];
        let land = |_: Point| class::RESIDENTIAL;
        let map = Map::new(&houses, &roads, &[false], &[], &[], &land);
        let plots = plots(&map);
        assert_eq!(plots.drives.len(), 1);
        let drive = plots.drives[0];
        let g = gardens(&map, &plots);
        assert_eq!(g.count, 1);
        assert!(!g.fences.is_empty());
        for f in &g.fences {
            for p in &f.points {
                assert!((4.7..5.5).contains(&p.1), "fence at {p:?}");
                assert!((p.0 - 26.0).abs() > GATE / 2.0 - 0.3, "no gate at {p:?}");
                assert!(drive.distance(*p) > ROOM, "on the drive at {p:?}");
            }
        }
        assert_eq!(plots.gates.len(), 1);
        assert_eq!(plots.paths.len(), 1);
        let path = plots.paths[0];
        assert!((path.mouth.0 - 26.0).abs() < 0.01 && (path.end.1 - 9.0).abs() < 0.1);
        assert!(!g.lawn.is_empty() && !g.plants.is_empty());
    }
}
