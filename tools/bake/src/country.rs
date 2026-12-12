//! The open country's trees and hedges, by rules: the map's tree rows, avenues, trees
//! along stream banks, orchards, hedges and lone trees on field edges, big trees alone in
//! meadows (each a function with its constants). Everything is hashed from OSM ids (or
//! the road's place in the list where it has none), so the same map bakes the same
//! plants.
//!
//! Every tree keeps out of the same places (`Country::why_not`): roads for cars by their
//! edge + `ROAD_EDGE`, paths, water, houses, fences, junctions of roads for cars
//! (`JUNCTION`), bridges and their ends, the race grids and checkpoints of the events'
//! file (`RACE`), forest and scrub (the game grows its own trees there), and the
//! villages' land (most rules: also anything built up, as the traffic network judges it).

use std::collections::{BTreeMap, HashMap};

use crate::Point;
use crate::fences::{Fence, FenceKind};
use crate::format::class::{FARMLAND, FOREST, MEADOW, SCRUB, WATER};
use crate::gardens::{Plant, PlantKind, point_id, roll};
use crate::roads::{Road, RoadKind};

/// Land use classes: farmland and meadow.
const FIELDS: std::ops::RangeInclusive<u8> = FARMLAND..=MEADOW;

/// Room kept beside a road for cars, from its edge (m): beyond the verge and the ditch.
pub const ROAD_EDGE: f64 = 2.5;
/// Beside a path (m).
const PATH_EDGE: f64 = 1.0;
/// Beside a waterway's water (m), whose edge is as far out as its bed reaches
/// (`water::reach`: a stream's 3.1 m from its middle, a river's 7.2 m).
const WATER_EDGE: f64 = 1.0;
/// Beside a bridge, from its edge, and around its ends (m).
const BRIDGE_EDGE: f64 = 6.0;
const BRIDGE_END: f64 = 15.0;
/// Around a junction of roads for cars (m): sight lines, and AI drivers running wide.
pub const JUNCTION: f64 = 30.0;
/// Around a race's grid spot or checkpoint (m): no tree in its run-off.
pub const RACE: f64 = 10.0;
/// Room from a house's walls (m), and from a fence or hedge (m).
const HOUSE: f64 = 3.0;
const FENCE: f64 = 1.5;
/// Built up (as the traffic network's rule): this many houses within this far (m).
const BUILT_RADIUS: f64 = 90.0;
const BUILT_HOUSES: usize = 8;

/// Stream banks: trees in runs this long (m), a run planted with this chance (the rest are
/// gaps), a tree this far apart along each bank (m), this far beyond the water's edge (m),
/// a bush instead of a tree with this chance; trees and bushes this tall (m).
const BANK_RUN: (f64, f64) = (50.0, 200.0);
const BANK_COVER: f64 = 0.6;
const BANK_STEP: (f64, f64) = (8.0, 14.0);
const BANK_OFF: (f64, f64) = (1.2, 3.0);
const BANK_BUSH: f64 = 0.2;
const BANK_TREE_SIZE: (f64, f64) = (6.0, 10.0);
const BANK_BUSH_SIZE: (f64, f64) = (1.5, 3.0);

/// Avenues: this share of the secondary, tertiary and unclassified roads' and paved
/// tracks' ways outside villages, trees on both sides of this share of them (else on
/// one), every 12-18 m (the same along a way), jittered along, this far beyond the
/// road's edge (m); broadleaf this tall along the bigger roads, fruit trees along the
/// small ones (m).
const AVENUE_SHARE: f64 = 0.3;
const AVENUE_BOTH: f64 = 0.7;
const AVENUE_STEP: (f64, f64) = (12.0, 18.0);
const AVENUE_JITTER: f64 = 1.5;
const AVENUE_OFF: (f64, f64) = (2.6, 3.5);
const AVENUE_BROADLEAF: (f64, f64) = (8.0, 12.0);
const AVENUE_FRUIT: (f64, f64) = (4.5, 6.0);

/// The map's tree rows (`natural=tree_row`): a broadleaf this far apart (m), jittered
/// along, this tall (m).
const ROW_STEP: f64 = 10.0;
const ROW_JITTER: f64 = 1.0;
const ROW_SIZE: (f64, f64) = (7.0, 11.0);

/// Orchards (`landuse=orchard`): fruit trees on a square grid this wide (m) along the
/// outline's longest edge, this far inside it at least (m), this share missing; this
/// tall (m).
const ORCHARD_GRID: f64 = 8.0;
const ORCHARD_INSIDE: f64 = 3.0;
const ORCHARD_MISSING: f64 = 0.05;
const ORCHARD_SIZE: (f64, f64) = (4.0, 5.5);

/// Field edges (the sides of a field's outline, split where it turns more than
/// `SIDE_TURN`, at least `SIDE_SHORTEST` long, with another field or a track beyond):
/// a hedge on this share of them, this high (m), this long (m; at most the side's
/// length), its points this far apart (m), kept this far from another hedge (m); on the
/// others a lone broadleaf about every `EDGE_TREE_EVERY` m, this tall (m), no other
/// within `EDGE_TREE_ROOM` (m). Points near a road are pushed into the field, at most
/// `PUSH` (m); where that isn't enough (a track crossing) there's a gap.
const SIDE_TURN: f64 = 25.0;
const SIDE_SHORTEST: f64 = 20.0;
const HEDGE_SHARE: f64 = 0.2;
const HEDGE_HEIGHT: (f64, f64) = (0.9, 2.0);
const HEDGE_LENGTH: (f64, f64) = (30.0, 150.0);
const HEDGE_STEP: f64 = 2.0;
/// As thick as the game draws a hedge (m).
const HEDGE_THICKNESS: f64 = 0.9;
const HEDGE_ROOM: f64 = 4.0;
const EDGE_TREE_EVERY: f64 = 100.0;
const EDGE_TREE_SIZE: (f64, f64) = (8.0, 13.0);
const EDGE_TREE_ROOM: f64 = 50.0;
const PUSH: f64 = 6.0;
/// Beyond a side, this far out, another field; or a track this near (m).
const BEYOND: f64 = 6.0;
const TRACK_NEAR: f64 = 8.0;

/// Field trees: one candidate per square this wide (m) in a meadow, kept if it's this far
/// inside its outline (m); this tall (m).
const FIELD_TREE_CELL: f64 = 200.0;
const FIELD_TREE_INSIDE: f64 = 15.0;
const FIELD_TREE_SIZE: (f64, f64) = (12.0, 15.0);

/// Trees keep this far from each other (m).
const SPACING: f64 = 3.0;

/// Why a place can't have a tree (for the counts and the conflicts file).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    Edge,
    Road,
    Water,
    Bridge,
    House,
    Fence,
    Junction,
    Race,
    Forest,
    Village,
    Crowded,
}

/// What a field is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Farmland,
    Meadow,
    Orchard,
}

impl FieldKind {
    pub fn of(tags: &crate::Tags) -> Option<Self> {
        let tag = |k: &str| tags.get(k).map(String::as_str);
        match (tag("landuse"), tag("natural")) {
            (Some("farmland"), _) => Some(Self::Farmland),
            (Some("orchard"), _) => Some(Self::Orchard),
            (Some("meadow" | "grass"), _) | (_, Some("grassland")) => Some(Self::Meadow),
            _ => None,
        }
    }
}

/// A field's outline (rings filled even-odd, as land use).
pub struct Field<'a> {
    pub id: i64,
    pub kind: FieldKind,
    pub rings: &'a [Vec<Point>],
}

/// What the rules see of the map.
pub struct Land<'a> {
    pub roads: &'a [Road],
    /// Per road, its OSM way (0: none, a sidewalk).
    pub ways: &'a [i64],
    pub houses: &'a [&'a [Point]],
    /// The plots' drives and paths (kept off as houses are, but no part of a village).
    pub drives: &'a [&'a [Point]],
    pub fences: &'a [Fence],
    /// The land use class at a point.
    pub class: &'a dyn Fn(Point) -> u8,
    /// Whether a lake (or its ring, where the game draws its water too) is at a point.
    pub lake: &'a dyn Fn(Point) -> bool,
    /// Whether a place is far enough in from the map's edge for a tree (`RIM` + 5 m).
    pub inside: &'a dyn Fn(Point) -> bool,
    /// The race grids' spots and checkpoints.
    pub races: &'a [Point],
    /// Plants already placed (the gardens').
    pub plants: &'a [Plant],
    /// The map's tree rows: way id, points.
    pub tree_rows: &'a [(i64, Vec<Point>)],
    pub fields: &'a [Field<'a>],
}

/// An avenue that lost most of its trees in the open country to keep-outs (for the
/// conflicts file): where (its middle), its way, how many trees it was to have, how many
/// of them in the open country (not in villages or forest), and why they weren't planted.
pub struct Loss {
    pub at: Point,
    pub way: i64,
    pub planned: usize,
    pub open: usize,
    pub why: BTreeMap<Why, usize>,
}

/// An avenue that was to have this many trees in the open country, and lost half or
/// more, is listed.
const LOSS_LEAST: usize = 8;

/// The plants placed, and per rule how many.
pub struct Placed {
    pub plants: Vec<Plant>,
    /// The field edges' hedges.
    pub hedges: Vec<Fence>,
    pub losses: Vec<Loss>,
    /// (rule, trees, bushes).
    pub counts: Vec<(&'static str, usize, usize)>,
    /// How many places each keep-out took.
    pub dropped: BTreeMap<Why, usize>,
}

const CELL: f64 = 16.0;

fn cell(v: f64) -> i64 {
    (v / CELL).floor() as i64
}

/// Things by 16 m cell, each in every cell its box comes within `reach` of.
struct Index<T>(HashMap<(i64, i64), Vec<T>>);

impl<T: Copy> Index<T> {
    fn new() -> Self {
        Self(HashMap::new())
    }

    fn add(&mut self, lo: Point, hi: Point, reach: f64, item: T) {
        for cx in cell(lo.0 - reach)..=cell(hi.0 + reach) {
            for cz in cell(lo.1 - reach)..=cell(hi.1 + reach) {
                self.0.entry((cx, cz)).or_default().push(item);
            }
        }
    }

    fn near(&self, p: Point) -> &[T] {
        self.0
            .get(&(cell(p.0), cell(p.1)))
            .map_or(&[], Vec::as_slice)
    }
}

pub fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dz * dz).max(1e-12);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dz) / len2).clamp(0.0, 1.0);
    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dz * t)
}

fn lerp((lo, hi): (f64, f64), t: f64) -> f64 {
    lo + (hi - lo) * t
}

/// A polyline walked by length: the point and its direction (unit) at `s` metres.
struct Walk<'a> {
    points: &'a [Point],
    along: Vec<f64>,
}

impl<'a> Walk<'a> {
    fn new(points: &'a [Point]) -> Self {
        let mut along = vec![0.0];
        for w in points.windows(2) {
            along.push(along.last().unwrap() + distance(w[0], w[1]));
        }
        Self { points, along }
    }

    fn length(&self) -> f64 {
        *self.along.last().unwrap()
    }

    /// The point at `s`, its direction, and the segment it's on.
    fn at(&self, s: f64) -> (Point, Point, usize) {
        let i = self
            .along
            .partition_point(|&a| a <= s)
            .clamp(1, self.points.len() - 1)
            - 1;
        let (a, b) = (self.points[i], self.points[i + 1]);
        let len = (self.along[i + 1] - self.along[i]).max(1e-9);
        let t = ((s - self.along[i]) / len).clamp(0.0, 1.0);
        let dir = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        ((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t), dir, i)
    }
}

/// Which keep-outs a rule obeys.
#[derive(Clone, Copy)]
struct Rule {
    /// Not on the villages' land (residential, paved, gardens) nor anywhere built up.
    outside_villages: bool,
}

const OPEN: Rule = Rule {
    outside_villages: true,
};
/// What the map says (tree rows) or the villages' edges have (orchards).
const ANYWHERE: Rule = Rule {
    outside_villages: false,
};

/// The map's keep-outs, and the plants placed so far.
struct Country<'a> {
    land: &'a Land<'a>,
    /// Road segments: (road, segment).
    roads: Index<(usize, usize)>,
    /// Bridge ends.
    bridge_ends: Vec<Point>,
    houses: Index<usize>,
    fences: Index<(usize, usize)>,
    junctions: Index<Point>,
    races: Index<Point>,
    /// The houses' centres, for the built-up rule.
    centres: Index<Point>,
    /// The plants placed (gardens' first), by cell.
    plants: Index<Point>,
    placed: Vec<Plant>,
    dropped: BTreeMap<Why, usize>,
    hedges: Vec<Fence>,
    losses: Vec<Loss>,
    /// The hedges' points, and the lone edge trees.
    hedge_points: Index<Point>,
    edge_trees: Index<Point>,
}

impl<'a> Country<'a> {
    fn new(land: &'a Land<'a>) -> Self {
        let bounds = |points: &[Point]| {
            points.iter().fold(
                ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
                |(lo, hi), p| {
                    (
                        (lo.0.min(p.0), lo.1.min(p.1)),
                        (hi.0.max(p.0), hi.1.max(p.1)),
                    )
                },
            )
        };
        let mut roads = Index::new();
        let mut bridge_ends = Vec::new();
        // Junctions: nodes of roads for cars with three ways out or more.
        let mut arms: BTreeMap<i64, (Point, usize)> = BTreeMap::new();
        for (r, road) in land.roads.iter().enumerate() {
            let n = road.points.len();
            for i in 0..n - 1 {
                let (lo, hi) = bounds(&road.points[i..=i + 1]);
                let reach = road.widths[i].max(road.widths[i + 1]) / 2.0 + BRIDGE_EDGE;
                roads.add(lo, hi, reach, (r, i));
            }
            if road.path || road.kind == RoadKind::Water {
                continue;
            }
            if road.bridge {
                bridge_ends.extend([road.points[0], road.points[n - 1]]);
            }
            for (i, node) in road.nodes.iter().enumerate() {
                if let Some(id) = node {
                    let entry = arms.entry(*id).or_insert((road.points[i], 0));
                    entry.1 += usize::from(i > 0) + usize::from(i + 1 < n);
                }
            }
        }
        let mut junctions = Index::new();
        for (p, count) in arms.into_values() {
            if count >= 3 {
                junctions.add(p, p, JUNCTION, p);
            }
        }
        let mut races = Index::new();
        for &p in land.races {
            races.add(p, p, RACE, p);
        }
        let mut houses = Index::new();
        let mut centres = Index::new();
        for (h, outline) in land.houses.iter().enumerate() {
            let (lo, hi) = bounds(outline);
            houses.add(lo, hi, HOUSE, h);
            let c = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
            centres.add(c, c, BUILT_RADIUS, c);
        }
        for (k, outline) in land.drives.iter().enumerate() {
            let (lo, hi) = bounds(outline);
            houses.add(lo, hi, HOUSE, land.houses.len() + k);
        }
        let mut fences = Index::new();
        for (f, fence) in land.fences.iter().enumerate() {
            for i in 0..fence.points.len().saturating_sub(1) {
                let (lo, hi) = bounds(&fence.points[i..=i + 1]);
                fences.add(lo, hi, FENCE, (f, i));
            }
        }
        let mut country = Self {
            land,
            roads,
            bridge_ends,
            houses,
            fences,
            junctions,
            races,
            centres,
            plants: Index::new(),
            placed: Vec::new(),
            dropped: BTreeMap::new(),
            hedges: Vec::new(),
            losses: Vec::new(),
            hedge_points: Index::new(),
            edge_trees: Index::new(),
        };
        for plant in land.plants {
            country.plants.add(plant.at, plant.at, SPACING, plant.at);
        }
        country
    }

    fn built_up(&self, p: Point) -> bool {
        // The centres are in every cell within `BUILT_RADIUS` of theirs.
        (self.centres.near(p).iter())
            .filter(|c| distance(**c, p) < BUILT_RADIUS)
            .count()
            >= BUILT_HOUSES
    }

    /// Why a tree can't stand at `p` under `rule`, if it can't.
    fn why_not(&self, p: Point, rule: Rule) -> Option<Why> {
        let land = self.land;
        if !(land.inside)(p) {
            return Some(Why::Edge);
        }
        if (land.lake)(p) {
            return Some(Why::Water);
        }
        match (land.class)(p) {
            WATER => return Some(Why::Water),
            FOREST | SCRUB => return Some(Why::Forest),
            c if rule.outside_villages && !FIELDS.contains(&c) && c != 0 => {
                return Some(Why::Village);
            }
            _ => {}
        }
        for &(r, i) in self.roads.near(p) {
            let road = &land.roads[r];
            let half = road.widths[i].max(road.widths[i + 1]) / 2.0;
            let d = to_segment(p, road.points[i], road.points[i + 1]) - half;
            let (room, why) = if road.kind == RoadKind::Water {
                (
                    WATER_EDGE + crate::water::reach(2.0 * half) - half,
                    Why::Water,
                )
            } else if road.path {
                (PATH_EDGE, Why::Road)
            } else if road.bridge {
                (BRIDGE_EDGE, Why::Bridge)
            } else {
                (ROAD_EDGE, Why::Road)
            };
            if d < room {
                return Some(why);
            }
        }
        if self
            .bridge_ends
            .iter()
            .any(|&e| distance(e, p) < BRIDGE_END)
        {
            return Some(Why::Bridge);
        }
        for &h in self.houses.near(p) {
            let o = land
                .houses
                .get(h)
                .copied()
                .unwrap_or_else(|| land.drives[h - land.houses.len()]);
            let near = (0..o.len()).any(|i| to_segment(p, o[i], o[(i + 1) % o.len()]) < HOUSE);
            if near || crate::terrain::inside(o, p) {
                return Some(Why::House);
            }
        }
        for &(f, i) in self.fences.near(p) {
            let points = &land.fences[f].points;
            if to_segment(p, points[i], points[i + 1]) < FENCE {
                return Some(Why::Fence);
            }
        }
        if self
            .junctions
            .near(p)
            .iter()
            .any(|&j| distance(j, p) < JUNCTION)
        {
            return Some(Why::Junction);
        }
        if self.races.near(p).iter().any(|&j| distance(j, p) < RACE) {
            return Some(Why::Race);
        }
        if rule.outside_villages && self.built_up(p) {
            return Some(Why::Village);
        }
        if self
            .plants
            .near(p)
            .iter()
            .any(|&q| distance(q, p) < SPACING)
        {
            return Some(Why::Crowded);
        }
        None
    }

    /// The road for cars (its kind and class) whose edge is within `room` of `p`, if any.
    fn road_near(&self, p: Point, room: f64) -> Option<&Road> {
        self.roads.near(p).iter().find_map(|&(r, i)| {
            let road = &self.land.roads[r];
            let half = road.widths[i].max(road.widths[i + 1]) / 2.0;
            let d = to_segment(p, road.points[i], road.points[i + 1]) - half;
            (!road.path && road.kind != RoadKind::Water && d < room).then_some(road)
        })
    }

    /// `p` moved along `inward` until it's `room` off every road's edge (at most `PUSH`).
    fn pushed(&self, p: Point, inward: Point, room: f64) -> Option<Point> {
        let mut t = 0.0;
        while t <= PUSH {
            let q = (p.0 + inward.0 * t, p.1 + inward.1 * t);
            if self.road_near(q, room).is_none() {
                return Some(q);
            }
            t += 0.5;
        }
        None
    }

    /// Plants a tree or bush at `p` if it may stand there; why not otherwise.
    fn plant(&mut self, p: Point, kind: PlantKind, size: f64, rule: Rule) -> Result<(), Why> {
        if let Some(why) = self.why_not(p, rule) {
            *self.dropped.entry(why).or_default() += 1;
            return Err(why);
        }
        self.plants.add(p, p, SPACING, p);
        self.placed.push(Plant { at: p, kind, size });
        Ok(())
    }

    /// The trees and bushes planted since `from`.
    fn counted(&self, from: usize) -> (usize, usize) {
        let new = &self.placed[from..];
        let bushes = new.iter().filter(|p| p.kind == PlantKind::Bush).count();
        (new.len() - bushes, bushes)
    }

    /// An id for road `r`: its way's, else one from its first point (`point_id`).
    fn way(&self, r: usize) -> u64 {
        match self.land.ways[r] {
            0 => point_id(self.land.roads[r].points[0]) | 1 << 61,
            id => id as u64,
        }
    }

    /// The map's tree rows: a broadleaf every 10 m.
    fn tree_rows(&mut self) {
        for (id, points) in self.land.tree_rows {
            if points.len() < 2 {
                continue;
            }
            let id = *id as u64;
            let walk = Walk::new(points);
            let mut s = ROW_STEP / 2.0;
            let mut k = 0;
            while s < walk.length() {
                let jitter = (2.0 * roll(id, k * 2) - 1.0) * ROW_JITTER;
                let (p, ..) = walk.at((s + jitter).clamp(0.0, walk.length()));
                let size = lerp(ROW_SIZE, roll(id, k * 2 + 1));
                let _ = self.plant(p, PlantKind::Broadleaf, size, ANYWHERE);
                s += ROW_STEP;
                k += 1;
            }
        }
    }

    /// Orchards: fruit trees on a grid along each one's longest edge.
    fn orchards(&mut self) {
        let land = self.land;
        for field in land.fields.iter().filter(|f| f.kind == FieldKind::Orchard) {
            let Some(outer) = field.rings.iter().max_by_key(|r| r.len()) else {
                continue;
            };
            let n = outer.len();
            if n < 3 {
                continue;
            }
            let longest = (0..n)
                .max_by(|&a, &b| {
                    let len = |i: usize| distance(outer[i], outer[(i + 1) % n]);
                    len(a).total_cmp(&len(b))
                })
                .unwrap();
            let (a, b) = (outer[longest], outer[(longest + 1) % n]);
            let len = distance(a, b).max(1e-9);
            let u = ((b.0 - a.0) / len, (b.1 - a.1) / len);
            let v = (-u.1, u.0);
            // The grid's extent along u and v.
            let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
            for p in field.rings.iter().flatten() {
                let d = (p.0 - a.0, p.1 - a.1);
                let (pu, pv) = (d.0 * u.0 + d.1 * u.1, d.0 * v.0 + d.1 * v.1);
                lo = (lo.0.min(pu), lo.1.min(pv));
                hi = (hi.0.max(pu), hi.1.max(pv));
            }
            let inside = |p: Point| {
                field
                    .rings
                    .iter()
                    .filter(|r| crate::terrain::inside(r, p))
                    .count()
                    % 2
                    == 1
            };
            let edge = |p: Point| {
                field
                    .rings
                    .iter()
                    .flat_map(|r| {
                        (0..r.len()).map(move |i| to_segment(p, r[i], r[(i + 1) % r.len()]))
                    })
                    .fold(f64::MAX, f64::min)
            };
            let id = field.id as u64;
            // Rows start ORCHARD_INSIDE off the longest edge, whichever side the orchard is.
            let first = |lo: f64| (lo / ORCHARD_GRID).floor() * ORCHARD_GRID;
            let mut gv = first(lo.1) + ORCHARD_INSIDE.rem_euclid(ORCHARD_GRID);
            let mut row = 0u64;
            while gv <= hi.1 {
                let mut gu = first(lo.0) + ORCHARD_INSIDE;
                let mut column = 0u64;
                while gu <= hi.0 {
                    let p = (a.0 + u.0 * gu + v.0 * gv, a.1 + u.1 * gu + v.1 * gv);
                    let salt = row << 24 | column;
                    if inside(p)
                        && edge(p) >= ORCHARD_INSIDE
                        && roll(id, salt * 2) >= ORCHARD_MISSING
                    {
                        let size = lerp(ORCHARD_SIZE, roll(id, salt * 2 + 1));
                        let _ = self.plant(p, PlantKind::Fruit, size, ANYWHERE);
                    }
                    gu += ORCHARD_GRID;
                    column += 1;
                }
                gv += ORCHARD_GRID;
                row += 1;
            }
        }
    }

    /// Field edges: hedges on some, a lone tree now and then on the others.
    fn field_edges(&mut self) {
        let land = self.land;
        for field in land.fields.iter() {
            if field.kind == FieldKind::Orchard {
                continue;
            }
            let inside = |p: Point| {
                (field.rings.iter())
                    .filter(|r| crate::terrain::inside(r, p))
                    .count()
                    % 2
                    == 1
            };
            for (k, ring) in field.rings.iter().enumerate() {
                let mut ring = ring.clone();
                if ring.len() > 1 && ring.first() == ring.last() {
                    ring.pop();
                }
                for (j, side) in sides(&ring).into_iter().enumerate() {
                    let id = (field.id as u64).wrapping_mul(31) ^ ((k as u64) << 40 | j as u64);
                    self.field_side(&side, id, &inside);
                }
            }
        }
    }

    /// One side of a field: a hedge or lone trees, if there's a field or a track beyond.
    fn field_side(&mut self, side: &[Point], id: u64, inside: &dyn Fn(Point) -> bool) {
        let walk = Walk::new(side);
        let length = walk.length();
        if length < SIDE_SHORTEST {
            return;
        }
        // Which way is into the field, and what's beyond, at a few places along.
        let (c, dir, _) = walk.at(length / 2.0);
        let normal = (-dir.1, dir.0);
        let probe = (c.0 + normal.0, c.1 + normal.1);
        let sign = if inside(probe) { 1.0 } else { -1.0 };
        let beyond_ok = (1..4)
            .filter(|&q| {
                let (p, dir, _) = walk.at(length * q as f64 / 4.0);
                let out = (dir.1 * sign, -dir.0 * sign);
                let far = (p.0 + out.0 * BEYOND, p.1 + out.1 * BEYOND);
                FIELDS.contains(&(self.land.class)(far))
                    || self
                        .road_near(p, TRACK_NEAR)
                        .is_some_and(|r| r.facts.class == 9)
            })
            .count()
            >= 2;
        if !beyond_ok {
            return;
        }
        let inward_at = |dir: Point| (-dir.1 * sign, dir.0 * sign);
        if roll(id, 1) < HEDGE_SHARE {
            let hedge = lerp(HEDGE_LENGTH, roll(id, 2)).min(length);
            let start = roll(id, 3) * (length - hedge);
            let height = lerp(HEDGE_HEIGHT, roll(id, 4));
            let half = HEDGE_THICKNESS / 2.0;
            let (mut run, mut runs) = (Vec::new(), Vec::new());
            let mut s = start;
            while s <= start + hedge {
                let (p, dir, _) = walk.at(s);
                let keep = self
                    .pushed(p, inward_at(dir), ROAD_EDGE + half)
                    .filter(|&q| self.why_not(q, OPEN).is_none())
                    .filter(|&q| {
                        (self.hedge_points.near(q).iter()).all(|&h| distance(h, q) >= HEDGE_ROOM)
                    });
                match keep {
                    Some(q) => run.push(q),
                    None if run.len() >= 3 => runs.push(std::mem::take(&mut run)),
                    None => run.clear(),
                }
                s += HEDGE_STEP;
            }
            if run.len() >= 3 {
                runs.push(run);
            }
            for points in runs {
                for &q in &points {
                    self.hedge_points.add(q, q, HEDGE_ROOM, q);
                }
                self.hedges.push(Fence {
                    way: 0,
                    kind: FenceKind::Hedge,
                    height,
                    points,
                });
            }
            return;
        }
        let mut s = roll(id, 5) * EDGE_TREE_EVERY;
        let mut k = 0;
        while s < length {
            let (p, dir, _) = walk.at(s);
            if let Some(q) = self.pushed(p, inward_at(dir), ROAD_EDGE)
                && (self.edge_trees.near(q).iter()).all(|&t| distance(t, q) >= EDGE_TREE_ROOM)
            {
                let size = lerp(EDGE_TREE_SIZE, roll(id, 6 + k));
                if self.plant(q, PlantKind::Broadleaf, size, OPEN).is_ok() {
                    self.edge_trees.add(q, q, EDGE_TREE_ROOM, q);
                }
            }
            s += EDGE_TREE_EVERY;
            k += 1;
        }
    }

    /// Field trees: now and then a big broadleaf alone in a meadow, well inside it.
    fn field_trees(&mut self) {
        let land = self.land;
        let square = |v: f64| (v / FIELD_TREE_CELL).floor() as i64;
        for field in land.fields.iter().filter(|f| f.kind == FieldKind::Meadow) {
            let all = field.rings.iter().flatten();
            let (lo, hi) = all.fold(
                ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
                |(lo, hi), p| {
                    (
                        (lo.0.min(p.0), lo.1.min(p.1)),
                        (hi.0.max(p.0), hi.1.max(p.1)),
                    )
                },
            );
            for sx in square(lo.0)..=square(hi.0) {
                for sz in square(lo.1)..=square(hi.1) {
                    // One candidate per square of the map, whichever meadow it falls in.
                    let id = (sx as u64).wrapping_mul(0x9e37_79b9) ^ (sz as u64) << 32;
                    let p = (
                        (sx as f64 + roll(id, 1)) * FIELD_TREE_CELL,
                        (sz as f64 + roll(id, 2)) * FIELD_TREE_CELL,
                    );
                    let inside = (field.rings.iter())
                        .filter(|r| crate::terrain::inside(r, p))
                        .count()
                        % 2
                        == 1;
                    let edge = (field.rings.iter())
                        .flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])))
                        .map(|(a, b)| to_segment(p, a, b))
                        .fold(f64::MAX, f64::min);
                    if inside && edge >= FIELD_TREE_INSIDE {
                        let size = lerp(FIELD_TREE_SIZE, roll(id, 3));
                        let _ = self.plant(p, PlantKind::Broadleaf, size, OPEN);
                    }
                }
            }
        }
    }

    /// Avenues: trees along some of the bigger roads outside villages, fruit trees along
    /// the small ones.
    fn avenues(&mut self) {
        let land = self.land;
        for (r, road) in land.roads.iter().enumerate() {
            if road.path || road.bridge || road.kind == RoadKind::Water {
                continue;
            }
            let fruit = match road.facts.class {
                3 | 4 => false,
                5 => true,
                9 if road.kind == RoadKind::Asphalt => true,
                _ => continue,
            };
            let way = self.way(r);
            if roll(way, 101) >= AVENUE_SHARE {
                continue;
            }
            let pick = roll(way, 102);
            let sides: &[f64] = if pick < AVENUE_BOTH {
                &[1.0, -1.0]
            } else if pick < (1.0 + AVENUE_BOTH) / 2.0 {
                &[1.0]
            } else {
                &[-1.0]
            };
            let step = lerp(AVENUE_STEP, roll(way, 103));
            let (kind, size) = if fruit {
                (PlantKind::Fruit, AVENUE_FRUIT)
            } else {
                (PlantKind::Broadleaf, AVENUE_BROADLEAF)
            };
            // Per piece of a way.
            let id = way ^ (road.points[0].0.to_bits() >> 8);
            let walk = Walk::new(&road.points);
            let mut loss = Loss {
                at: (0.0, 0.0),
                way: land.ways[r],
                planned: 0,
                open: 0,
                why: BTreeMap::new(),
            };
            for (side, &sign) in sides.iter().enumerate() {
                let mut s = step / 2.0;
                let mut k = (side as u64) << 32;
                while s < walk.length() {
                    let jitter = (2.0 * roll(id, k * 4) - 1.0) * AVENUE_JITTER;
                    let (c, dir, i) = walk.at((s + jitter).clamp(0.0, walk.length()));
                    let off = road.widths[i] / 2.0 + lerp(AVENUE_OFF, roll(id, k * 4 + 1));
                    let p = (c.0 - dir.1 * off * sign, c.1 + dir.0 * off * sign);
                    let size = lerp(size, roll(id, k * 4 + 2));
                    let planted = self.plant(p, kind, size, OPEN);
                    if let Err(why) = planted {
                        *loss.why.entry(why).or_default() += 1;
                    }
                    loss.planned += 1;
                    s += step;
                    k += 1;
                }
            }
            // Most of an avenue in the open country lost to keep-outs: say where and why.
            let meant = |why: &Why| matches!(why, Why::Village | Why::Forest | Why::Edge);
            let open = loss.planned
                - loss
                    .why
                    .iter()
                    .filter(|(w, _)| meant(w))
                    .map(|(_, n)| n)
                    .sum::<usize>();
            let lost: usize = loss
                .why
                .iter()
                .filter(|(w, _)| !meant(w))
                .map(|(_, n)| n)
                .sum();
            if open >= LOSS_LEAST && lost * 2 >= open {
                loss.at = walk.at(walk.length() / 2.0).0;
                loss.open = open;
                self.losses.push(loss);
            }
        }
    }

    /// Stream banks: along waterways, runs of trees (a few bushes) on both banks.
    fn banks(&mut self) {
        let land = self.land;
        for (r, road) in land.roads.iter().enumerate() {
            if road.kind != RoadKind::Water || road.bridge {
                continue;
            }
            // Per piece of a way (a way leaving the map and coming back is two).
            let id = self.way(r) ^ (road.points[0].0.to_bits() >> 8);
            let walk = Walk::new(&road.points);
            let (mut start, mut run) = (0.0, 0u64);
            while start < walk.length() {
                let length = lerp(BANK_RUN, roll(id, run * 4));
                let planted = roll(id, run * 4 + 1) < BANK_COVER;
                if planted {
                    for (side, sign) in [(0u64, 1.0), (1, -1.0)] {
                        let mut k = 0u64;
                        let salt = (run << 20) + (side << 16);
                        let mut s = start + lerp((0.0, BANK_STEP.0), roll(id, salt + 2));
                        while s < (start + length).min(walk.length()) {
                            let (c, dir, i) = walk.at(s);
                            let edge = crate::water::reach(road.widths[i]);
                            let off = edge + lerp(BANK_OFF, roll(id, salt + 3 + k * 8));
                            let p = (c.0 - dir.1 * off * sign, c.1 + dir.0 * off * sign);
                            let (kind, size) = if roll(id, salt + 4 + k * 8) < BANK_BUSH {
                                (PlantKind::Bush, BANK_BUSH_SIZE)
                            } else {
                                (PlantKind::Bank, BANK_TREE_SIZE)
                            };
                            let size = lerp(size, roll(id, salt + 5 + k * 8));
                            let _ = self.plant(p, kind, size, OPEN);
                            s += lerp(BANK_STEP, roll(id, salt + 6 + k * 8));
                            k += 1;
                        }
                    }
                }
                start += length;
                run += 1;
            }
        }
    }
}

/// The open country's plants, rule by rule.
pub fn plant(land: &Land) -> Placed {
    let mut country = Country::new(land);
    let mut counts = Vec::new();
    macro_rules! rule {
        ($name:expr, $run:ident) => {
            let from = country.placed.len();
            country.$run();
            let (trees, bushes) = country.counted(from);
            counts.push(($name, trees, bushes));
        };
    }
    rule!("tree rows", tree_rows);
    rule!("avenues", avenues);
    rule!("stream banks", banks);
    rule!("orchards", orchards);
    rule!("field edges", field_edges);
    rule!("field trees", field_trees);
    Placed {
        plants: country.placed,
        hedges: country.hedges,
        losses: country.losses,
        counts,
        dropped: country.dropped,
    }
}

/// A ring's sides: runs of its points (closing round) split where it turns more than
/// `SIDE_TURN`.
fn sides(ring: &[Point]) -> Vec<Vec<Point>> {
    let n = ring.len();
    if n < 3 {
        return Vec::new();
    }
    let heading = |i: usize| {
        let (a, b) = (ring[i % n], ring[(i + 1) % n]);
        (b.1 - a.1).atan2(b.0 - a.0)
    };
    let corner = |i: usize| {
        let turn = (heading(i) - heading(i + n - 1) + std::f64::consts::PI)
            .rem_euclid(std::f64::consts::TAU)
            - std::f64::consts::PI;
        turn.abs() > SIDE_TURN.to_radians()
    };
    // Start at a corner (if there is none, anywhere).
    let first = (0..n).find(|&i| corner(i)).unwrap_or(0);
    let mut out = Vec::new();
    let mut side = vec![ring[first]];
    for step in 1..=n {
        let i = (first + step) % n;
        side.push(ring[i]);
        if corner(i) || step == n {
            out.push(std::mem::replace(&mut side, vec![ring[i]]));
        }
    }
    out
}

/// The race grids' spots and checkpoints (and drag strips' starts) of an events file
/// (`assets/events.cfg`: `grid x z heading`, `strip x z heading`, a checkpoint `x z`).
pub fn race_points(events: &str) -> Vec<Point> {
    events
        .lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split('#').next()?.split_whitespace().collect();
            let numbers = |w: &[&str]| -> Option<Point> {
                Some((w.first()?.parse().ok()?, w.get(1)?.parse().ok()?))
            };
            match words.as_slice() {
                ["grid" | "strip", rest @ ..] => numbers(rest),
                [x, z] => numbers(&[x, z]),
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roads::Road;

    fn road(kind: RoadKind, width: f64, points: &[Point], first_node: i64) -> Road {
        let way: Vec<(i64, Point)> = (points.iter().enumerate())
            .map(|(i, &p)| (first_node + i as i64, p))
            .collect();
        let mut road = Road::new(kind, width, false, &way);
        road.widths = vec![width; road.points.len()];
        road
    }

    fn land<'a>(
        roads: &'a [Road],
        ways: &'a [i64],
        houses: &'a [&'a [Point]],
        races: &'a [Point],
    ) -> Land<'a> {
        Land {
            roads,
            ways,
            houses,
            drives: &[],
            fences: &[],
            class: &|_| 2,
            lake: &|_| false,
            inside: &|p: Point| p.0.abs() <= 2000.0 && p.1.abs() <= 2000.0,
            races,
            plants: &[],
            tree_rows: &[],
            fields: &[],
        }
    }

    /// A stream through fields gets runs of trees on both banks, beyond its water, and
    /// none by the house or at the race's checkpoint near it.
    #[test]
    fn a_stream_gets_trees_on_its_banks() {
        let stream = road(RoadKind::Water, 1.5, &[(-1000.0, 0.0), (1000.0, 0.0)], 1);
        let house: &[Point] = &[(100.0, 2.0), (110.0, 2.0), (110.0, 12.0), (100.0, 12.0)];
        let roads = [stream];
        let races = [(-300.0, 3.0)];
        let houses = [house];
        let land = land(&roads, &[7], &houses, &races);
        let placed = plant(&land);
        let plants = &placed.plants;
        assert!(plants.len() > 150, "{} plants", plants.len());
        let north = plants.iter().filter(|p| p.at.1 < 0.0).count();
        assert!(north > plants.len() / 3 && north < plants.len() * 2 / 3);
        for p in plants {
            let off = p.at.1.abs() - crate::water::reach(1.5);
            assert!(
                (BANK_OFF.0 - 1e-6..=BANK_OFF.1 + 1e-6).contains(&off),
                "{p:?}",
                p = p.at
            );
            assert!(distance(p.at, (105.0, 7.0)) > 8.0);
            assert!(distance(p.at, races[0]) >= RACE);
        }
        // About 60 % of the length planted (both banks, a tree every 11 m on average).
        let cover = plants.len() as f64 * 11.0 / 2.0 / 2000.0;
        assert!((0.35..0.85).contains(&cover), "cover {cover}");
        // The same every time.
        let again = plant(&land);
        assert_eq!(again.plants.len(), plants.len());
        assert!(again.plants.iter().zip(plants).all(|(a, b)| a.at == b.at));
    }

    /// An avenue keeps its trees 2.5 m beyond the road's edge at least, and none within
    /// 30 m of a junction.
    #[test]
    fn avenues_keep_off_the_road_and_junctions() {
        // A track ending on it at its middle, on the node it shares.
        let track_way = [(1, (-500.0, 0.0)), (100, (0.0, 0.0)), (2, (500.0, 0.0))];
        let mut main = Road::new(RoadKind::Asphalt, 6.0, false, &track_way);
        main.widths = vec![6.0; main.points.len()];
        main.facts.class = 4;
        let mut track = road(RoadKind::Gravel, 2.8, &[(0.0, 0.0), (0.0, 300.0)], 100);
        track.facts.class = 9;
        let roads = [main, track];
        // Find a way id that gets an avenue.
        let way = (1..100)
            .find(|&w| roll(w as u64, 101) < AVENUE_SHARE)
            .unwrap();
        let ways = [way, 0];
        let land = land(&roads, &ways, &[], &[]);
        let placed = plant(&land);
        assert!(placed.plants.len() > 30, "{} trees", placed.plants.len());
        for p in &placed.plants {
            assert_eq!(p.kind, PlantKind::Broadleaf);
            assert!(p.at.1.abs() >= 3.0 + ROAD_EDGE, "{:?}", p.at);
            assert!(distance(p.at, (0.0, 0.0)) >= JUNCTION, "{:?}", p.at);
        }
        assert!(placed.dropped[&Why::Junction] > 0);
    }

    /// An orchard gets fruit trees 8 m apart in rows along its longest edge, 3 m inside
    /// its outline at least, but where a road runs through it.
    #[test]
    fn an_orchard_gets_its_grid() {
        // A rhombus-ish outline turned 30°, its longest edge first.
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let turn = |(x, z): Point| (x * c - z * s + 100.0, x * s + z * c + 50.0);
        let outline: Vec<Point> = [(0.0, 0.0), (120.0, 0.0), (110.0, 60.0), (10.0, 70.0)]
            .into_iter()
            .map(turn)
            .collect();
        let rings = [outline.clone()];
        let fields = [Field {
            id: 42,
            kind: FieldKind::Orchard,
            rings: &rings,
        }];
        let mut lane = road(
            RoadKind::Gravel,
            3.0,
            &[turn((60.0, -20.0)), turn((60.0, 90.0))],
            1,
        );
        lane.facts.class = 9;
        let roads = [lane];
        let mut land = land(&roads, &[5], &[], &[]);
        land.fields = &fields;
        let placed = plant(&land);
        let trees = &placed.plants;
        // About (120 × 65 m less the rim) / 64 m², less the lane and 5 %.
        assert!((70..130).contains(&trees.len()), "{} trees", trees.len());
        for t in trees {
            assert_eq!(t.kind, PlantKind::Fruit);
            assert!(crate::terrain::inside(&outline, t.at));
            // On the grid along the longest edge.
            let d = (t.at.0 - outline[0].0, t.at.1 - outline[0].1);
            let (u, v) = (d.0 * c + d.1 * s, -d.0 * s + d.1 * c);
            for w in [u - ORCHARD_INSIDE, v - ORCHARD_INSIDE] {
                let off = w.rem_euclid(ORCHARD_GRID);
                assert!(off < 1e-6 || off > ORCHARD_GRID - 1e-6, "{u} {v}");
            }
            assert!((u - 60.0).abs() > 1.5 + ROAD_EDGE);
        }
    }

    /// Two fields side by side with a track between: hedges and trees on their edges stand
    /// off the track, and a big meadow gets a lone tree or two well inside it.
    #[test]
    fn field_edges_get_hedges_and_trees() {
        let mut fields_rings = Vec::new();
        for i in 0..12 {
            let x = i as f64 * 150.0;
            fields_rings.push(vec![vec![
                (x, 0.0),
                (x + 140.0, 0.0),
                (x + 140.0, 400.0),
                (x, 400.0),
            ]]);
        }
        let fields: Vec<Field> = (fields_rings.iter().enumerate())
            .map(|(i, rings)| Field {
                id: 1000 + i as i64,
                kind: if i % 3 == 0 {
                    FieldKind::Meadow
                } else {
                    FieldKind::Farmland
                },
                rings,
            })
            .collect();
        // Tracks along the gaps between the fields.
        let roads: Vec<Road> = (1..12)
            .map(|i| {
                let x = i as f64 * 150.0 - 5.0;
                let mut r = road(RoadKind::Gravel, 2.8, &[(x, -50.0), (x, 450.0)], i * 10);
                r.facts.class = 9;
                r
            })
            .collect();
        let ways: Vec<i64> = (0..roads.len() as i64).map(|i| 500 + i).collect();
        let mut land = land(&roads, &ways, &[], &[]);
        land.fields = &fields;
        let placed = plant(&land);
        println!("{:?}, {} hedges", placed.counts, placed.hedges.len());
        assert!(!placed.hedges.is_empty());
        let off_tracks = |p: Point| {
            roads
                .iter()
                .all(|r| (p.0 - r.points[0].0).abs() >= 1.4 + ROAD_EDGE - 1e-6)
        };
        for hedge in &placed.hedges {
            assert_eq!(hedge.kind, FenceKind::Hedge);
            for &p in &hedge.points {
                assert!(off_tracks(p), "a hedge at {p:?}");
            }
        }
        let edge_trees = placed
            .counts
            .iter()
            .find(|c| c.0 == "field edges")
            .unwrap()
            .1;
        let field_trees = placed
            .counts
            .iter()
            .find(|c| c.0 == "field trees")
            .unwrap()
            .1;
        assert!(edge_trees > 5, "{edge_trees} edge trees");
        // 4 meadows of 5.6 ha: about 5 trees in all.
        assert!((1..=12).contains(&field_trees), "{field_trees} field trees");
        for p in &placed.plants {
            assert!(off_tracks(p.at), "a tree at {:?}", p.at);
        }
    }

    #[test]
    fn a_ring_splits_into_sides_at_its_corners() {
        let ring = [
            (0.0, 0.0),
            (50.0, 1.0),
            (100.0, 0.0),
            (100.0, 80.0),
            (0.0, 80.0),
        ];
        let sides = sides(&ring);
        assert_eq!(sides.len(), 4);
        assert_eq!(sides[0], vec![(0.0, 0.0), (50.0, 1.0), (100.0, 0.0)]);
        assert_eq!(sides[1], vec![(100.0, 0.0), (100.0, 80.0)]);
        assert_eq!(sides[3], vec![(0.0, 80.0), (0.0, 0.0)]);
    }

    #[test]
    fn race_points_are_read() {
        let points = race_points(
            "race -73 2290 Races\nroute loop A\n  grid 1.5 2 90\n  3 4\n# 5 6\n  strip 7 8 350\n",
        );
        assert_eq!(points, vec![(1.5, 2.0), (3.0, 4.0), (7.0, 8.0)]);
    }
}
