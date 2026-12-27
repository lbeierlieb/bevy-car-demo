//! Sidewalks and cycle tracks: strips beside the roads tagged so (`sidewalk=*`,
//! `cycleway=track`), raised by a kerb, laid as roads of their own (`Road::raised`) after
//! the road heights are known. Each strip runs with its road on its left (the game's
//! `Road::kerbed` inner edge), so the game knows where the kerb is.

use std::collections::HashMap;

use crate::Point;
use crate::corners::Corner;
use crate::geometry::{add, distance, dot, inside, length, nearest_on, scale, sub, unit};
use crate::junctions::{Arm, Through};
use crate::roads::{Road, RoadKind};

/// A kerb's height above the road's edge (m)...
pub const KERB: f64 = 0.10;
/// ...and a lowered one's.
const LOWERED: f64 = 0.02;
/// A sidewalk's width unless tagged, and the least it narrows to beside a house (m).
const SIDEWALK: f64 = 1.5;
const NARROW: f64 = 0.8;
/// A cycle track's width (m).
const TRACK: f64 = 1.8;
/// Room kept off a house's wall (m).
const WALL_ROOM: f64 = 0.3;
/// A lowered kerb is flush this long, with a ramp of `RAMP` either side (m).
const FLUSH: f64 = 3.0;
const RAMP: f64 = 1.0;
/// Strips shorter than this are left out (m).
const SHORTEST: f64 = 3.0;
/// A strip's end this near a corner's arc end goes on round the corner (m).
const CORNER_REACH: f64 = 3.0;
/// ...if it runs along the curb there: the most of its direction pointing across it.
const ALONGSIDE: f64 = 0.5;
/// Spatial index cell (m).
const CELL: f64 = 8.0;

/// What a road has on one side: a sidewalk (its width) and a cycle track beyond it.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Side {
    pub sidewalk: Option<f64>,
    pub track: bool,
}

impl Side {
    fn any(&self) -> bool {
        self.sidewalk.is_some() || self.track
    }
}

/// The sides (left, right as the way runs) a road's tags give it.
pub fn sides(tags: &crate::Tags) -> [Side; 2] {
    let tag = |k: &str| tags.get(k).map(String::as_str);
    let width = tag("sidewalk:width")
        .and_then(|v| v.trim_end_matches('m').trim().parse::<f64>().ok())
        .filter(|w| (0.5..=6.0).contains(w))
        .unwrap_or(SIDEWALK);
    let mut walk = match tag("sidewalk") {
        Some("both" | "yes") => [true, true],
        Some("left") => [true, false],
        Some("right") => [false, true],
        _ => [false, false],
    };
    let yes = |v: Option<&str>| v.map(|v| v == "yes");
    for (k, side) in [
        ("sidewalk:both", None),
        ("sidewalk:left", Some(0)),
        ("sidewalk:right", Some(1)),
    ] {
        if let Some(on) = yes(tag(k)) {
            match side {
                None => walk = [on, on],
                Some(s) => walk[s] = on,
            }
        }
    }
    let is_track = |v: Option<&str>| v == Some("track");
    let mut track = [is_track(tag("cycleway")); 2];
    if tag("oneway") == Some("yes") && track[0] {
        // A oneway road's `cycleway=track` is on its right.
        track[0] = false;
    }
    if is_track(tag("cycleway:both")) {
        track = [true, true];
    }
    for (k, s) in [("cycleway:left", 0), ("cycleway:right", 1)] {
        if tag(k).is_some() {
            track[s] = is_track(tag(k));
        }
    }
    [0, 1].map(|s| Side {
        sidewalk: walk[s].then_some(width),
        track: track[s],
    })
}

/// A strip beside a road, with the road on its left.
pub struct Strip {
    pub kind: RoadKind,
    pub width: f64,
    /// Its inner edge is the road's kerb (else it lies beside another strip).
    pub kerbed: bool,
    pub points: Vec<Point>,
    pub heights: Vec<f64>,
}

/// Where a strip couldn't go on beside a house: the road's index, where.
pub struct Stopped {
    pub road: usize,
    pub at: Point,
}

/// Why a run of a strip ends.
#[derive(Clone, Copy, PartialEq, Debug)]
enum End {
    /// The road ends (or runs on into the next road's strip).
    Road,
    /// Another road or a corner crosses it: a lowered kerb, unless it goes on round the
    /// corner.
    Crossed,
    /// A house or a change of width.
    Other,
}

struct Run {
    kind: RoadKind,
    kerbed: bool,
    width: f64,
    points: Vec<Point>,
    heights: Vec<f64>,
    /// Per point: lowered where a path crosses.
    lowered: Vec<bool>,
    ends: [End; 2],
}

/// Segments of things in an 8 m grid: (item, segment start index).
struct Index {
    cells: HashMap<(i64, i64), Vec<(usize, usize)>>,
}

impl Index {
    fn new<'a>(lines: impl Iterator<Item = (usize, &'a [Point], f64, bool)>) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
        for (k, points, reach, closed) in lines {
            let n = points.len();
            let segments = if closed { n } else { n.saturating_sub(1) };
            for i in 0..segments {
                let (a, b) = (points[i], points[(i + 1) % n]);
                let (x0, x1) = (a.0.min(b.0) - reach, a.0.max(b.0) + reach);
                let (z0, z1) = (a.1.min(b.1) - reach, a.1.max(b.1) + reach);
                for cx in cell(x0)..=cell(x1) {
                    for cz in cell(z0)..=cell(z1) {
                        cells.entry((cx, cz)).or_default().push((k, i));
                    }
                }
            }
        }
        Self { cells }
    }

    fn near(&self, p: Point) -> &[(usize, usize)] {
        self.cells
            .get(&(cell(p.0), cell(p.1)))
            .map_or(&[], Vec::as_slice)
    }
}

fn cell(v: f64) -> i64 {
    (v / CELL).floor() as i64
}

/// Where the ray from `p` along `dir` (unit) first crosses segment `a`–`b`, if within
/// `most`.
fn ray_hit(p: Point, dir: Point, most: f64, a: Point, b: Point) -> Option<f64> {
    let s = (b.0 - a.0, b.1 - a.1);
    let det = dir.0 * s.1 - dir.1 * s.0;
    if det.abs() < 1e-12 {
        return None;
    }
    let q = (a.0 - p.0, a.1 - p.1);
    let t = (q.0 * s.1 - q.1 * s.0) / det;
    let u = (q.0 * dir.1 - q.1 * dir.0) / det;
    ((0.0..=most).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

/// The strips along every road with sides (`sides`, per road), cut where other roads
/// and corners cross them, narrowed and stopped beside houses (`outlines`), lowered where
/// they're crossed and where paths cross them; round the corners where both roads' strips
/// reach a corner's arc.
pub fn strips(
    roads: &[Road],
    sides: &[[Side; 2]],
    corners: &[Corner],
    outlines: &[&[Point]],
    through: &Through,
) -> (Vec<Strip>, Vec<Stopped>) {
    let for_cars = |r: &Road| r.drivable() && !r.path && !r.bridge;
    let road_index = Index::new(
        roads
            .iter()
            .enumerate()
            .filter(|(_, r)| r.drivable() && !r.bridge)
            .map(|(k, r)| (k, r.points.as_slice(), r.widest() / 2.0 + 4.0, false)),
    );
    let houses = Index::new(
        outlines
            .iter()
            .enumerate()
            .map(|(k, o)| (k, *o, SIDEWALK + TRACK + 1.0, true)),
    );
    let corner_outlines: Vec<Vec<Point>> = corners
        .iter()
        .map(|c| c.points.iter().map(|p| (p.0, p.1)).collect())
        .collect();
    let corner_index = Index::new(
        corner_outlines
            .iter()
            .enumerate()
            .map(|(k, o)| (k, o.as_slice(), 2.0, true)),
    );
    // Per road end, the other road it runs on into: their strips join on the mitre between
    // them, a side road there or not.
    let mut partner: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    let end = |arm: &Arm| match arm.at {
        0 => Some((arm.road, 0)),
        i if i + 1 == roads[arm.road].points.len() => Some((arm.road, 1)),
        _ => None,
    };
    for [a, b] in through.pairs.values() {
        if a.road == b.road || !for_cars(&roads[a.road]) || !for_cars(&roads[b.road]) {
            continue;
        }
        if let (Some(a), Some(b)) = (end(a), end(b)) {
            partner.insert(a, b);
            partner.insert(b, a);
        }
    }
    // The way across to the right (unit, as the game's `perp`) at point `i`.
    let right = |road: &Road, i: usize| -> Point {
        let (p, n) = (&road.points, road.points.len());
        let (a, b) = (p[i.saturating_sub(1)], p[(i + 1).min(n - 1)]);
        let (dx, dz) = (b.0 - a.0, b.1 - a.1);
        let length = dx.hypot(dz).max(1e-9);
        (-dz / length, dx / length)
    };
    // At a joined end, the mitre (and the stretch keeping the width).
    let across = |r: usize, i: usize| -> (Point, f64) {
        let road = &roads[r];
        let own = right(road, i);
        let end = match i {
            0 => Some(0),
            i if i == road.points.len() - 1 => Some(1),
            _ => None,
        };
        let Some(&(o, oe)) = end.and_then(|e| partner.get(&(r, e))) else {
            return (own, 1.0);
        };
        let other = &roads[o];
        let at = if oe == 0 { 0 } else { other.points.len() - 1 };
        let mut theirs = right(other, at);
        // Running the same way (one's last into the other's first), the right sides
        // match; else they're opposite.
        if (end == Some(1)) != (oe == 0) {
            theirs = (-theirs.0, -theirs.1);
        }
        let sum = (own.0 + theirs.0, own.1 + theirs.1);
        let length = sum.0.hypot(sum.1);
        if length < 1e-6 {
            return (own, 1.0);
        }
        let mitre = (sum.0 / length, sum.1 / length);
        let dot = (mitre.0 * own.0 + mitre.1 * own.1).max(0.7);
        (mitre, 1.0 / dot)
    };
    // Whether a car road other than `r` (and those it runs on into) covers `p` within
    // `half` of its width, or a corner does.
    let crossed = |r: usize, p: Point, half: f64| -> bool {
        let joined = |o: usize| {
            [(r, 0), (r, 1)]
                .iter()
                .any(|e| partner.get(e).is_some_and(|q| q.0 == o))
        };
        for &(o, i) in road_index.near(p) {
            let other = &roads[o];
            if o == r || !for_cars(other) || joined(o) {
                continue;
            }
            let (d, _) = nearest_on(p, other.points[i], other.points[i + 1]);
            if d < other.widths[i].max(other.widths[i + 1]) / 2.0 + half - 0.05 {
                return true;
            }
        }
        corner_index
            .near(p)
            .iter()
            .any(|&(c, _)| inside(&corner_outlines[c], p))
    };
    // Whether a path crosses `p` (the strip is lowered there).
    let path_at = |p: Point, half: f64| -> bool {
        road_index.near(p).iter().any(|&(o, i)| {
            let other = &roads[o];
            other.path
                && nearest_on(p, other.points[i], other.points[i + 1]).0
                    < other.widths[i] / 2.0 + half
        })
    };
    // Room from `p` along `dir` to the nearest wall, up to `most`.
    let room = |p: Point, dir: Point, most: f64| -> f64 {
        let mut best = most;
        for &(h, i) in houses.near(p) {
            let o = outlines[h];
            if inside(o, p) {
                return 0.0;
            }
            let (a, b) = (o[i], o[(i + 1) % o.len()]);
            if let Some(t) = ray_hit(p, dir, best, a, b) {
                best = t;
            }
        }
        best
    };

    let mut runs: Vec<Run> = Vec::new();
    let mut stopped = Vec::new();
    for (r, road) in roads.iter().enumerate() {
        if !for_cars(road) || road.points.len() < 2 {
            continue;
        }
        let n = road.points.len();
        for (s, side) in sides[r].iter().enumerate() {
            if !side.any() {
                continue;
            }
            // Left (s = 0) is the way's left: the strip runs against the way, so the road
            // is on its left too.
            let sign = if s == 0 { -1.0 } else { 1.0 };
            let layers: Vec<(RoadKind, f64)> = side
                .sidewalk
                .map(|w| (RoadKind::Slabs, w))
                .into_iter()
                .chain(side.track.then_some((RoadKind::Track, TRACK)))
                .collect();
            let mut inner_offset = vec![0.0; n];
            for (layer, &(kind, wanted)) in layers.iter().enumerate() {
                let kerbed = layer == 0;
                // Per point: the width it gets here (0: none), where, its height, lowered.
                let mut here: Vec<(f64, Point, f64, bool, End)> = Vec::with_capacity(n);
                for i in 0..n {
                    let (dir, stretch) = across(r, i);
                    let dir = (dir.0 * sign, dir.1 * sign);
                    let edge = road.widths[i] / 2.0 + inner_offset[i];
                    let inner = (
                        road.points[i].0 + dir.0 * edge * stretch,
                        road.points[i].1 + dir.1 * edge * stretch,
                    );
                    let free = room(inner, dir, wanted + WALL_ROOM) - WALL_ROOM;
                    let width = if free >= wanted - 1e-9 {
                        wanted
                    } else if kerbed && free >= NARROW {
                        NARROW
                    } else {
                        0.0
                    };
                    if width == 0.0 {
                        if kerbed && (i == 0 || here[i - 1].0 > 0.0) {
                            stopped.push(Stopped { road: r, at: inner });
                        }
                        here.push((0.0, inner, 0.0, false, End::Other));
                        continue;
                    }
                    let centre = (
                        inner.0 + dir.0 * width / 2.0 * stretch,
                        inner.1 + dir.1 * width / 2.0 * stretch,
                    );
                    if crossed(r, centre, width / 2.0) {
                        here.push((0.0, centre, 0.0, false, End::Crossed));
                        continue;
                    }
                    let edge_height = road.surface_at(i, sign * road.widths[i] / 2.0);
                    let lowered = kerbed && path_at(centre, width / 2.0);
                    here.push((width, centre, edge_height + KERB, lowered, End::Road));
                }
                for i in 0..n {
                    inner_offset[i] += if here[i].0 > 0.0 { here[i].0 } else { wanted };
                }
                // Runs of one width.
                let mut i = 0;
                while i < n {
                    if here[i].0 == 0.0 {
                        i += 1;
                        continue;
                    }
                    let start = i;
                    while i + 1 < n && here[i + 1].0 == here[start].0 {
                        i += 1;
                    }
                    let end_reason = |j: Option<usize>| match j {
                        None => End::Road,
                        Some(j) if here[j].0 > 0.0 => End::Other,
                        Some(j) => here[j].4,
                    };
                    let ends = [
                        end_reason(start.checked_sub(1)),
                        end_reason((i + 1 < n).then_some(i + 1)),
                    ];
                    let slice = &here[start..=i];
                    runs.push(Run {
                        kind,
                        kerbed,
                        width: here[start].0,
                        points: slice.iter().map(|h| h.1).collect(),
                        heights: slice.iter().map(|h| h.2).collect(),
                        lowered: slice.iter().map(|h| h.3).collect(),
                        ends,
                    });
                    let run = runs.last_mut().unwrap();
                    // Road on the strip's left: strips on the way's left run against it.
                    if s == 0 {
                        run.points.reverse();
                        run.heights.reverse();
                        run.lowered.reverse();
                        run.ends.reverse();
                    }
                    if !kerbed {
                        run.ends = [End::Other; 2];
                    }
                    i += 1;
                }
            }
        }
    }

    // Round the corners: an arc of sidewalk inside each corner's curb where strips run
    // up to both its ends; those strips run on to it and their ends stay up.
    let mut arcs = Vec::new();
    for corner in corners {
        let arc = &corner.arc;
        // The strip along the arc's road there: running the way the arc sets out, its end
        // the nearest to where the arc's sidewalk starts.
        let near_end = |p: Point, but: Option<(usize, usize)>| -> Option<(usize, usize)> {
            let inwards = unit(sub(arc.centre, p));
            let mut best: Option<(f64, (usize, usize))> = None;
            for (k, run) in runs.iter().enumerate() {
                let last = run.points.len() - 1;
                if !run.kerbed || run.kind != RoadKind::Slabs || last == 0 {
                    continue;
                }
                let start = add(p, scale(inwards, run.width / 2.0));
                for (e, i, back) in [(0, 0, 1), (1, last, last - 1)] {
                    if run.ends[e] != End::Crossed || but == Some((k, e)) {
                        continue;
                    }
                    let away = distance(run.points[i], start);
                    let along = unit(sub(run.points[i], run.points[back]));
                    if away < CORNER_REACH + run.width / 2.0
                        && dot(along, inwards).abs() < ALONGSIDE
                        && best.is_none_or(|b| away < b.0)
                    {
                        best = Some((away, (k, e)));
                    }
                }
            }
            best.map(|b| b.1)
        };
        let Some(a) = near_end(arc.from, None) else {
            continue;
        };
        let Some(b) = near_end(arc.to, Some(a)) else {
            continue;
        };
        let width = runs[a.0].width.min(runs[b.0].width);
        let radius = arc.radius - width / 2.0;
        if radius < width {
            continue;
        }
        let angle = |p: Point| (p.1 - arc.centre.1).atan2(p.0 - arc.centre.0);
        let start = angle(arc.from);
        let mut sweep = angle(arc.to) - start;
        while sweep > std::f64::consts::PI {
            sweep -= std::f64::consts::TAU;
        }
        while sweep < -std::f64::consts::PI {
            sweep += std::f64::consts::TAU;
        }
        let steps = ((sweep.abs() * radius).ceil() as usize).max(2);
        let mut points: Vec<Point> = (0..=steps)
            .map(|k| {
                let t = start + sweep * k as f64 / steps as f64;
                (
                    arc.centre.0 + radius * t.cos(),
                    arc.centre.1 + radius * t.sin(),
                )
            })
            .collect();
        // Heights: the corner's edge nearest each, plus the kerb.
        let mut heights: Vec<f64> = points
            .iter()
            .map(|&p| corner.nearest_edge(p).1 + KERB)
            .collect();
        // The road (outside the arc) on the strip's left: its right points to the centre.
        let (p0, p1) = (points[0], points[1]);
        let right = (-(p1.1 - p0.1), p1.0 - p0.0);
        let to_centre = (arc.centre.0 - p0.0, arc.centre.1 - p0.1);
        if right.0 * to_centre.0 + right.1 * to_centre.1 < 0.0 {
            points.reverse();
            heights.reverse();
        }
        for ((k, e), from) in [(a, arc.from), (b, arc.to)] {
            let run = &mut runs[k];
            run.ends[e] = End::Other;
            // Its middle beside the arc's end.
            let to_centre = unit(sub(arc.centre, from));
            let p = add(from, scale(to_centre, run.width / 2.0));
            // (Not past it: what lies beyond is the arc's.)
            let end = |n: usize| if e == 0 { (0, 1) } else { (n - 1, n - 2) };
            let (i, back) = end(run.points.len());
            let along = unit(sub(run.points[i], run.points[back]));
            while run.points.len() > 2 {
                let (i, _) = end(run.points.len());
                if dot(sub(run.points[i], p), along) < -0.05 {
                    break;
                }
                run.points.remove(i);
                run.heights.remove(i);
                run.lowered.remove(i);
            }
            let at = if e == 0 { 0 } else { run.points.len() };
            let last = run.points[at.saturating_sub(1)];
            if distance(last, p) > 0.1 {
                run.points.insert(at, p);
                run.heights.insert(at, corner.nearest_edge(from).1 + KERB);
                run.lowered.insert(at, false);
            }
        }
        arcs.push(Strip {
            kind: RoadKind::Slabs,
            width,
            kerbed: true,
            points,
            heights,
        });
    }

    let mut strips = Vec::new();
    for mut run in runs {
        let length: f64 = length(&run.points);
        if run.points.len() < 2 || length < SHORTEST {
            continue;
        }
        // Lowered: where paths cross, and at the ends where a road or corner cuts it.
        let n = run.points.len();
        let mut along = vec![0.0];
        for w in run.points.windows(2) {
            along.push(along[along.len() - 1] + distance(w[0], w[1]));
        }
        let mut flush: Vec<(f64, f64)> = Vec::new();
        if run.ends[0] == End::Crossed {
            flush.push((-1.0, FLUSH));
        }
        if run.ends[1] == End::Crossed {
            flush.push((length - FLUSH, length + 1.0));
        }
        let mut i = 0;
        while i < n {
            if run.lowered[i] {
                let start = i;
                while i + 1 < n && run.lowered[i + 1] {
                    i += 1;
                }
                let middle = (along[start] + along[i]) / 2.0;
                let half = ((along[i] - along[start]) / 2.0).max(FLUSH / 2.0);
                flush.push((middle - half, middle + half));
            }
            i += 1;
        }
        for (k, h) in run.heights.iter_mut().enumerate() {
            let s = along[k];
            let down = flush
                .iter()
                .map(|&(a, b)| {
                    let outside = (a - s).max(s - b).max(0.0);
                    (1.0 - outside / RAMP).clamp(0.0, 1.0)
                })
                .fold(0.0, f64::max);
            *h -= (KERB - LOWERED) * down;
        }
        strips.push(Strip {
            kind: run.kind,
            width: run.width,
            kerbed: run.kerbed,
            points: run.points,
            heights: run.heights,
        });
    }
    strips.extend(arcs);
    (strips, stopped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> crate::Tags {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn straight(from: i64, length: usize, width: f64, height: f64) -> Road {
        let way: Vec<(i64, Point)> = (0..=length)
            .map(|i| (from + i as i64, (i as f64, 0.0)))
            .collect();
        let mut road = Road::new(RoadKind::Asphalt, width, false, &way);
        road.heights = vec![height; road.points.len()];
        road.ends = [(width, 0.0); 2];
        road.widths = vec![width; road.points.len()];
        road
    }

    const WALK: Side = Side {
        sidewalk: Some(SIDEWALK),
        track: false,
    };

    #[test]
    fn sides_follow_the_tags() {
        let both = sides(&tags(&[("sidewalk", "both")]));
        assert_eq!(both[0].sidewalk, Some(SIDEWALK));
        assert_eq!(both[1].sidewalk, Some(SIDEWALK));
        let right = sides(&tags(&[("sidewalk", "right"), ("sidewalk:width", "2")]));
        assert_eq!(right[0].sidewalk, None);
        assert_eq!(right[1].sidewalk, Some(2.0));
        let separate = sides(&tags(&[("sidewalk", "separate")]));
        assert!(!separate[0].any() && !separate[1].any());
        let track = sides(&tags(&[
            ("cycleway:right", "track"),
            ("sidewalk:left", "yes"),
        ]));
        assert!(track[1].track && !track[0].track);
        assert_eq!(track[0].sidewalk, Some(SIDEWALK));
    }

    /// A straight road 6 m wide along x with sidewalks both sides, met by a side road at
    /// x = 50: the sidewalk on that side stops at it with lowered kerbs; all run with the
    /// road on their left.
    #[test]
    fn sidewalks_stop_at_side_roads_with_lowered_kerbs() {
        let main = straight(1, 100, 6.0, 10.0);
        let mut side_road = Road::new(
            RoadKind::Asphalt,
            5.0,
            false,
            &[(51, (50.0, 0.0)), (1000, (50.0, 40.0))],
        );
        side_road.heights = vec![10.0; side_road.points.len()];
        side_road.ends = [(5.0, 0.0); 2];
        side_road.widths = vec![5.0; side_road.points.len()];
        let roads = [main, side_road];
        let (strips, stopped) = strips(
            &roads,
            &[[WALK; 2], [Side::default(); 2]],
            &[],
            &[],
            &Through::default(),
        );
        assert!(stopped.is_empty());
        let right: Vec<&Strip> = strips.iter().filter(|s| s.points[0].1 > 0.0).collect();
        let left: Vec<&Strip> = strips.iter().filter(|s| s.points[0].1 < 0.0).collect();
        assert_eq!((right.len(), left.len()), (2, 1));
        let edge = 10.0 - 0.025 * 3.0;
        for s in &strips {
            assert!(s.kerbed && s.kind == RoadKind::Slabs);
            // The road on its left: its right (-dz, dx) points away from the road.
            let (a, b) = (s.points[0], s.points[1]);
            let r = (-(b.1 - a.1), b.0 - a.0);
            assert!(r.1 * a.1.signum() > 0.0);
            assert!((a.1.abs() - 3.75).abs() < 1e-6);
        }
        for s in &right {
            let by = |far: bool| {
                let key = |p: &Point| (p.0 - 50.0).abs();
                let pick = s.points.iter().zip(&s.heights);
                if far {
                    pick.max_by(|x, y| key(x.0).total_cmp(&key(y.0))).unwrap()
                } else {
                    pick.min_by(|x, y| key(x.0).total_cmp(&key(y.0))).unwrap()
                }
            };
            assert!((by(false).1 - (edge + LOWERED)).abs() < 1e-6);
            assert!((by(true).1 - (edge + KERB)).abs() < 1e-6);
        }
    }

    /// A house 1 m off the road's edge narrows the sidewalk; one on the edge stops it,
    /// and that's listed.
    #[test]
    fn sidewalks_narrow_and_stop_at_houses() {
        let road = straight(1, 60, 6.0, 0.0);
        let near: Vec<Point> = vec![(10.0, 4.2), (20.0, 4.2), (20.0, 12.0), (10.0, 12.0)];
        let on: Vec<Point> = vec![(40.0, 3.1), (50.0, 3.1), (50.0, 12.0), (40.0, 12.0)];
        let outlines: Vec<&[Point]> = vec![&near, &on];
        let (strips, stopped) = strips(
            &[road],
            &[[Side::default(), WALK]],
            &[],
            &outlines,
            &Through::default(),
        );
        assert_eq!(stopped.len(), 1);
        assert!((stopped[0].at.0 - 40.0).abs() < 1.5);
        assert!(strips.iter().any(|s| s.width == NARROW));
        let clear = |p: &Point| p.0 < 39.5 || p.0 > 50.5;
        assert!(strips.iter().all(|s| s.points.iter().all(clear)));
    }
}
