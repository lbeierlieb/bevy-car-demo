//! Farmyards closed towards the street the Franconian way, in the old village centres: a
//! masonry wall from the house to the barn (or the neighbour's house) with a wide wooden
//! yard gate between two posts, and here and there a small door beside it.
//!
//! - **Where**: on a traced parcel (`yards.rs`) with a home of an old age (`ages.rs`) and a
//!   barn, wherever its line along the street leaves a gap between two buildings that's
//!   narrow enough to have been closed (`GAP`): from wall to wall along the property line, or
//!   set back from it as far as the plots' distance rules ask (`SET_BACK`). A yard with no such
//!   gap may have one from a building to the property's corner, a post there. Wider gaps
//!   stay open.
//! - **Not** across a mapped way, drive or path to a door, before a church, a shop, a fire
//!   station or on their parcels, by a parking lot, an event's place or a shop's marker
//!   (`KEEP_OFF`), near a junction (`JUNCTION`) or in a sign's view, nor where something
//!   mapped or the survey's trees and hedges stand.
//! - **The gate** (`GATE` wide between its posts) goes where a car can drive straight in,
//!   `STRAIGHT` at least, hard ground first; where it can't, there's no wall either. Most
//!   stand open, their leaves swung inwards. `SHUT` of those are shut whose yard holds no
//!   drive, garage or parked car (`format::parked`). Where the way in is
//!   grass there was no gate.
//! - All of it is fences of kinds of their own (`FenceKind::YardWall` to `Leaf`), solid as
//!   any; each knows its house and barn (`Fence::home`), whose colours the game gives it.
//!   They stay whole: the borders, lanterns and things keep off them.

use std::collections::{BTreeMap, HashMap};

use crate::Point;
use crate::fences::{Fence, FenceKind, Home};
use crate::format::looks;
use crate::gardens::{Index, roll};
use crate::geometry::{add, along, dot, inside, scale, to_segment};
use crate::houses::{BARN, CARPORT, CHURCH, FIRE_STATION, GARAGE, HALL, HOUSE, PLAIN};
use crate::plots::{CORNER_ROOM, Drive, Map, hard};
use crate::yards::Yards;

/// The gaps closed (m, from wall to wall).
const GAP: std::ops::RangeInclusive<f64> = 3.8..=18.0;
/// A building this near the property line closes it there (m).
const AT_LINE: f64 = 2.4;
/// The line between two buildings is off a straight one this much at most (m).
const STRAIGHT_LINE: f64 = 0.8;
/// The wall stands this far behind the line at most (m), in steps of `SET_BACK_STEP`.
const SET_BACK: f64 = 2.75;
const SET_BACK_STEP: f64 = 0.25;
/// The gate between its posts (m), narrower in a narrow gap but not under the least; a post's
/// side; the small door.
const GATE: f64 = 3.7;
const GATE_LEAST: f64 = 2.8;
const POST: f64 = crate::format::fence::THICK[FenceKind::Post as usize];
const DOOR: f64 = 1.0;
/// The share of gates with one beside them, where there's room.
const DOORS: f64 = 0.45;
/// The share of the gates that may be shut that are.
const SHUT: f64 = 0.7;
/// The walls' height (m), up to `WALL_MORE` more by hash; how far the posts stand over them;
/// how thick they are.
const WALL: f64 = 1.9;
const WALL_MORE: f64 = 0.35;
const POST_OVER: f64 = 0.35;
const THICK: f64 = crate::format::fence::THICK[FenceKind::YardWall as usize];
/// A car gets this far straight in through a gate at least (m), and is looked at this far.
const STRAIGHT: f64 = 6.0;
const LOOKED: f64 = 10.0;
/// A street runs this near before a gate (m).
const TO_STREET: f64 = 12.0;
/// No wall this near another street than the one before it (m).
const JUNCTION: f64 = 6.0;
/// From a property's corner a wall goes on to the neighbour's house this near it (m).
const PAST_CORNER: f64 = 2.5;
/// None this near a shop's or event's marker, a race's grid or checkpoint (m).
const KEEP_OFF: f64 = 9.0;
/// A barn is this big at least (m²).
const BARN_LEAST: f64 = 45.0;
/// An open leaf leans this far out of the way (radians), the first that has room.
const LEAN: [f64; 3] = [0.25, 0.12, 0.0];
/// Room an open leaf keeps to a building (m).
const LEAF_ROOM: f64 = 0.2;

/// A building's or a part's footprint as drawn, for these rules.
pub struct Built<'a> {
    pub ring: &'a [Point],
    /// `houses`' kind.
    pub kind: u8,
    /// Its building's id and (a home's) age.
    pub id: u64,
    pub age: u8,
    pub core: bool,
}

/// What a wall keeps off, beside the map's.
pub struct Around<'a> {
    pub drives: &'a [Drive],
    /// Things placed, trees' trunks: their middles and reach.
    pub standing: &'a [(Point, f64)],
    /// The survey's hedges and walls.
    pub real: &'a [Fence],
    /// The signs' views.
    pub views: &'a [Vec<Point>],
    /// Shops, events, races.
    pub places: &'a [Point],
    pub lot: &'a dyn Fn(Point) -> bool,
}

/// A yard's closed front.
pub struct Closed {
    pub fences: Vec<Fence>,
    /// Its gate's middle, the way in (unit), whether it's shut.
    pub gate: Point,
    pub inward: Point,
    pub shut: bool,
}

impl Closed {
    /// The ground a car takes through the gate, for what's placed after: points along it.
    pub fn approach(&self) -> impl Iterator<Item = Point> + '_ {
        (-4..=4).map(|k| add(self.gate, scale(self.inward, f64::from(k) * 1.5)))
    }

    /// The same as a line as wide as the gate, for the borders to yield to.
    pub fn way_line(&self) -> Fence {
        Fence {
            points: vec![
                add(self.gate, scale(self.inward, -6.0)),
                add(self.gate, scale(self.inward, STRAIGHT)),
            ],
            width: GATE,
            ..self.fences[0].clone()
        }
    }

    /// The same as an outline.
    pub fn way_in(&self) -> Vec<Point> {
        let (n, half) = (self.inward, GATE / 2.0 + 0.4);
        let side = scale((-n.1, n.0), half);
        let (a, b) = (
            add(self.gate, scale(n, -6.0)),
            add(self.gate, scale(n, STRAIGHT)),
        );
        vec![
            add(a, side),
            add(b, side),
            add(b, scale(side, -1.0)),
            add(a, scale(side, -1.0)),
        ]
    }
}

/// How many gaps were looked at and why those left open were.
pub type Told = BTreeMap<&'static str, usize>;

/// A property line's stretch between two buildings.
struct Gap {
    a: Point,
    b: Point,
    /// Whether each end is the property's corner, not a building.
    corner: [bool; 2],
}

/// The yards' closed fronts.
pub fn closed(map: &Map, yards: &Yards, built: &[Built], around: &Around) -> (Vec<Closed>, Told) {
    let mut told = Told::new();
    let index = Index::new((built.iter().enumerate()).map(|(k, b)| (k, b.ring, true)));
    let real =
        Index::new((around.real.iter().enumerate()).map(|(k, f)| (k, f.points.as_slice(), false)));
    // What stands on every yard.
    let mut on: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (k, b) in built.iter().enumerate() {
        if let Some(y) = yards.under(b.ring) {
            on.entry(y).or_default().push(k);
        }
    }
    let mut standing: HashMap<(i64, i64), Vec<(Point, f64)>> = HashMap::new();
    for &(p, reach) in around.standing {
        standing.entry(square(p)).or_default().push((p, reach));
    }
    let site = Site {
        map,
        yards,
        built,
        index: &index,
        real: &real,
        around,
        standing,
    };
    let mut out = Vec::new();
    let fronts = yards.fronts();
    for (&yard, on) in &on {
        let area = |k: usize| crate::geometry::area(built[k].ring);
        let of = |kinds: &[u8]| on.iter().any(|&k| kinds.contains(&built[k].kind));
        let home = (on.iter().copied())
            .filter(|&k| {
                built[k].kind == HOUSE && matches!(built[k].age, looks::OLD | looks::TIMBERED)
            })
            .max_by(|&a, &b| area(a).total_cmp(&area(b)));
        let barn = (on.iter().copied())
            .filter(|&k| built[k].kind == BARN && area(k) >= BARN_LEAST)
            .max_by(|&a, &b| area(a).total_cmp(&area(b)));
        let (Some(home), Some(barn), Some(fronts)) = (home, barn, fronts.get(&yard)) else {
            continue;
        };
        *told.entry("old farmyards at a street").or_default() += 1;
        if of(&[CHURCH, FIRE_STATION, PLAIN]) {
            *told.entry("a church, shop or fire station").or_default() += 1;
            continue;
        }
        // No gate is shut on what a car goes to.
        let busy = of(&[GARAGE, CARPORT, HALL])
            || (on.iter())
                .any(|&k| built[k].kind == BARN && crate::format::parked::farm(built[k].id))
            || (around.drives.iter())
                .any(|d| d.kind != crate::plots::DriveKind::Path && yards.at(d.end) == Some(yard));
        let of = Home {
            house: built[home].id,
            barn: built[barn].id,
            age: built[home].age,
            core: built[home].core,
        };
        // Between two buildings first; from one to the property's corner only where there's
        // no such gap to close.
        let mut gaps: Vec<Gap> = fronts.iter().flat_map(|l| site.gaps(l)).collect();
        gaps.sort_by_key(|g| g.corner != [false; 2]);
        let mut any = false;
        for gap in gaps {
            if any && gap.corner != [false; 2] {
                break;
            }
            match site.close(&gap, yard, of, busy) {
                Ok(closed) => {
                    any = true;
                    *told.entry("closed").or_default() += 1;
                    out.push(closed);
                }
                Err(why) => *told.entry(why).or_default() += 1,
            }
        }
    }
    // (Two yards' gates never stand in each other's way: the first stays.)
    let mut kept: Vec<Closed> = Vec::new();
    for c in out {
        let clash =
            (kept.iter()).any(|k| (k.gate.0 - c.gate.0).hypot(k.gate.1 - c.gate.1) < 2.0 * GATE);
        if clash {
            *told.entry("another gate beside").or_default() += 1;
        } else {
            kept.push(c);
        }
    }
    (kept, told)
}

/// The squares `Site::standing` goes by (m), wider than anything's reach and room.
const SQUARE: f64 = 8.0;

fn square(p: Point) -> (i64, i64) {
    ((p.0 / SQUARE).floor() as i64, (p.1 / SQUARE).floor() as i64)
}

struct Site<'a> {
    map: &'a Map<'a>,
    yards: &'a Yards,
    built: &'a [Built<'a>],
    index: &'a Index,
    real: &'a Index,
    around: &'a Around<'a>,
    /// `Around::standing` by squares.
    standing: HashMap<(i64, i64), Vec<(Point, f64)>>,
}

impl Site<'_> {
    /// Whether a building stands at `p` or within `room` of it.
    fn built(&self, p: Point, room: f64) -> bool {
        (self.index.near(p).iter()).any(|&(k, i)| {
            let r = self.built[k].ring;
            inside(r, p) || to_segment(p, r[i], r[(i + 1) % r.len()]) < room
        })
    }

    /// The gaps between the buildings along a yard's front line.
    fn gaps(&self, line: &[Point]) -> Vec<Gap> {
        let points = along(line, 0.25);
        let at: Vec<bool> = points.iter().map(|&p| self.built(p, AT_LINE)).collect();
        // (Past its ends, where the neighbour's house stands at the corner.)
        let beyond = |from: usize, to: usize| {
            let (a, b) = (points[from], points[to]);
            let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
            self.built(add(b, scale((b.0 - a.0, b.1 - a.1), 1.0 / l)), AT_LINE)
        };
        let n = points.len();
        let mut out = Vec::new();
        let mut i = 0;
        while i < n {
            if at[i] {
                i += 1;
                continue;
            }
            let from = i;
            while i < n && !at[i] {
                i += 1;
            }
            let (a, b) = (from.saturating_sub(1), i.min(n - 1));
            let few = 4.min(n - 1);
            let starts = from > 0 || beyond(few, 0);
            let ends = i < n || beyond(n - 1 - few, n - 1);
            let off = (points[a..=b].iter())
                .map(|&p| to_segment(p, points[a], points[b]))
                .fold(0.0, f64::max);
            if (starts || ends) && b > a && off <= STRAIGHT_LINE {
                out.push(Gap {
                    a: points[a],
                    b: points[b],
                    corner: [!starts, !ends],
                });
            }
        }
        out
    }

    /// Closes a gap in `yard`'s front, or says why not.
    fn close(&self, gap: &Gap, yard: u32, home: Home, busy: bool) -> Result<Closed, &'static str> {
        let (a, b) = (gap.a, gap.b);
        let long = (b.0 - a.0).hypot(b.1 - a.1);
        if long > *GAP.end() + 2.0 * AT_LINE {
            return Err("the gap too wide");
        }
        if long < 2.0 {
            return Err("the gap too narrow");
        }
        let u = scale((b.0 - a.0, b.1 - a.1), 1.0 / long);
        let middle = add(a, scale(u, long / 2.0));
        let left = (-u.1, u.0);
        let inward = [left, scale(left, -1.0)]
            .into_iter()
            .find(|&n| {
                self.yards.at(add(middle, scale(n, 1.5))) == Some(yard)
                    && self.yards.at(add(middle, scale(n, -1.0))) != Some(yard)
            })
            .ok_or("no telling in from out")?;
        // The street before it.
        let street = (0..=(TO_STREET / 0.25) as usize)
            .find_map(|k| {
                let p = add(middle, scale(inward, -0.25 * k as f64));
                let r = self.map.road_at(p, 0.0, usize::MAX)?;
                let road = &self.map.roads[r];
                (road.drivable() && !road.path && !road.raised && !road.aisle).then_some(r)
            })
            .ok_or("no street before it")?;
        let mut why = "too near the road";
        let steps = (SET_BACK / SET_BACK_STEP) as usize;
        for k in 0..=steps {
            let origin = add(middle, scale(inward, k as f64 * SET_BACK_STEP));
            match self.wall(
                origin,
                u,
                inward,
                street,
                (long / 2.0, gap.corner),
                (home, busy),
            ) {
                Ok(closed) => return Ok(closed),
                Err(w) => why = w,
            }
        }
        Err(why)
    }

    /// The wall through `origin` along `u`.
    fn wall(
        &self,
        origin: Point,
        u: Point,
        inward: Point,
        street: usize,
        (line, corner): (f64, [bool; 2]),
        (home, busy): (Home, bool),
    ) -> Result<Closed, &'static str> {
        let at = |s: f64, d: f64| add(add(origin, scale(u, s)), scale(inward, d));
        // To the walls either side.
        let face = |sign: f64| {
            (0..=(GAP.end() / 0.05) as usize)
                .map(|k| 0.05 * k as f64)
                .find(|&s| self.built(at(sign * s, 0.0), 0.0))
        };
        // (To the neighbour's house where it's near the corner, else to a post there.)
        let mut post_at = [false; 2];
        let mut side = |k: usize| {
            let found = face([-1.0, 1.0][k]);
            if corner[k] && found.is_none_or(|s| s > line + PAST_CORNER) {
                post_at[k] = true;
                return Some(line - 0.1);
            }
            found
        };
        let (Some(l), Some(r)) = (side(0), side(1)) else {
            return Err("no walls to join it to");
        };
        let (lo, hi) = (-l, r);
        if hi - lo > *GAP.end() {
            return Err("the gap too wide");
        }
        if hi - lo < *GAP.start() {
            return Err("the gap too narrow");
        }
        let n = ((hi - lo) / 0.25).ceil() as usize;
        for k in 0..=n {
            let p = at(lo + (hi - lo) * k as f64 / n as f64, 0.0);
            self.stands(p, street)?;
        }
        // The gate: where a drive crosses there, else the best place.
        let wide = GATE.min(hi - lo - 2.0 * POST);
        if wide < GATE_LEAST {
            return Err("the gap too narrow");
        }
        let half = wide / 2.0 + POST;
        let mut crossed: Option<f64> = None;
        for d in self.around.drives {
            let (m, e) = (
                (d.mouth.0 - origin.0, d.mouth.1 - origin.1),
                (d.end.0 - origin.0, d.end.1 - origin.1),
            );
            let (dm, de) = (dot(m, inward), dot(e, inward));
            let (sm, se) = (dot(m, u), dot(e, u));
            let near = |s: f64| s > lo - d.width / 2.0 && s < hi + d.width / 2.0;
            if (dm < 0.6 && de > -0.6) || (de < 0.6 && dm > -0.6) {
                let t = if (de - dm).abs() < 1e-6 {
                    0.5
                } else {
                    (-dm / (de - dm)).clamp(0.0, 1.0)
                };
                let s = sm + (se - sm) * t;
                if near(s) {
                    if d.kind == crate::plots::DriveKind::Path || crossed.is_some() {
                        return Err("a drive or path across it");
                    }
                    crossed = Some(s);
                }
            }
        }
        let places: Vec<f64> = match crossed {
            Some(s) => vec![s.min(hi - half).max(lo + half)],
            None => {
                let steps = ((hi - lo - 2.0 * half) / 0.25).floor() as usize;
                let from = (lo + hi) / 2.0 - steps as f64 * 0.125;
                (0..=steps).map(|k| from + 0.25 * k as f64).collect()
            }
        };
        let middle = (lo + hi) / 2.0;
        let best = (places.iter())
            .filter_map(|&s| Some((self.gate(&at, s, wide)? - 0.02 * (s - middle).abs(), s)))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, s)) = best else {
            return Err("no way in for a car");
        };
        if crossed.is_some_and(|c| (c - s).abs() > 0.4) {
            return Err("a drive or path across it");
        }
        if crossed.is_none() && self.grassy(&at, s, wide) {
            return Err("grass on the way in");
        }
        let id = home.house ^ crate::gardens::point_id(at(s, 0.0));
        let shut = !busy && roll(id, 1) < SHUT;
        let height = WALL + WALL_MORE * roll(home.house, 71);
        let fence = |kind: FenceKind, height: f64, width: f64, p: Point, q: Point| Fence {
            way: 0,
            kind,
            height,
            width,
            points: vec![p, q],
            home: Some(home),
        };
        let mut fences = Vec::new();
        let (g0, g1) = (s - wide / 2.0, s + wide / 2.0);
        // The walls either side, a door in one of them; a stretch too short for a wall is the
        // post's.
        let mut door = roll(id, 2) < DOORS;
        let sides = [(g0, lo, -1.0), (g1, hi, 1.0)];
        let first = usize::from(roll(id, 3) < 0.5);
        for (gate, end, sign) in [sides[first], sides[1 - first]] {
            let room = (end - gate) * sign - POST;
            // (Into the building a little, or to the post at the corner.)
            let last = post_at[usize::from(sign > 0.0)];
            let into = end + sign * if last { -POST } else { 0.12 };
            if last && room >= 0.4 + POST {
                let (p, q) = (at(into, 0.0), at(end, 0.0));
                let kind = FenceKind::Post;
                fences.push(fence(kind, height + POST_OVER, POST, p, q));
            }
            let room = if last { room - POST } else { room };
            if room < 0.4 {
                let p = at(gate, 0.0);
                let into = if last { gate + sign * POST } else { into };
                fences.push(fence(
                    FenceKind::Post,
                    height + POST_OVER,
                    POST,
                    p,
                    at(into, 0.0),
                ));
                continue;
            }
            let post = gate + sign * POST;
            let (p, q) = (at(gate, 0.0), at(post, 0.0));
            fences.push(fence(FenceKind::Post, height + POST_OVER, POST, p, q));
            let mut from = post;
            if door && room > DOOR + 0.5 {
                door = false;
                from = post + sign * DOOR;
                let (p, q) = (at(post, 0.0), at(from, 0.0));
                fences.push(fence(FenceKind::Leaf, height - 0.05, 0.08, p, q));
            }
            fences.push(fence(
                FenceKind::YardWall,
                height,
                THICK,
                at(from, 0.0),
                at(into, 0.0),
            ));
        }
        // The leaves.
        for (hinge, sign) in [(g0, -1.0), (g1, 1.0)] {
            let from = at(hinge, 0.0);
            let to = if shut {
                at(s + sign * 0.02, 0.0)
            } else {
                let Some(lean) = self.lean(&at, hinge, sign, wide / 2.0) else {
                    return Err("no room for its leaves");
                };
                leaf_end(&at, hinge, sign, wide / 2.0, lean)
            };
            fences.push(fence(FenceKind::Leaf, height + 0.1, 0.1, from, to));
        }
        // Nothing of it on a drive or a path.
        let on_drive = fences.iter().any(|f| {
            let (a, b) = (f.points[0], f.points[1]);
            (0..=8).any(|k| {
                let p = add(a, scale((b.0 - a.0, b.1 - a.1), f64::from(k) / 8.0));
                (self.around.drives.iter())
                    .any(|d| to_segment(p, d.mouth, d.end) < d.width / 2.0 + f.width / 2.0 + 0.05)
            })
        });
        if on_drive {
            return Err("a drive or path across it");
        }
        Ok(Closed {
            fences,
            gate: at(s, 0.0),
            inward,
            shut,
        })
    }

    /// Whether grass grows on the way in, from the street's edge to where the leaves end: no
    /// gate was there.
    fn grassy(&self, at: &dyn Fn(f64, f64) -> Point, s: f64, wide: f64) -> bool {
        let mut d = 0.0;
        while d > -TO_STREET && self.map.road_at(at(s, d - 0.1), 0.0, usize::MAX).is_none() {
            d -= 0.1;
        }
        let steps = ((0.6 * wide - d) / 0.5).ceil() as usize;
        let green = (0..=steps)
            .filter(|&k| {
                let p = at(s, d + (0.6 * wide - d) * k as f64 / steps as f64);
                let class = self.yards.class(p).or_else(|| (self.map.ground)(p));
                class.is_some_and(|c| !hard(c))
            })
            .count();
        4 * green > steps
    }

    /// Whether masonry may stand at `p`.
    fn stands(&self, p: Point, street: usize) -> Result<(), &'static str> {
        let map = self.map;
        if map.near_road(p, THICK) {
            return Err("too near the road");
        }
        if map.on_corner(p, CORNER_ROOM) || map.junction_near(p, JUNCTION, street) {
            return Err("a junction");
        }
        if map.mapped(p, 1.0) || map.near_water(p, 0.8) {
            return Err("a mapped barrier or water");
        }
        if (self.around.places.iter()).any(|q| (q.0 - p.0).hypot(q.1 - p.1) < KEEP_OFF) {
            return Err("a shop, event or race");
        }
        if (self.around.lot)(p) || (self.around.views.iter()).any(|v| inside(v, p)) {
            return Err("a parking lot or a sign's view");
        }
        if self.occupied(p, 0.5) {
            return Err("something standing there");
        }
        let hedged = (self.real.near(p).iter()).any(|&(f, i)| {
            let f = &self.around.real[f];
            to_segment(p, f.points[i], f.points[i + 1]) < f.width / 2.0 + 0.8
        });
        if hedged {
            return Err("a hedge or wall of the survey's");
        }
        Ok(())
    }

    fn occupied(&self, p: Point, room: f64) -> bool {
        let (x, z) = square(p);
        (-1..=1)
            .flat_map(|j| (-1..=1).map(move |i| (x + i, z + j)))
            .filter_map(|c| self.standing.get(&c))
            .flatten()
            .any(|(q, reach)| (q.0 - p.0).hypot(q.1 - p.1) < reach + room)
    }

    /// How good a gate's place `s` is: none where a car can't come straight from the street
    /// and in, or a leaf has no room.
    fn gate(&self, at: &dyn Fn(f64, f64) -> Point, s: f64, wide: f64) -> Option<f64> {
        let free = |d: f64| {
            (-2..=2).all(|k| {
                let p = at(s + f64::from(k) * (wide / 2.0 - 0.3) / 2.0, d);
                !self.built(p, 0.0) && !self.map.mapped(p, 0.3) && !self.occupied(p, 0.3)
            })
        };
        // Out to the street.
        let mut d = 0.0;
        while self.map.road_at(at(s, d), 0.0, usize::MAX).is_none() {
            if d < -TO_STREET || !free(d) {
                return None;
            }
            d -= 0.5;
        }
        let (mut room, mut paved, mut seen) = (0.0, 0u32, 0u32);
        while room < LOOKED && free(room + 0.5) {
            room += 0.5;
            let p = at(s, room);
            if let Some(c) = self.yards.class(p).or_else(|| (self.map.ground)(p)) {
                seen += 1;
                paved += u32::from(hard(c));
            }
        }
        if room < STRAIGHT {
            return None;
        }
        for (hinge, sign) in [(s - wide / 2.0, -1.0), (s + wide / 2.0, 1.0)] {
            self.lean(at, hinge, sign, wide / 2.0)?;
        }
        Some(room / LOOKED + f64::from(paved) / f64::from(seen.max(1)))
    }

    /// How far an open leaf leans.
    fn lean(
        &self,
        at: &dyn Fn(f64, f64) -> Point,
        hinge: f64,
        sign: f64,
        long: f64,
    ) -> Option<f64> {
        LEAN.into_iter().find(|&lean| {
            let (a, b) = (at(hinge, 0.0), leaf_end(at, hinge, sign, long, lean));
            (1..=6).all(|k| {
                let p = add(a, scale((b.0 - a.0, b.1 - a.1), f64::from(k) / 6.0));
                !self.built(p, LEAF_ROOM) && !self.map.mapped(p, 0.3) && !self.occupied(p, 0.2)
            })
        })
    }
}

/// Where a leaf hung at `hinge` ends, swung open.
fn leaf_end(at: &dyn Fn(f64, f64) -> Point, hinge: f64, sign: f64, long: f64, lean: f64) -> Point {
    at(hinge + sign * long * lean.sin(), long * lean.cos())
}

/// The places of an events' or shops' file (`kind x z heading name`), and the races' points.
pub fn markers(text: &str) -> Vec<Point> {
    (text.lines())
        .filter_map(|line| {
            let words: Vec<&str> = line.split('#').next()?.split_whitespace().collect();
            let number = |k: usize| words.get(k)?.parse::<f64>().ok();
            match number(0) {
                Some(x) => Some((x, number(1)?)),
                None => Some((number(1)?, number(2)?)),
            }
        })
        .collect()
}

/// The villages' yards closed, for the log.
pub fn summary(closed: &[Closed], told: &Told) -> String {
    let shut = closed.iter().filter(|c| c.shut).count();
    let why: Vec<String> = told.iter().map(|(k, n)| format!("{k}: {n}")).collect();
    format!(
        "closed yards: {} fronts, {shut} with their gate shut ({})",
        closed.len(),
        why.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::class;
    use crate::gardens::House;
    use crate::parcels::{Line, Parcels};
    use crate::plots::DriveKind;
    use crate::roads::{Road, RoadKind};

    fn rect(x0: f64, z0: f64, x1: f64, z1: f64) -> Vec<Point> {
        vec![(x0, z0), (x1, z0), (x1, z1), (x0, z1)]
    }

    /// A street along x (its parcel from z 100 to 108, its carriageway 5 m wide) and south of
    /// it a yard 40 m wide with an old house and a barn at the street, 8 m apart.
    fn with<'a>(
        house: &[Point],
        age: u8,
        change: impl FnOnce(&mut Around<'a>),
    ) -> (Vec<Closed>, Told) {
        let barn = rect(118.0, 108.4, 139.8, 126.0);
        let line = |a: Point, b: Point, sides| Line {
            points: vec![a, b],
            sides,
        };
        let of = |p: Point| match p {
            (x, _) if !(100.0..140.0).contains(&x) => 0,
            (_, z) if (100.0..108.0).contains(&z) => 1,
            (_, z) if (108.0..145.0).contains(&z) => 2,
            _ => 0,
        };
        let lines = vec![
            line((100.0, 100.0), (140.0, 100.0), [0, 1]),
            line((100.0, 108.0), (140.0, 108.0), [1, 2]),
            line((100.0, 145.0), (140.0, 145.0), [0, 2]),
            line((100.0, 108.0), (100.0, 145.0), [0, 2]),
            line((140.0, 108.0), (140.0, 145.0), [0, 2]),
        ];
        let way: Vec<(i64, Point)> = (0..=150)
            .map(|k| (k + 1, (50.0 + k as f64, 104.0)))
            .collect();
        let roads = [Road::new(RoadKind::Asphalt, 5.0, false, &way)];
        let houses = [House {
            shop: false,
            id: 1,
            age,
            outline: house,
            kind: HOUSE,
            may: true,
            front: Some((0.0, -1.0)),
        }];
        let land = |_: Point| class::RESIDENTIAL;
        let map = Map::new(&houses, &roads, &[false], &[], &[], &land);
        let yards = crate::plots::yards(&map, Parcels::drawn(5, of, lines, &[1]));
        let built =
            [(house, HOUSE, 1, age), (barn.as_slice(), BARN, 2, 0)].map(|(ring, kind, id, age)| {
                Built {
                    ring,
                    kind,
                    id,
                    age,
                    core: true,
                }
            });
        let mut around = Around {
            drives: &[],
            standing: &[],
            real: &[],
            views: &[],
            places: &[],
            lot: &|_| false,
        };
        change(&mut around);
        closed(&map, &yards, &built, &around)
    }

    fn old() -> Vec<Point> {
        rect(100.4, 108.3, 110.0, 120.0)
    }

    /// The gap is closed from wall to wall, off the road, with a gate a car gets through.
    #[test]
    fn a_wall_joins_the_house_to_the_barn() {
        let (made, told) = with(&old(), looks::OLD, |_| {});
        assert_eq!(made.len(), 1, "{told:?}");
        let c = &made[0];
        assert!(c.inward.1 > 0.99);
        let of = |kind| c.fences.iter().filter(move |f| f.kind == kind);
        assert_eq!(of(FenceKind::Post).count(), 2);
        assert!(of(FenceKind::YardWall).count() >= 1);
        assert_eq!(of(FenceKind::Leaf).filter(|f| f.width > 0.09).count(), 2);
        let masonry: Vec<Point> = (c.fences.iter())
            .filter(|f| f.kind != FenceKind::Leaf)
            .flat_map(|f| f.points.iter().copied())
            .collect();
        // (The carriageway's edge is at z 106.5.)
        assert!(masonry.iter().all(|p| p.1 > 106.5 + 1.8 && p.1 < 111.0));
        let ends = masonry
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
        assert!(ends.0 < 110.0 && ends.1 > 118.0, "{ends:?}");
        for p in masonry {
            assert!((p.0 - c.gate.0).abs() > GATE_LEAST / 2.0 - 1e-9);
        }
        assert!(
            c.fences
                .iter()
                .all(|f| f.home.is_some_and(|h| h.house == 1 && h.barn == 2))
        );
    }

    /// None at a newer home's, a shop, a cross in the way,
    /// across a path to a door.
    #[test]
    fn a_yard_stays_open_where_a_wall_has_no_place() {
        assert_eq!(with(&old(), looks::POSTWAR, |_| {}).0.len(), 0);
        let shop = [(114.0, 105.0)];
        assert_eq!(with(&old(), looks::OLD, |a| a.places = &shop).0.len(), 0);
        let cross = [((111.0, 109.5), 1.6)];
        assert_eq!(with(&old(), looks::OLD, |a| a.standing = &cross).0.len(), 0);
        let path = [Drive {
            house: 0,
            kind: DriveKind::Path,
            mouth: (112.0, 108.0),
            end: (110.0, 115.0),
            width: 1.2,
        }];
        assert_eq!(with(&old(), looks::OLD, |a| a.drives = &path).0.len(), 0);
    }

    /// A drive through the gap goes through the gate, which stands open.
    #[test]
    fn a_drive_goes_through_the_gate() {
        let drive = [Drive {
            house: 0,
            kind: DriveKind::Concrete,
            mouth: (113.2, 106.5),
            end: (113.2, 120.0),
            width: 2.6,
        }];
        let (made, told) = with(&old(), looks::OLD, |a| a.drives = &drive);
        assert_eq!(made.len(), 1, "{told:?}");
        assert!((made[0].gate.0 - 113.2).abs() < 0.41, "{:?}", made[0].gate);
        assert!(!made[0].shut);
    }

    #[test]
    fn the_lists_places_are_read() {
        let text = "# a shop\nrace 10 -20.5 90 The Loop 2\n  1.5 2.5\ngrid 3 4 180\nsells x*\n";
        assert_eq!(markers(text), [(10.0, -20.5), (1.5, 2.5), (3.0, 4.0)]);
    }
}
