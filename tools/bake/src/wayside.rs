//! Small objects from OSM, by the way and in the country (user's decisions: from the map,
//! solid, no maypoles, no people): wayside crosses (`historic=wayside_cross`,
//! `man_made=cross`, a memorial of `memorial=cross`), shrines (`historic=wayside_shrine`;
//! a hashed share of those of no `material` a small chapel, `CHAPEL_SHARE`; shrines on
//! trees are left out), memorials (`historic=memorial` by `memorial`: a stone, stele,
//! obelisk, statue or war memorial; plaques and `support=wall_mounted` left out), bus
//! stops and hunting stands (`amenity=hunting_stand`). Each is a thing of the map's one
//! list (`format::thing`), its look from its tags (`material`, `shelter`, `bench`) or else
//! hashed from its id, its height hashed within its kind's.
//! - **Bus stops**: a platform (`public_transport=platform` with `bus=yes` or
//!   `highway=bus_stop`, node or way, not a railway's) is a stop; a `highway=bus_stop`
//!   node without a platform within `PAIR` too. A stop gets the "H" sign's pole always; a
//!   shelter where `shelter=yes`, or untagged by a hash (`SHELTER_SHARE`), but none where a
//!   mapped shelter (`amenity=shelter` of `shelter_type=public_transport` or none, a node,
//!   an outline or a building) stands within `PAIR`: that one is placed (a building is
//!   one already); a bench where `bench=yes` and no shelter (a shelter has one if its
//!   stop's or its own `bench` isn't `no`).
//! - **Placement**: as mapped where it fits, turned to face the nearest road for cars
//!   within `NEAR` (else a path, else `direction`, else hashed; a hunting stand looks out
//!   over the most open land). Where it doesn't (on a road, path or sidewalk, a house, a
//!   mapped barrier, a drive), beside a road within `NEAR` it moves to the verge on the
//!   side its node lies (a bus stop's node on the road: the right as driven), `OFF_ROAD`
//!   off a road for cars' edge (`PATH_ROOM` off a path's), along the road or further out
//!   to the nearest place that fits; in the open it moves to the nearest place within
//!   `SEARCH`. It keeps off roads, paths and rails, water, houses, mapped barriers,
//!   drives and gates (`CLEAR`), curbed corners, bridges, races' grids and checkpoints
//!   (`RACE`) and other objects (their reach, `APART`). What finds no place is dropped and
//!   written to the conflicts file.
//! - After them (`main.rs`): the gardens' plants near one are taken away, the bake's own
//!   fences get a gap round it (`lanterns::cut_gaps`), the gardens' things, the lanterns
//!   and the open country keep off them. The game draws them (`src/things/wayside.rs`) and
//!   keeps its forest's trees off them.
//!
//! A later phase adds its kinds here or in a file of its own with `Placer`: a
//! `format::thing` number, then `Placer::place` with the thing's pieces.

use std::collections::{BTreeMap, HashMap};

use crate::Point;
use crate::format::{class, thing};
use crate::gardens::{add, dot, roll, scale, to_segment};
use crate::osm::{Frame, Osm, Tags};
use crate::plots::{Drive, DriveIndex, Map, OFF_ROAD};
use crate::roads::{Road, RoadKind};
use crate::things::Thing;

/// A road within this of a mapped object is the road it stands by (m): it faces it and
/// moves to its verge.
const NEAR: f64 = 20.0;
/// A bus stop's node and a platform or mapped shelter this near belong together (m).
const PAIR: f64 = 25.0;
/// The share of untagged stops with a shelter.
const SHELTER_SHARE: f64 = 0.4;
/// The share of shrines without `material` that are a chapel.
const CHAPEL_SHARE: f64 = 0.15;
/// Room kept off a path's or sidewalk's edge (m; the game's clearance checks see more
/// than half a metre), and off a railway's bed.
const PATH_ROOM: f64 = 0.6;
const RAIL_ROOM: f64 = 1.5;
/// Room kept off drives and paths to doors, gates, houses, mapped barriers' lines,
/// waterways' beds, curbed corners and bridges' edges (m).
const CLEAR: f64 = 1.0;
const GATE_ROOM: f64 = 1.5;
const HOUSE_ROOM: f64 = 0.4;
const BARRIER_ROOM: f64 = 0.8;
const WATER_ROOM: f64 = 0.8;
const CORNER_ROOM: f64 = 0.5;
/// No object's middle this near a race's grid spot, checkpoint or drag strip's start (m).
const RACE: f64 = 12.0;
/// Between objects' reaches (m).
const APART: f64 = 0.3;
/// How far along the road and out from it a verge's place is looked for, and in steps of
/// how much (m).
const ALONG: f64 = 8.0;
const OUT: f64 = 8.0;
const OUT_STEP: f64 = 0.25;
/// How far from its node an object in the open is looked for a place for (m).
const SEARCH: f64 = 4.0;

/// One piece of an object to place: its kind, look and height, and where it stands from
/// the object's place: along its axis and towards its front (both m).
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub kind: u8,
    pub variant: u8,
    pub height: f64,
    pub along: f64,
    pub forward: f64,
}

impl Piece {
    pub fn new(kind: u8, variant: u8, height: f64) -> Self {
        Self {
            kind,
            variant,
            height,
            along: 0.0,
            forward: 0.0,
        }
    }

    fn at(self, along: f64, forward: f64) -> Self {
        Self {
            along,
            forward,
            ..self
        }
    }
}

/// How an object is turned where no road is near.
#[derive(Clone, Copy, Debug)]
pub enum Facing {
    /// The way its front faces (unit).
    Front(Point),
    /// Towards the most open land round it (a hunting stand at a wood's edge).
    Open,
    /// The way its front faces (unit) wherever it stands, by a road too (a power line's
    /// support, turned to its line).
    Fixed(Point),
}

/// Places objects among what's on the map, keeping each clear of the rest and of the
/// ones before it.
pub struct Placer<'a> {
    pub map: &'a Map<'a>,
    drives: &'a [Drive],
    drive_index: DriveIndex,
    gates: &'a [Point],
    /// The gates by cell (`BRIDGE_CELL`).
    gate_cells: HashMap<(i64, i64), Vec<usize>>,
    races: &'a [Point],
    pub inside: &'a dyn Fn(Point) -> bool,
    /// The bridges' segments with their half widths, and by the cells (`BRIDGE_CELL`)
    /// they come within `CLEAR` of.
    bridges: Vec<(Point, Point, f64)>,
    bridge_cells: HashMap<(i64, i64), Vec<usize>>,
    /// The objects placed so far, with their reach and kind (`u8::MAX`: room kept for
    /// something else, `reserve`), in cells.
    taken: HashMap<(i64, i64), Vec<Taken>>,
    /// How far from its node an object in the open may move (m; `SEARCH` unless set).
    pub search: f64,
}

const CELL: f64 = 8.0;
/// The cells the bridges are found by (m).
const BRIDGE_CELL: f64 = 32.0;

fn bridge_cell(p: Point) -> (i64, i64) {
    (
        (p.0 / BRIDGE_CELL).floor() as i64,
        (p.1 / BRIDGE_CELL).floor() as i64,
    )
}

/// The bridges' segments by the cells their box grown by their half width and `CLEAR`
/// touches.
fn bridge_cells(bridges: &[(Point, Point, f64)]) -> HashMap<(i64, i64), Vec<usize>> {
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (k, &(a, b, half)) in bridges.iter().enumerate() {
        let r = half + CLEAR + 0.1;
        let (lo, hi) = (
            bridge_cell((a.0.min(b.0) - r, a.1.min(b.1) - r)),
            bridge_cell((a.0.max(b.0) + r, a.1.max(b.1) + r)),
        );
        for x in lo.0..=hi.0 {
            for z in lo.1..=hi.1 {
                cells.entry((x, z)).or_default().push(k);
            }
        }
    }
    cells
}

/// A placed object's middle, reach and kind.
type Taken = (Point, f64, u8);

fn cell(p: Point) -> (i64, i64) {
    ((p.0 / CELL).floor() as i64, (p.1 / CELL).floor() as i64)
}

/// The game's `perp`: to the left of `a` as the file has it (x east, z south: the right
/// as driven along `a`).
pub fn perp(a: Point) -> Point {
    (-a.1, a.0)
}

/// The axis of a thing whose front faces `front`.
pub fn axis_facing(front: Point) -> Point {
    (front.1, -front.0)
}

/// How far `q` lies from `t`'s solid box (0 inside it).
fn box_distance(t: &Thing, q: Point) -> f64 {
    let [l, w, _] = thing::half(t.kind, t.variant);
    let a = (t.angle.cos(), t.angle.sin());
    let d = (q.0 - t.at.0, q.1 - t.at.1);
    let (u, v) = (dot(d, a).abs() - l, dot(d, perp(a)).abs() - w);
    u.max(0.0).hypot(v.max(0.0))
}

/// The room a thing's box keeps off a road's edge.
fn road_room(road: &Road) -> f64 {
    if road.kind == RoadKind::Ballast {
        RAIL_ROOM
    } else if road.path || road.raised {
        PATH_ROOM
    } else {
        OFF_ROAD
    }
}

/// The nearest point of a road within `NEAR` of `p` (its edge's distance, the road, the
/// point on its centreline and its direction there), roads for cars before paths (but
/// rails and sidewalks).
pub fn road_by(roads: &[Road], p: Point) -> Option<(f64, usize, Point, Point)> {
    let mut best: [Option<(f64, usize, Point, Point)>; 2] = [None, None];
    for (r, road) in roads.iter().enumerate() {
        if road.kind == RoadKind::Water
            || road.kind == RoadKind::Ballast
            || road.bridge
            || road.raised
            || road.aisle
        {
            continue;
        }
        let which = usize::from(road.path);
        for (i, w) in road.points.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            if (a.0.min(b.0) - p.0 > NEAR + 10.0)
                || (p.0 - a.0.max(b.0) > NEAR + 10.0)
                || (a.1.min(b.1) - p.1 > NEAR + 10.0)
                || (p.1 - a.1.max(b.1) > NEAR + 10.0)
            {
                continue;
            }
            let d = (b.0 - a.0, b.1 - a.1);
            let len2 = dot(d, d).max(1e-12);
            let t = (dot((p.0 - a.0, p.1 - a.1), d) / len2).clamp(0.0, 1.0);
            let q = add(a, scale(d, t));
            let half = (road.widths[i] + (road.widths[i + 1] - road.widths[i]) * t) / 2.0;
            let edge = (p.0 - q.0).hypot(p.1 - q.1) - half;
            let len = len2.sqrt();
            if edge < NEAR && best[which].is_none_or(|(e, ..)| edge < e) {
                best[which] = Some((edge, r, q, (d.0 / len, d.1 / len)));
            }
        }
    }
    best[0].or(best[1])
}

impl<'a> Placer<'a> {
    pub fn new(
        map: &'a Map<'a>,
        drives: &'a [Drive],
        gates: &'a [Point],
        races: &'a [Point],
        inside: &'a dyn Fn(Point) -> bool,
    ) -> Self {
        let mut bridges = Vec::new();
        for road in map.roads.iter().filter(|r| r.bridge) {
            for (i, w) in road.points.windows(2).enumerate() {
                bridges.push((w[0], w[1], road.widths[i].max(road.widths[i + 1]) / 2.0));
            }
        }
        Self {
            map,
            drives,
            drive_index: DriveIndex::new(drives),
            gates,
            gate_cells: {
                let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
                for (k, g) in gates.iter().enumerate() {
                    cells.entry(bridge_cell(*g)).or_default().push(k);
                }
                cells
            },
            races,
            inside,
            bridge_cells: bridge_cells(&bridges),
            bridges,
            taken: HashMap::new(),
            search: SEARCH,
        }
    }

    /// Why `t` can't stand where it is, if it can't.
    pub fn why_not(&self, t: &Thing) -> Option<&'static str> {
        self.why_not_among(t, |_| false)
    }

    /// The same, but objects of the kinds `beside` says may stand as near as they like
    /// (graves in their rows).
    pub fn why_not_among(&self, t: &Thing, beside: impl Fn(u8) -> bool) -> Option<&'static str> {
        let map = self.map;
        // A long thing (a solar table) keeps the others' room off its box, the others
        // keep it off their middle (with their reach).
        let long = (thing::SOLAR..thing::VILLAGE).contains(&usize::from(t.kind));
        let reach = thing::REACH[t.kind as usize];
        let apart = |q: Point| {
            if long {
                box_distance(t, q)
            } else {
                (q.0 - t.at.0).hypot(q.1 - t.at.1)
            }
        };
        if (self.races.iter()).any(|&r| apart(r) < RACE) {
            return Some("a race's grid or checkpoint");
        }
        let (cx, cz) = cell(t.at);
        let cells = if long {
            (thing::half(t.kind, t.variant)[0] / CELL).ceil() as i64 + 1
        } else {
            1
        };
        for x in cx - cells..=cx + cells {
            for z in cz - cells..=cz + cells {
                for &(q, r, kind) in self.taken.get(&(x, z)).into_iter().flatten() {
                    let room = if long { r + APART } else { r + reach + APART };
                    if !beside(kind) && apart(q) < room {
                        return Some("another object");
                    }
                }
            }
        }
        for p in t.samples(0.0) {
            if !(self.inside)(p) {
                return Some("off the map");
            }
            if map.road_within(p, road_room).is_some() {
                return Some("a road or path");
            }
            if map.near_water(p, WATER_ROOM) || (map.land)(p) == class::WATER {
                return Some("water");
            }
            if map.house_at(p, HOUSE_ROOM, |_| false).is_some() {
                return Some("a building");
            }
            if map.mapped(p, BARRIER_ROOM) {
                return Some("a barrier");
            }
            if self.drive_index.near(self.drives, p, CLEAR) || self.gate_near(p) {
                return Some("a drive or gate");
            }
            if map.on_corner(p, CORNER_ROOM) {
                return Some("a curbed corner");
            }
            let near = self.bridge_cells.get(&bridge_cell(p)).into_iter().flatten();
            if near
                .map(|&k| self.bridges[k])
                .any(|(a, b, half)| to_segment(p, a, b) < half + CLEAR)
            {
                return Some("a bridge");
            }
        }
        None
    }

    /// Whether a gate is within `GATE_ROOM` of `p`.
    fn gate_near(&self, p: Point) -> bool {
        let (cx, cz) = bridge_cell(p);
        (cx - 1..=cx + 1)
            .flat_map(|x| (cz - 1..=cz + 1).map(move |z| (x, z)))
            .flat_map(|c| self.gate_cells.get(&c).into_iter().flatten())
            .any(|&k| {
                let g = self.gates[k];
                (g.0 - p.0).hypot(g.1 - p.1) < GATE_ROOM
            })
    }

    /// Keeps `t`'s room: what's placed after keeps off it.
    pub fn take(&mut self, t: &Thing) {
        self.taken.entry(cell(t.at)).or_default().push((
            t.at,
            thing::REACH[t.kind as usize],
            t.kind,
        ));
    }

    /// Keeps room of `reach` round `at` for something not in the things list (a tree).
    pub fn reserve(&mut self, at: Point, reach: f64) {
        self.taken
            .entry(cell(at))
            .or_default()
            .push((at, reach, u8::MAX));
    }

    /// The things of `pieces` round `at` with `axis`.
    fn things(pieces: &[Piece], at: Point, axis: Point) -> Vec<Thing> {
        let front = perp(axis);
        (pieces.iter())
            .map(|p| Thing {
                kind: p.kind,
                variant: p.variant,
                at: add(add(at, scale(axis, p.along)), scale(front, p.forward)),
                angle: axis.1.atan2(axis.0),
                height: p.height,
            })
            .collect()
    }

    /// Whether all of `things` may stand (the first reason why not).
    fn fit(&self, things: &[Thing]) -> Result<(), &'static str> {
        // (The pieces among themselves are laid out apart.)
        match things.iter().find_map(|t| self.why_not(t)) {
            Some(why) => Err(why),
            None => Ok(()),
        }
    }

    /// Places an object of `pieces` mapped at `at` (`side`: the side of the road it
    /// stands on, for a node on the road; `facing`: how it's turned where no road is near,
    /// a hunting stand always; `roads`: whether it moves to a road's verge and faces it).
    /// Its things, and why it moved from its node if it did; or why it found no place.
    pub fn place(
        &mut self,
        at: Point,
        pieces: &[Piece],
        side: Option<Point>,
        facing: Facing,
        roads: bool,
    ) -> Result<(Vec<Thing>, Option<&'static str>), &'static str> {
        let by = if roads {
            road_by(self.map.roads, at)
        } else {
            None
        };
        let front = match (by, facing) {
            (_, Facing::Open) => self.open_way(at),
            (_, Facing::Fixed(f)) => f,
            (Some((_, _, q, _)), _) if (q.0 - at.0).hypot(q.1 - at.1) > 0.3 => {
                let d = (q.0 - at.0).hypot(q.1 - at.1);
                ((q.0 - at.0) / d, (q.1 - at.1) / d)
            }
            (Some((_, _, _, dir)), _) => {
                let n = side.unwrap_or(perp(dir));
                (-n.0, -n.1)
            }
            (None, Facing::Front(f)) => f,
        };
        let axis = axis_facing(front);
        let here = Self::things(pieces, at, axis);
        let why = match self.fit(&here) {
            Ok(()) => {
                here.iter().for_each(|t| self.take(t));
                return Ok((here, None));
            }
            Err(why) => why,
        };
        let mut tries: Vec<(f64, Point, Point)> = Vec::new();
        if let Some((_, r, q, dir)) = by {
            // To the verge on its side, facing the road.
            let road = &self.map.roads[r];
            let off = (at.0 - q.0, at.1 - q.1);
            let n = match side {
                Some(n) => scale(perp(dir), dot(n, perp(dir)).signum()),
                None if dot(off, perp(dir)) < 0.0 => scale(perp(dir), -1.0),
                None => perp(dir),
            };
            let axis = match facing {
                Facing::Open | Facing::Fixed(_) => axis,
                Facing::Front(_) => axis_facing((-n.0, -n.1)),
            };
            // The road's half width, and how far the place must be off the centre line
            // for every piece's box to keep its room (forward is towards the road).
            let half = road.widths.iter().cloned().fold(0.0, f64::max) / 2.0;
            let least = (pieces.iter())
                .map(|p| road_room(road) + thing::BOX[p.kind as usize][1] + p.forward)
                .fold(0.0, f64::max)
                + half;
            let steps = (OUT / OUT_STEP) as usize;
            for k in 0..=steps {
                let out = least + k as f64 * OUT_STEP;
                for s in 0..=(2.0 * ALONG) as i64 {
                    let shift = if s % 2 == 0 { s / 2 } else { -(s + 1) / 2 } as f64;
                    let p = add(add(q, scale(dir, shift)), scale(n, out));
                    let cost = (p.0 - at.0).hypot(p.1 - at.1);
                    tries.push((cost, p, axis));
                }
            }
        } else {
            // Round its node in the open.
            let mut r = 0.5;
            while r <= self.search {
                for k in 0..16 {
                    let a = k as f64 * std::f64::consts::TAU / 16.0;
                    tries.push((r, add(at, (r * a.cos(), r * a.sin())), axis));
                }
                r += 0.5;
            }
        }
        // Nearest first; ties in the order made.
        tries.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, p, axis) in tries {
            let things = Self::things(pieces, p, axis);
            if self.fit(&things).is_ok() {
                things.iter().for_each(|t| self.take(t));
                return Ok((things, Some(why)));
            }
        }
        Err(why)
    }

    /// The way from `at` towards the most open land (not forest or scrub) within 30 m.
    fn open_way(&self, at: Point) -> Point {
        let mut best = (0, (1.0, 0.0));
        for k in 0..16 {
            let a = k as f64 * std::f64::consts::TAU / 16.0;
            let d = (a.cos(), a.sin());
            let open = (1..=6)
                .filter(|&s| {
                    let p = add(at, scale(d, 5.0 * s as f64));
                    !matches!((self.map.land)(p), class::FOREST | class::SCRUB)
                })
                .count();
            if open > best.0 {
                best = (open, d);
            }
        }
        best.1
    }
}

/// What a mapped object is: its pieces and how it is turned away from roads.
struct Object {
    /// Its OSM element (a way's id negative, as in markers).
    id: i64,
    what: &'static str,
    at: Point,
    pieces: Vec<Piece>,
    /// Fewer pieces to try where all of them don't fit (a stop without its shelter).
    fallback: Option<Vec<Piece>>,
    side: Option<Point>,
    facing: Facing,
    /// Whether it stands by roads (moves to their verge, faces them).
    roads: bool,
}

/// An object that found no place: where it's mapped, its element, what it is and why.
pub struct Dropped {
    pub at: Point,
    pub id: i64,
    pub what: &'static str,
    pub why: &'static str,
}

#[derive(Default)]
pub struct Wayside {
    pub things: Vec<Thing>,
    pub dropped: Vec<Dropped>,
    /// Per kind of object: mapped, placed as mapped, moved, dropped.
    pub counts: BTreeMap<&'static str, [usize; 4]>,
    /// Elements read and left out on purpose (plaques, shrines on trees …), by why.
    pub skipped: BTreeMap<&'static str, usize>,
    /// Objects moved from their nodes, by why, and the farthest moved (m).
    pub moved: BTreeMap<&'static str, usize>,
    pub farthest: f64,
}

impl Wayside {
    /// Counts an object `what` (its element `id`, mapped `at`) as `Placer::place` placed
    /// it, keeping its things, or drops it.
    pub fn record(
        &mut self,
        what: &'static str,
        id: i64,
        at: Point,
        result: Result<(Vec<Thing>, Option<&'static str>), &'static str>,
    ) {
        let count = self.counts.entry(what).or_default();
        count[0] += 1;
        match result {
            Ok((things, moved)) => {
                count[if moved.is_some() { 2 } else { 1 }] += 1;
                if let Some(why) = moved {
                    *self.moved.entry(why).or_default() += 1;
                    let p = things[0].at;
                    self.farthest = self.farthest.max((p.0 - at.0).hypot(p.1 - at.1));
                }
                self.things.extend(things);
            }
            Err(why) => {
                count[3] += 1;
                self.dropped.push(Dropped { at, id, what, why });
            }
        }
    }

    /// Adds `other`'s things, counts and drops to these.
    pub fn extend(&mut self, other: Wayside) {
        self.things.extend(other.things);
        self.dropped.extend(other.dropped);
        for (what, c) in other.counts {
            let mine = self.counts.entry(what).or_default();
            (0..4).for_each(|i| mine[i] += c[i]);
        }
        for (why, n) in other.skipped {
            *self.skipped.entry(why).or_default() += n;
        }
        for (why, n) in other.moved {
            *self.moved.entry(why).or_default() += n;
        }
        self.farthest = self.farthest.max(other.farthest);
    }
}

/// A height between `lo` and `hi` by a roll of `id`.
fn tall(id: u64, salt: u64, lo: f64, hi: f64) -> f64 {
    lo + (hi - lo) * roll(id, salt)
}

/// The way a `direction` tag (compass degrees or points) faces, in the file's frame.
pub fn direction(tags: &Tags) -> Option<Point> {
    let v = tags.get("direction")?;
    let deg = match v.as_str() {
        "N" => 0.0,
        "NE" => 45.0,
        "E" => 90.0,
        "SE" => 135.0,
        "S" => 180.0,
        "SW" => 225.0,
        "W" => 270.0,
        "NW" => 315.0,
        other => other.parse::<f64>().ok().filter(|d| d.is_finite())?,
    };
    let b = deg.to_radians();
    // (x east, z south.)
    Some((b.sin(), -b.cos()))
}

/// The front an object takes where no road is near: its `direction`, else hashed.
pub fn front_of(tags: &Tags, id: u64) -> Facing {
    Facing::Front(direction(tags).unwrap_or_else(|| {
        let a = roll(id, 1) * std::f64::consts::TAU;
        (a.cos(), a.sin())
    }))
}

/// The first `material` listed, lower case.
fn material(tags: &Tags) -> Option<String> {
    let m = tags.get("material")?;
    Some(m.split(';').next()?.trim().to_lowercase())
}

/// A wayside cross of its tags' look.
pub fn cross(tags: &Tags, id: u64) -> Piece {
    let all = tags.get("material").map(|m| m.to_lowercase());
    let iron = all
        .as_deref()
        .is_some_and(|m| m.contains("iron") || m.contains("metal") || m.contains("steel"));
    let variant = match material(tags).as_deref() {
        Some("wood") => 1,
        Some(_) if iron => 2,
        Some(_) => 0,
        None => {
            let r = roll(id, 2);
            if r < 0.6 {
                0
            } else if r < 0.85 {
                1
            } else {
                2
            }
        }
    };
    let height = match variant {
        0 => tall(id, 3, 2.6, 3.2),
        1 => tall(id, 3, 3.0, 3.8),
        _ => tall(id, 3, 2.5, 3.0),
    };
    Piece::new(thing::CROSS, variant, height)
}

/// The objects in `osm`, placed among what's on the map.
pub fn wayside(osm: &Osm, frame: &Frame, placer: &mut Placer) -> Wayside {
    let mut skipped: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut objects: Vec<(u8, Object)> = Vec::new();
    let local = |lat: f64, lon: f64| frame.to_local(lat, lon);
    // A way's outline's middle and its longest side's direction.
    let outline = |refs: &[i64]| -> Option<(Point, Point)> {
        let points: Vec<Point> = (refs.iter())
            .filter_map(|r| osm.nodes.get(r).filter(|n| !n.meta.deleted()))
            .map(|n| local(n.lat, n.lon))
            .collect();
        if points.is_empty() {
            return None;
        }
        let n = points.len() as f64;
        let mid = points
            .iter()
            .fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
        let longest = points
            .windows(2)
            .map(|w| (w[1].0 - w[0].0, w[1].1 - w[0].1))
            .max_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)))
            .unwrap_or((1.0, 0.0));
        let len = longest.0.hypot(longest.1).max(1e-9);
        Some((mid, (longest.0 / len, longest.1 / len)))
    };
    let tag = |tags: &'_ Tags, k: &str| tags.get(k).cloned();

    // Mapped bus shelters: (id, where, a building already, its tags).
    let mut shelters: Vec<(i64, Point, bool, Tags)> = Vec::new();
    let bus_shelter = |tags: &Tags| {
        tags.get("amenity").is_some_and(|a| a == "shelter")
            && tags
                .get("shelter_type")
                .is_none_or(|t| t == "public_transport")
    };
    for (&id, n) in &osm.nodes {
        if !n.meta.deleted() && bus_shelter(&n.meta.tags) {
            shelters.push((id, local(n.lat, n.lon), false, n.meta.tags.clone()));
        }
    }
    for (&id, w) in &osm.ways {
        if !w.meta.deleted()
            && bus_shelter(&w.meta.tags)
            && let Some((mid, _)) = outline(&w.refs)
        {
            let building = w.meta.tags.contains_key("building");
            shelters.push((-id, mid, building, w.meta.tags.clone()));
        }
    }
    // Stops: platforms, then lone stop nodes.
    let platform = |tags: &Tags| {
        tags.get("public_transport")
            .is_some_and(|v| v == "platform")
            && !tags.contains_key("railway")
            && (tags.get("bus").is_some_and(|v| v == "yes")
                || tags
                    .get("highway")
                    .is_some_and(|v| v == "bus_stop" || v == "platform"))
    };
    let mut stops: Vec<(i64, Point, Tags, Option<Point>)> = Vec::new();
    for (&id, n) in &osm.nodes {
        if !n.meta.deleted() && platform(&n.meta.tags) {
            stops.push((id, local(n.lat, n.lon), n.meta.tags.clone(), None));
        }
    }
    for (&id, w) in &osm.ways {
        if !w.meta.deleted()
            && platform(&w.meta.tags)
            && let Some((mid, _)) = outline(&w.refs)
        {
            stops.push((-id, mid, w.meta.tags.clone(), None));
        }
    }
    let platforms: Vec<Point> = stops.iter().map(|s| s.1).collect();
    // Lone stop nodes on a road: their side is the right as driven along the way.
    let mut on_way: BTreeMap<i64, Point> = BTreeMap::new();
    for w in osm.ways.values().filter(|w| !w.meta.deleted()) {
        if !w.meta.tags.contains_key("highway") {
            continue;
        }
        for k in 0..w.refs.len() {
            let r = w.refs[k];
            let is_stop = (osm.nodes.get(&r))
                .is_some_and(|n| n.meta.tags.get("highway").is_some_and(|v| v == "bus_stop"));
            if !is_stop || on_way.contains_key(&r) {
                continue;
            }
            let at = |i: usize| osm.nodes.get(&w.refs[i]).map(|n| local(n.lat, n.lon));
            let (a, b) = (at(k.saturating_sub(1)), at((k + 1).min(w.refs.len() - 1)));
            if let (Some(a), Some(b)) = (a, b) {
                let d = (b.0 - a.0, b.1 - a.1);
                let len = d.0.hypot(d.1);
                if len > 0.1 {
                    on_way.insert(r, perp((d.0 / len, d.1 / len)));
                }
            }
        }
    }
    for (&id, n) in &osm.nodes {
        let tags = &n.meta.tags;
        if n.meta.deleted()
            || !tags.get("highway").is_some_and(|v| v == "bus_stop")
            || platform(tags)
        {
            continue;
        }
        let p = local(n.lat, n.lon);
        if (platforms.iter()).any(|q| (q.0 - p.0).hypot(q.1 - p.1) < PAIR) {
            *skipped.entry("bus stop nodes with a platform").or_default() += 1;
            continue;
        }
        stops.push((id, p, tags.clone(), on_way.get(&id).copied()));
    }
    // The mapped shelters near a stop (or tagged as a bus's): placed.
    for (id, at, building, tags) in &shelters {
        let near_stop = (stops.iter()).any(|s| (s.1.0 - at.0).hypot(s.1.1 - at.1) < PAIR);
        let typed = tags.get("shelter_type").is_some();
        if *building {
            *skipped
                .entry("bus shelters mapped as buildings")
                .or_default() += 1;
            continue;
        }
        if !near_stop && !typed {
            *skipped.entry("shelters away from bus stops").or_default() += 1;
            continue;
        }
        let uid = id.unsigned_abs();
        let bench = tag(tags, "bench").is_none_or(|b| b != "no");
        let variant = u8::from(roll(uid, 5) < 0.4) | (u8::from(bench) << 1);
        objects.push((
            0,
            Object {
                id: *id,
                what: "bus shelter",
                at: *at,
                pieces: vec![Piece::new(thing::BUS_SHELTER, variant, 2.5)],
                fallback: None,
                side: None,
                facing: front_of(tags, uid),
                roads: true,
            },
        ));
    }
    for (id, at, tags, side) in &stops {
        let uid = id.unsigned_abs();
        let mapped = (shelters.iter()).any(|s| (s.1.0 - at.0).hypot(s.1.1 - at.1) < PAIR);
        let shelter = !mapped
            && match tag(tags, "shelter").as_deref() {
                Some("yes") => true,
                Some("no") => false,
                _ => roll(uid, 6) < SHELTER_SHARE,
            };
        let bench = tag(tags, "bench").as_deref() == Some("yes");
        let sign = Piece::new(thing::BUS_SIGN, 0, 2.7);
        let (pieces, fallback) = if shelter {
            let variant = u8::from(roll(uid, 5) < 0.4)
                | (u8::from(tag(tags, "bench").as_deref() != Some("no")) << 1);
            let [l, ..] = thing::BOX[thing::BUS_SHELTER as usize];
            (
                vec![
                    Piece::new(thing::BUS_SHELTER, variant, 2.5),
                    sign.at(l + 0.7, 0.5),
                ],
                Some(vec![sign]),
            )
        } else if bench && !mapped {
            (
                vec![sign, Piece::new(thing::BENCH, 0, 0.85).at(-1.6, -0.2)],
                Some(vec![sign]),
            )
        } else {
            (vec![sign], None)
        };
        objects.push((
            1,
            Object {
                id: *id,
                what: if shelter {
                    "bus stop with shelter"
                } else {
                    "bus stop"
                },
                at: *at,
                pieces,
                fallback,
                side: *side,
                facing: front_of(tags, uid),
                roads: true,
            },
        ));
    }
    // Crosses, shrines, memorials, hunting stands.
    for (&id, n) in &osm.nodes {
        let tags = &n.meta.tags;
        if n.meta.deleted() {
            continue;
        }
        let uid = id as u64;
        let t = |k: &str| tags.get(k).map(String::as_str);
        let at = local(n.lat, n.lon);
        let wall = t("support") == Some("wall_mounted");
        let (order, what, piece, roads) = match (t("historic"), t("man_made"), t("amenity")) {
            (Some("wayside_cross"), ..) | (None, Some("cross"), _) => {
                if wall {
                    *skipped.entry("crosses on walls").or_default() += 1;
                    continue;
                }
                (2, "wayside cross", cross(tags, uid), true)
            }
            (Some("tree_shrine"), ..) => {
                *skipped.entry("shrines on trees").or_default() += 1;
                continue;
            }
            (Some("wayside_shrine"), ..) => {
                if wall {
                    *skipped.entry("shrines on walls").or_default() += 1;
                    continue;
                }
                let m = material(tags);
                let chapel = m.is_none() && roll(uid, 7) < CHAPEL_SHARE;
                let variant = match m.as_deref() {
                    Some("wood") => 1,
                    Some(_) => 0,
                    None => u8::from(roll(uid, 8) < 0.3),
                };
                let piece = if chapel {
                    Piece::new(thing::CHAPEL, 0, tall(uid, 3, 3.4, 4.0))
                } else {
                    Piece::new(thing::SHRINE, variant, tall(uid, 3, 2.2, 2.8))
                };
                (3, if chapel { "chapel" } else { "shrine" }, piece, true)
            }
            (Some("memorial"), ..) => {
                let kind = t("memorial");
                if wall || matches!(kind, Some("plaque" | "blue_plaque")) {
                    *skipped.entry("plaques and memorials on walls").or_default() += 1;
                    continue;
                }
                let piece = match kind {
                    Some("cross") => cross(tags, uid),
                    Some("war_memorial") => Piece::new(
                        thing::WAR_MEMORIAL,
                        u8::from(roll(uid, 9) < 0.3),
                        tall(uid, 3, 3.0, 3.8),
                    ),
                    Some("stele") => Piece::new(thing::MEMORIAL, 1, tall(uid, 3, 1.8, 2.2)),
                    Some("obelisk") => Piece::new(thing::MEMORIAL, 2, tall(uid, 3, 3.0, 4.0)),
                    Some("statue" | "sculpture" | "bust") => {
                        Piece::new(thing::MEMORIAL, 3, tall(uid, 3, 2.4, 3.0))
                    }
                    _ => Piece::new(thing::MEMORIAL, 0, tall(uid, 3, 1.0, 1.4)),
                };
                (4, "memorial", piece, true)
            }
            (_, _, Some("hunting_stand")) => {
                let covered = match t("shelter") {
                    Some("yes") => true,
                    Some("no") => false,
                    _ => roll(uid, 10) < 0.5,
                };
                // The seat's height (tagged, or hashed), and the rail or cabin over it.
                let seat = t("height")
                    .and_then(|h| h.trim_end_matches(" m").trim().parse::<f64>().ok())
                    .filter(|h| (2.0..=10.0).contains(h))
                    .unwrap_or_else(|| tall(uid, 3, 3.0, 4.5));
                let top = if covered { 2.0 } else { 1.1 };
                let piece = Piece::new(thing::HUNTING_STAND, u8::from(covered), seat + top);
                (5, "hunting stand", piece, true)
            }
            _ => continue,
        };
        let facing = if what == "hunting stand" {
            Facing::Open
        } else {
            front_of(tags, uid)
        };
        let fallback = (what == "chapel").then(|| {
            vec![Piece::new(
                thing::SHRINE,
                u8::from(roll(uid, 8) < 0.3),
                tall(uid, 3, 2.2, 2.8),
            )]
        });
        objects.push((
            order,
            Object {
                id,
                what,
                at,
                pieces: vec![piece],
                fallback,
                side: None,
                facing,
                roads,
            },
        ));
    }
    // Shelters, stops, then the rest; each kind by id.
    objects.sort_by_key(|(order, o)| (*order, o.id));
    let mut out = Wayside {
        things: Vec::new(),
        dropped: Vec::new(),
        counts: BTreeMap::new(),
        skipped,
        moved: BTreeMap::new(),
        farthest: 0.0,
    };
    for (_, o) in objects {
        if !(placer.inside)(o.at) {
            *out.skipped.entry("off the map's chunks").or_default() += 1;
            continue;
        }
        let mut result = placer.place(o.at, &o.pieces, o.side, o.facing, o.roads);
        if let (Err(_), Some(fewer)) = (&result, &o.fallback) {
            result = placer.place(o.at, fewer, o.side, o.facing, o.roads);
        }
        out.record(o.what, o.id, o.at, result);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gardens::House;

    fn road(points: &[Point], width: f64, first: i64) -> Road {
        let way: Vec<(i64, Point)> = (points.iter().enumerate())
            .map(|(i, &p)| (first + i as i64, p))
            .collect();
        let mut road = Road::new(RoadKind::Asphalt, width, false, &way);
        road.widths = vec![width; road.points.len()];
        road
    }

    /// A cross mapped on a road moves to the verge on its side, `OFF_ROAD` off the edge,
    /// and faces the road; one in a field stays where it's mapped; one in a house finds
    /// the nearest place out of it; a stop's shelter and sign stand side by side.
    #[test]
    fn objects_keep_off_the_road_and_face_it() {
        let roads = [road(&[(-100.0, 0.0), (100.0, 0.0)], 6.0, 1)];
        let outline = [(30.0, 20.0), (40.0, 20.0), (40.0, 30.0), (30.0, 30.0)];
        let houses = [House {
            id: 7,
            age: 0,
            outline: &outline,
            kind: 0,
            may: true,
            front: None,
        }];
        let land = |_: Point| class::MEADOW;
        let map = Map::new(&houses, &roads, &[false], &[], &[], &land);
        let inside = |_: Point| true;
        let races = [(-60.0, 0.0)];
        let mut placer = Placer::new(&map, &[], &[], &races, &inside);
        let piece = Piece::new(thing::CROSS, 0, 3.0);
        let facing = Facing::Front((1.0, 0.0));
        // On the road, a little to the south (+z).
        let (on, moved) = placer
            .place((0.0, 1.0), &[piece], None, facing, true)
            .unwrap();
        assert_eq!(moved, Some("a road or path"));
        let t = on[0];
        let w = thing::BOX[thing::CROSS as usize][1];
        assert!(t.at.1 >= 3.0 + OFF_ROAD + w - 1e-9, "{t:?}");
        assert!(t.at.1 < 3.0 + OFF_ROAD + w + 1.0, "{t:?}");
        // Its front (the axis's perp) faces the road (-z).
        let front = perp((t.angle.cos(), t.angle.sin()));
        assert!(front.1 < -0.99, "{front:?}");
        // In the field it stays.
        let (field, moved) = placer
            .place((0.0, -40.0), &[piece], None, facing, true)
            .unwrap();
        assert!(moved.is_none());
        assert_eq!(field[0].at, (0.0, -40.0));
        // In the house's corner it moves out of it.
        let (out, moved) = placer
            .place((31.0, 21.0), &[piece], None, facing, true)
            .unwrap();
        assert!(moved.is_some() && map.house_at(out[0].at, 0.0, |_| false).is_none());
        // By the race's grid: moved off it.
        let (by_race, _) = placer
            .place((-60.0, 6.0), &[piece], None, facing, true)
            .unwrap();
        let p = by_race[0].at;
        assert!((p.0 + 60.0).hypot(p.1) >= RACE, "{p:?}");
        // Hemmed in by houses all round: dropped.
        assert!(
            placer
                .place((35.0, 25.0), &[piece], None, facing, false)
                .is_err()
        );
        // A stop with its shelter, its node on the road: on the side given.
        let shelter = Piece::new(thing::BUS_SHELTER, 2, 2.5);
        let sign = Piece::new(thing::BUS_SIGN, 0, 2.7).at(2.4, 0.5);
        let (stop, _) = placer
            .place(
                (50.0, 0.0),
                &[shelter, sign],
                Some((0.0, -1.0)),
                facing,
                true,
            )
            .unwrap();
        assert!(stop.iter().all(|t| t.at.1 < -3.0 - OFF_ROAD), "{stop:?}");
        for t in &stop {
            assert!(placer.why_not(t).is_some(), "taken");
        }
        // Clear of each other.
        let (a, b) = (stop[0].at, stop[1].at);
        let reach =
            thing::REACH[thing::BUS_SHELTER as usize] + thing::REACH[thing::BUS_SIGN as usize];
        assert!((a.0 - b.0).hypot(a.1 - b.1) >= reach, "{stop:?}");
    }
}
