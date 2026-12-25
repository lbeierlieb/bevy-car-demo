//! Signs by the roads (`thing::PLACE_SIGN`, `thing::ROAD_SIGN`), each on the right as
//! driven, facing the traffic it's for, off the road as the wayside's objects are
//! (`Placer`), its pole's place along the road moved a little where it doesn't fit.
//! - **Place-name signs**: OSM's (`traffic_sign=city_limit`, `name`; two of a name within
//!   `SAME` are one), and where a road of class primary to unclassified leaves a village's
//!   built-up ground (`Houses::built`) with none of its name within `ENTRANCE`, one by rule.
//!   Coming in is the way with more houses ahead, else towards the place's node. What stands
//!   on one (`Board`): the name, the municipality unless it's its main place, the district
//!   (`is_in:*` of the place's node, `detail.rs`), and behind it the next place's name out
//!   along the roads and how far its sign is.
//! - **Give way and stop**: at the map's lines (what the traffic goes by too:
//!   `traffic/junctions.rs`), none at lights. No side street gets one by rule.
//! - **Priority road**: in a village, on the bigger roads into a junction where another
//!   leg got a give-way or stop sign, at most every `PRIORITY_APART`.
//! - **30 zone**: where a street of `maxspeed=30` narrow enough that the game's limit is
//!   30 too (`ZONE_WIDTH`) leaves a road that isn't one.
//! - **Dead end**: at the mouth of a street that ends where no other way of the map goes
//!   on, not even a path (`DEAD_END` long, `DEAD_ENDS_APART`).
//! - **Parking**: by the road at a public `amenity=parking` of some size.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

use crate::format::thing::{self, road_sign};
use crate::gardens::{add, dot, scale};
use crate::osm::{Osm, Tags};
use crate::plots::{Map, OFF_ROAD};
use crate::roads::{self, JunctionLine, Road, RoadKind};
use crate::things::Thing;
use crate::wayside::{Placer, Wayside, axis_facing, perp, road_by};
use crate::{Frame, Point};

/// Signs of one name this near each other on the map are one's front and back (m).
const SAME: f64 = 60.0;
/// A village's entrance with a sign of its name this near has its own (m).
const ENTRANCE: f64 = 450.0;
/// Built-up: this many houses within this far (m), as the game's speed limits have it.
const BUILT: f64 = 90.0;
const BUILT_HOUSES: usize = 8;
/// The next place is looked for this far (m).
const NEXT: f64 = 9000.0;
/// A junction this near a place's node is in it (m).
const PLACE_NEAR: f64 = 150.0;
/// A line this near a junction (m along the road) is that junction's.
const LINE_REACH: f64 = 28.0;
const PRIORITY_APART: f64 = 300.0;
/// The game's limit is 30 on built-up roads narrower than this (m).
const ZONE_WIDTH: f64 = 5.4;
const ZONES_APART: f64 = 70.0;
/// A dead end's street this long gets its sign (m).
const DEAD_END: std::ops::Range<f64> = 90.0..450.0;
const DEAD_ENDS_APART: f64 = 160.0;
/// Parking lots of this many m² at least, one sign within this far (m).
const LOT: f64 = 350.0;
const LOTS_APART: f64 = 150.0;

/// What stands on a place-name sign (the game's `Board`).
pub struct Board {
    pub at: Point,
    pub name: String,
    pub municipality: String,
    pub district: String,
    pub next: String,
    pub km: u8,
}

pub struct Signs {
    pub wayside: Wayside,
    pub boards: Vec<Board>,
    /// The ground before each sign its readers look across: no trees or hedges there.
    pub views: Vec<Vec<Point>>,
}

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// A place of the map: a town, village or hamlet's node.
pub struct Place {
    pub name: String,
    pub at: Point,
    pub hamlet: bool,
    pub municipality: String,
    pub district: String,
}

/// The map's places, by their nodes' ids.
pub fn places(osm: &Osm, frame: &Frame) -> Vec<Place> {
    let mut out: Vec<(i64, Place)> = (osm.nodes.iter())
        .filter(|(_, n)| !n.meta.deleted())
        .filter_map(|(&id, n)| {
            let tag = |k: &str| n.meta.tags.get(k).cloned();
            let place = tag("place")?;
            if !matches!(place.as_str(), "town" | "village" | "hamlet") {
                return None;
            }
            Some((
                id,
                Place {
                    name: tag("name")?,
                    at: frame.to_local(n.lat, n.lon),
                    hamlet: place == "hamlet",
                    municipality: tag("is_in:municipality").unwrap_or_default(),
                    district: tag("is_in:county").unwrap_or_default(),
                },
            ))
        })
        .collect();
    out.sort_by_key(|p| p.0);
    out.into_iter().map(|p| p.1).collect()
}

/// The houses' middles by cell.
pub struct Houses(HashMap<(i64, i64), Vec<Point>>);

impl Houses {
    pub fn new(map: &Map) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<Point>> = HashMap::new();
        for h in map.houses {
            let n = h.outline.len().max(1) as f64;
            let m = (h.outline.iter()).fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
            cells.entry(Self::cell(m)).or_default().push(m);
        }
        Self(cells)
    }

    fn cell(p: Point) -> (i64, i64) {
        ((p.0 / BUILT).floor() as i64, (p.1 / BUILT).floor() as i64)
    }

    /// How many stand within `BUILT` of `p`.
    pub fn count(&self, p: Point) -> usize {
        let (cx, cz) = Self::cell(p);
        (cx - 1..=cx + 1)
            .flat_map(|x| (cz - 1..=cz + 1).map(move |z| (x, z)))
            .flat_map(|c| self.0.get(&c).into_iter().flatten())
            .filter(|&&q| distance(p, q) < BUILT)
            .count()
    }

    pub fn built(&self, p: Point) -> bool {
        self.count(p) >= BUILT_HOUSES
    }
}

/// The roads for cars as a net: where along each its points are, which meet at a node.
pub struct Net<'a> {
    pub roads: &'a [Road],
    along: Vec<Vec<f64>>,
    at_node: BTreeMap<i64, Vec<(usize, usize)>>,
}

/// A road for cars (the traffic's: no service roads or tracks).
fn street(road: &Road) -> bool {
    road.drivable()
        && !matches!(road.kind, RoadKind::Water | RoadKind::Ballast)
        && !road.path
        && !road.raised
        && !road.aisle
        && road.points.len() > 1
        && (1..=7).contains(&road.facts.class)
}

impl<'a> Net<'a> {
    pub fn new(roads: &'a [Road]) -> Self {
        let mut at_node: BTreeMap<i64, Vec<(usize, usize)>> = BTreeMap::new();
        let mut along = Vec::new();
        for (r, road) in roads.iter().enumerate() {
            let mut a = vec![0.0];
            for w in road.points.windows(2) {
                a.push(a[a.len() - 1] + distance(w[0], w[1]));
            }
            along.push(a);
            if street(road) {
                for (i, node) in road.nodes.iter().enumerate() {
                    if let Some(n) = node {
                        at_node.entry(*n).or_default().push((r, i));
                    }
                }
            }
        }
        Self {
            roads,
            along,
            at_node,
        }
    }

    pub fn length(&self, r: usize) -> f64 {
        *self.along[r].last().unwrap_or(&0.0)
    }

    /// The centreline `t` along a road, its direction there and its half width.
    pub fn at(&self, r: usize, t: f64) -> (Point, Point, f64) {
        let (road, along) = (&self.roads[r], &self.along[r]);
        let i = along.partition_point(|&a| a <= t).clamp(1, along.len() - 1) - 1;
        let (a, b) = (road.points[i], road.points[i + 1]);
        let len = (along[i + 1] - along[i]).max(1e-9);
        let f = ((t - along[i]) / len).clamp(0.0, 1.0);
        let d = (b.0 - a.0, b.1 - a.1);
        (
            add(a, scale(d, f)),
            scale(d, 1.0 / len),
            (road.widths[i] + (road.widths[i + 1] - road.widths[i]) * f) / 2.0,
        )
    }

    /// Where along a road the point nearest to `p` is.
    fn along(&self, r: usize, p: Point) -> f64 {
        let points = &self.roads[r].points;
        let mut best = (f64::MAX, 0.0);
        for (i, w) in points.windows(2).enumerate() {
            let d = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let f = (dot((p.0 - w[0].0, p.1 - w[0].1), d) / dot(d, d).max(1e-12)).clamp(0.0, 1.0);
            let off = distance(p, add(w[0], scale(d, f)));
            if off < best.0 {
                best = (off, self.along[r][i] + f * dot(d, d).sqrt());
            }
        }
        best.1
    }

    /// The ways out of a node: the road, the point it's at, and which way along it (±1).
    fn arms(&self, node: i64) -> Vec<(usize, usize, f64)> {
        let mut out = Vec::new();
        for &(r, i) in self.at_node.get(&node).into_iter().flatten() {
            if i > 0 {
                out.push((r, i, -1.0));
            }
            if i + 1 < self.roads[r].points.len() {
                out.push((r, i, 1.0));
            }
        }
        out
    }

    /// The next junction going `way` (±1) along road `r` from `t`: its node, how far, and
    /// the road and way it's come into along. `None`: a dead end or the map's.
    fn junction(&self, r: usize, t: f64, way: f64) -> Option<(i64, f64, usize, f64)> {
        let (mut r, mut t, mut way, mut gone) = (r, t, way, 0.0);
        for _ in 0..200 {
            let road = &self.roads[r];
            let next = |i: usize| -> Option<(i64, f64)> {
                let off = (self.along[r][i] - t) * way;
                Some((road.nodes[i]?, off)).filter(|_| off > 0.01)
            };
            let mut nodes: Vec<(i64, f64)> = (0..road.points.len()).filter_map(next).collect();
            nodes.sort_by(|a, b| a.1.total_cmp(&b.1));
            for &(node, off) in &nodes {
                if self.arms(node).len() >= 3 {
                    return Some((node, gone + off, r, way));
                }
            }
            // On into the road this one runs into.
            let end = if way > 0.0 { road.points.len() - 1 } else { 0 };
            let node = road.nodes[end]?;
            gone += (self.along[r][end] - t).abs();
            let on = self.arms(node).into_iter().find(|a| a.0 != r)?;
            (r, t, way) = (on.0, self.along[on.0][on.1], on.2);
        }
        None
    }

    /// How far back from `t`, for those going `way` along road `r`, its leg begins: another
    /// road's point or its own end.
    fn behind(&self, r: usize, t: f64, way: f64) -> f64 {
        let road = &self.roads[r];
        let last = road.points.len() - 1;
        let begins = |&i: &usize| {
            let node = road.nodes[i];
            i == 0 || i == last || node.is_some_and(|n| self.arms(n).iter().any(|a| a.0 != r))
        };
        let off = |i: usize| (t - self.along[r][i]) * way;
        (0..=last)
            .filter(begins)
            .map(off)
            .filter(|&off| off >= 0.0)
            .fold(f64::MAX, f64::min)
    }

    /// Whether it may be driven `way` along a road.
    fn legal(&self, r: usize, way: f64) -> bool {
        match self.roads[r].facts.oneway {
            0 => true,
            1 => way > 0.0,
            _ => way < 0.0,
        }
    }
}

/// Stands a sign for those driving `way` along road `r`, about `t` along it: the first of
/// `shifts` (m further on) where it has room by the road's right edge.
#[allow(clippy::too_many_arguments)]
fn stand(
    placer: &mut Placer,
    net: &Net,
    (r, t, way): (usize, f64, f64),
    (kind, variant): (u8, u8),
    shifts: &[f64],
) -> Option<Thing> {
    let half_box = thing::BOX[kind as usize];
    let house_room = if kind == thing::PLACE_SIGN { 2.5 } else { 1.5 };
    for &shift in shifts {
        let t = t + shift * way;
        if !(0.0..=net.length(r)).contains(&t) {
            continue;
        }
        let (centre, dir, half) = net.at(r, t);
        let dir = scale(dir, way);
        let axis = axis_facing((-dir.0, -dir.1));
        for k in 0..14 {
            let out = half + OFF_ROAD + half_box[0] + 0.05 + 0.25 * f64::from(k);
            let at = add(centre, scale(perp(dir), out));
            let thing = Thing {
                kind,
                variant,
                at,
                angle: axis.1.atan2(axis.0),
                height: half_box[2],
            };
            if placer.map.house_at(at, house_room, |_| false).is_none()
                && placer.why_not(&thing).is_none()
            {
                placer.take(&thing);
                return Some(thing);
            }
        }
    }
    None
}

/// `0, 2, -2, 4, -4 …` up to `most` (m).
fn both_ways(most: usize) -> Vec<f64> {
    (0..=most / 2)
        .flat_map(|k| [2.0 * k as f64, -2.0 * k as f64])
        .skip(1)
        .collect()
}

/// A place-name sign wanted: the name, where on which road, which way is in, whether the
/// map has it.
struct Entrance {
    name: String,
    road: usize,
    t: f64,
    way: f64,
    id: Option<i64>,
}

/// The signs, placed among what's on the map. `lines`: the map's stop and give-way lines
/// and lights; `tags`: a road's way's tags; `driven`: whether a place is where cars get to
/// (inside the edge barricades: only there are road signs).
pub fn signs<'t>(
    osm: &'t Osm,
    frame: &Frame,
    placer: &mut Placer,
    lines: &[JunctionLine],
    tags: &dyn Fn(usize) -> Option<&'t Tags>,
    driven: &dyn Fn(Point) -> bool,
) -> Signs {
    let roads = placer.map.roads;
    let net = Net::new(roads);
    let houses = Houses::new(placer.map);
    let mut out = Signs {
        wayside: Wayside::default(),
        boards: Vec::new(),
        views: Vec::new(),
    };
    place_names(osm, frame, placer, &net, &houses, &mut out);
    right_of_way(placer, &net, &houses, lines, driven, &mut out);
    zones(placer, &net, &houses, tags, driven, &mut out);
    dead_ends(osm, placer, &net, &houses, driven, &mut out);
    parking(osm, frame, placer, &net, driven, &mut out);
    for t in &out.wayside.things {
        // (Its readers come from before it, on its left.)
        let axis = (t.angle.cos(), t.angle.sin());
        let front = perp(axis);
        let long = if t.kind == thing::PLACE_SIGN {
            22.0
        } else {
            12.0
        };
        let half = thing::BOX[t.kind as usize][0] + 0.8;
        let corner = |l: f64, w: f64| add(add(t.at, scale(axis, l)), scale(front, w));
        out.views.push(vec![
            corner(-half - 0.8, -0.8),
            corner(half, -0.8),
            corner(half, long),
            corner(-half - 0.8, long),
        ]);
    }
    out
}

fn place_names(
    osm: &Osm,
    frame: &Frame,
    placer: &mut Placer,
    net: &Net,
    houses: &Houses,
    out: &mut Signs,
) {
    let roads = net.roads;
    let places = places(osm, frame);
    let inside = placer.inside;
    // More houses on over the next few hundred metres `way` along than behind; else
    // towards the place.
    let ahead = |r: usize, t: f64, way: f64| -> f64 {
        let (centre, dir, _) = net.at(r, t);
        let sum = |way: f64| -> usize {
            (1..=3)
                .map(|k| {
                    let on = t + way * 60.0 * f64::from(k);
                    let p = if (0.0..=net.length(r)).contains(&on) {
                        net.at(r, on).0
                    } else {
                        add(centre, scale(dir, way * 60.0 * f64::from(k)))
                    };
                    houses.count(p)
                })
                .sum()
        };
        sum(way) as f64 - sum(-way) as f64
    };
    let way_in = |r: usize, t: f64, name: &str| -> f64 {
        let more = ahead(r, t, 1.0);
        if more.abs() >= 12.0 {
            return more.signum();
        }
        let (centre, dir, _) = net.at(r, t);
        match places.iter().find(|p| p.name == name) {
            Some(p) => dot((p.at.0 - centre.0, p.at.1 - centre.1), dir).signum(),
            None => 1.0f64.copysign(more),
        }
    };
    let mut entrances: Vec<Entrance> = Vec::new();
    let mut mapped: Vec<(i64, String, Point)> = (osm.nodes.iter())
        .filter(|(_, n)| !n.meta.deleted())
        .filter(|(_, n)| {
            (n.meta.tags.get("traffic_sign")).is_some_and(|s| s.contains("city_limit"))
        })
        .filter_map(|(&id, n)| {
            let name = n.meta.tags.get("name")?.clone();
            Some((id, name, frame.to_local(n.lat, n.lon)))
        })
        .filter(|(_, _, p)| inside(*p))
        .collect();
    mapped.sort_by_key(|m| m.0);
    let mut seen: Vec<(String, Point)> = Vec::new();
    for (id, name, p) in mapped {
        if seen
            .iter()
            .any(|(n, q)| *n == name && distance(*q, p) < SAME)
        {
            continue;
        }
        let Some((_, r, q, _)) = road_by(roads, p).filter(|b| street(&roads[b.1])) else {
            continue;
        };
        seen.push((name.clone(), p));
        let t = net.along(r, q);
        let way = way_in(r, t, &name);
        entrances.push(Entrance {
            name,
            road: r,
            t,
            way,
            id: Some(id),
        });
    }
    // The entrances without one: where the houses along a bigger road end.
    let middle = |e: &Entrance| net.at(e.road, e.t).0;
    for (r, road) in roads.iter().enumerate() {
        if !street(road) || road.facts.class > 5 || road.facts.class < 2 {
            continue;
        }
        const STEP: f64 = 10.0;
        let count = (net.length(r) / STEP) as usize;
        for k in 1..count {
            let t = k as f64 * STEP;
            let (a, _, _) = net.at(r, t - STEP);
            let (b, dir, _) = net.at(r, t);
            let (from, to) = (houses.built(a), houses.built(b));
            if from == to {
                continue;
            }
            // In is towards the built-up side; out there nothing but a few houses.
            let way = if to { 1.0 } else { -1.0 };
            let off = add(b, scale(dir, -way * 130.0));
            if houses.count(off) > 3 || !inside(b) {
                continue;
            }
            let near = (places.iter().filter(|p| !p.hamlet))
                .min_by(|p, q| distance(p.at, b).total_cmp(&distance(q.at, b)));
            let Some(place) = near.filter(|p| distance(p.at, b) < 1400.0) else {
                continue;
            };
            if entrances.iter().any(|e| {
                let d = distance(middle(e), b);
                (e.name == place.name && d < ENTRANCE) || d < 150.0
            }) {
                continue;
            }
            // (A little out before the first houses.)
            entrances.push(Entrance {
                name: place.name.clone(),
                road: r,
                t: (t - way * 30.0).clamp(0.0, net.length(r)),
                way,
                id: None,
            });
        }
    }
    // Every sign on the net, for the next place out from each.
    let on_net: Vec<(usize, f64, &str)> = (entrances.iter())
        .map(|e| (e.road, e.t, e.name.as_str()))
        .collect();
    let mut signs = Vec::new();
    for e in &entrances {
        let what = if e.id.is_some() {
            "place-name sign"
        } else {
            "place-name sign by rule"
        };
        let at = middle(e);
        let sign = stand(
            placer,
            net,
            (e.road, e.t, e.way),
            (thing::PLACE_SIGN, 0),
            &both_ways(40),
        );
        let Some(sign) = sign else {
            (out.wayside).record(what, e.id.unwrap_or(0), at, Err("no room by the road"));
            continue;
        };
        signs.push((e, sign));
        (out.wayside).record(what, e.id.unwrap_or(0), at, Ok((vec![sign], None)));
    }
    for (e, sign) in signs {
        let place = places.iter().find(|p| p.name == e.name);
        // ("Markt Rattelsdorf": its main place is Rattelsdorf.)
        let municipality = place.map_or("", |p| p.municipality.as_str());
        let main = municipality
            .split_once(' ')
            .is_some_and(|(_, name)| name == e.name);
        let next = next_place(net, &on_net, &places, e);
        let (next, km) = next.map_or((String::new(), 0), |(name, d)| {
            (
                name.to_string(),
                (d / 1000.0).round().clamp(1.0, 99.0) as u8,
            )
        });
        out.boards.push(Board {
            at: sign.at,
            name: e.name.clone(),
            municipality: if main { "" } else { municipality }.to_string(),
            district: place.map_or("", |p| p.district.as_str()).to_string(),
            next,
            km,
        });
    }
}

/// The next place out from an entrance along the roads: the nearest sign of another name,
/// or the middle of a place without one, and how far (m).
fn next_place<'n>(
    net: &Net,
    signs: &[(usize, f64, &'n str)],
    places: &'n [Place],
    from: &Entrance,
) -> Option<(&'n str, f64)> {
    // Where a stretch of road meets a sign: the nearest along it, but the one it starts
    // from (`own`). (Signs often stand at the joint of two ways: on one of them alone.)
    let met = |r: usize, a: f64, b: f64, own: bool| -> Option<(&'n str, f64)> {
        let (lo, hi) = (a.min(b), a.max(b));
        (signs.iter())
            .filter(|s| s.0 == r && (lo - 0.01..=hi + 0.01).contains(&s.1))
            .filter(|s| !own || (s.1 - a).abs() > 1.0)
            .map(|s| (s.2, (s.1 - a).abs()))
            .min_by(|p, q| p.1.total_cmp(&q.1))
    };
    let mut queue = BinaryHeap::new();
    let mut found: Option<(&str, f64)> = None;
    let mut done: HashSet<i64> = HashSet::new();
    // (Distances in cm, so that they sort.)
    let key = |d: f64| Reverse((d * 100.0) as i64);
    // From a point of a road one way along it to every node till a sign.
    let walk = |queue: &mut BinaryHeap<(Reverse<i64>, i64)>,
                found: &mut Option<(&'n str, f64)>,
                r: usize,
                t: f64,
                way: f64,
                gone: f64,
                own: bool| {
        if !(1..=6).contains(&net.roads[r].facts.class) {
            return;
        }
        let end = if way > 0.0 { net.length(r) } else { 0.0 };
        let sign = met(r, t, end, own);
        if let Some((name, d)) = sign
            && name != from.name
            && found.is_none_or(|f| gone + d < f.1)
        {
            *found = Some((name, gone + d));
        }
        let stop = sign.map_or(f64::MAX, |s| s.1);
        for (i, node) in net.roads[r].nodes.iter().enumerate() {
            let off = (net.along[r][i] - t) * way;
            if let Some(node) = node
                && (off > 0.01 || own && (end - t).abs() < 0.5)
                && off < stop
            {
                queue.push((key(gone + off), *node));
            }
        }
    };
    walk(
        &mut queue, &mut found, from.road, from.t, -from.way, 0.0, true,
    );
    while let Some((Reverse(cm), node)) = queue.pop() {
        let gone = cm as f64 / 100.0;
        if gone > NEXT || found.is_some_and(|f| f.1 <= gone) {
            break;
        }
        if !done.insert(node) {
            continue;
        }
        if let Some(&(r, i)) = net.at_node[&node].first() {
            let at = net.roads[r].points[i];
            let here =
                (places.iter()).find(|p| p.name != from.name && distance(p.at, at) < PLACE_NEAR);
            if let Some(place) = here {
                return Some((&place.name, gone));
            }
        }
        for (r, i, way) in net.arms(node) {
            walk(&mut queue, &mut found, r, net.along[r][i], way, gone, false);
        }
    }
    found
}

fn right_of_way(
    placer: &mut Placer,
    net: &Net,
    houses: &Houses,
    lines: &[JunctionLine],
    driven: &dyn Fn(Point) -> bool,
    out: &mut Signs,
) {
    // Each line's junction and the leg into it, the nearer one along its road.
    let leg = |line: &JunctionLine| -> Option<(i64, f64, f64)> {
        if !street(&net.roads[line.road]) {
            return None;
        }
        let [on, back] = [1.0, -1.0].map(|way| {
            net.junction(line.road, line.along, way)
                .filter(|j| j.1 < LINE_REACH && net.legal(line.road, way))
                .map(|j| (j.0, j.1, way))
        });
        match (on, back) {
            (Some(a), Some(b)) => Some(if a.1 <= b.1 { a } else { b }),
            (a, b) => a.or(b),
        }
    };
    let lights: Vec<Point> = (lines.iter().filter(|l| l.kind == roads::SIGNALS))
        .map(|l| net.at(l.road, l.along).0)
        .collect();
    // The junctions with a sign, and the legs with a line of their own.
    let mut signed: BTreeMap<i64, Vec<(usize, f64)>> = BTreeMap::new();
    let mut lined: HashSet<(i64, usize)> = HashSet::new();
    for line in lines.iter().filter(|l| l.kind != roads::SIGNALS) {
        let Some((node, ahead, way)) = leg(line) else {
            continue;
        };
        let at = net.at(line.road, line.along).0;
        lined.insert((node, line.road));
        // Traffic doesn't know a line nearer the other end of its leg: no sign says it.
        let known = ahead <= net.behind(line.road, line.along, way);
        if !known || lights.iter().any(|&l| distance(l, at) < 45.0) || !driven(at) {
            continue;
        }
        let (variant, what) = if line.kind == roads::STOP {
            (road_sign::STOP, "stop sign")
        } else {
            (road_sign::GIVE_WAY, "give way sign")
        };
        // (At the line or a little before it, never past it.)
        let shifts: Vec<f64> = (0..10).map(|k| -f64::from(k)).collect();
        let sign = stand(
            placer,
            net,
            (line.road, line.along, way),
            (thing::ROAD_SIGN, variant),
            &shifts,
        );
        if sign.is_some() {
            signed.entry(node).or_default().push((line.road, way));
        }
        let sign = sign.map(|s| (vec![s], None)).ok_or("no room by the road");
        out.wayside.record(what, node, at, sign);
    }
    let mut placed: Vec<(Point, Point)> = Vec::new();
    for &node in signed.keys() {
        for (r, i, way) in net.arms(node) {
            let road = &net.roads[r];
            // In along the arm: against the way out.
            let way = -way;
            let t = net.along[r][i];
            if !(2..=4).contains(&road.facts.class)
                || road.facts.roundabout
                || lined.contains(&(node, r))
                || !net.legal(r, way)
            {
                continue;
            }
            // On this arm alone, with nothing joining between the sign and the junction.
            let before = net
                .junction(r, t, -way)
                .filter(|j| j.2 == r)
                .map_or(net.length(r), |j| j.1);
            let room = before.min(if way > 0.0 { t } else { net.length(r) - t });
            if room < 40.0 {
                continue;
            }
            let start = t - way * 25.0;
            let (at, dir, _) = net.at(r, start);
            let dir = scale(dir, way);
            if !houses.built(at)
                || !driven(at)
                || (lights.iter()).any(|&l| distance(l, at) < 60.0)
                || (placed.iter())
                    .any(|&(p, d)| distance(p, at) < PRIORITY_APART && dot(d, dir) > 0.3)
            {
                continue;
            }
            let shifts: Vec<f64> = (0..((room - 35.0).min(30.0) as usize))
                .map(|k| -(k as f64))
                .collect();
            if let Some(sign) = stand(
                placer,
                net,
                (r, start, way),
                (thing::ROAD_SIGN, road_sign::PRIORITY),
                &shifts,
            ) {
                placed.push((at, dir));
                (out.wayside).record("priority road sign", node, at, Ok((vec![sign], None)));
            }
        }
    }
}

fn zones<'t>(
    placer: &mut Placer,
    net: &Net,
    houses: &Houses,
    tags: &dyn Fn(usize) -> Option<&'t Tags>,
    driven: &dyn Fn(Point) -> bool,
    out: &mut Signs,
) {
    let thirty = |r: usize| {
        let limit = tags(r).and_then(|t| t.get("maxspeed"));
        limit.is_some_and(|v| v == "30") && net.roads[r].facts.class >= 5
    };
    let mut placed: Vec<Point> = Vec::new();
    for &node in net.at_node.keys() {
        let arms = net.arms(node);
        if arms.len() < 3 || arms.iter().all(|a| thirty(a.0)) {
            continue;
        }
        // (Out of a road that isn't in the zone: a bigger one.)
        if !(arms.iter()).any(|a| !thirty(a.0) && net.roads[a.0].facts.class <= 5) {
            continue;
        }
        for (r, i, way) in arms {
            let road = &net.roads[r];
            if !thirty(r) || road.facts.roundabout || road.width >= ZONE_WIDTH || !net.legal(r, way)
            {
                continue;
            }
            let start = net.along[r][i] + way * 9.0;
            let long = if way > 0.0 {
                net.length(r) - net.along[r][i]
            } else {
                net.along[r][i]
            };
            let at = net.at(r, start).0;
            if long < 40.0
                || !driven(at)
                || !houses.built(at)
                || !houses.built(net.at(r, start + way * 20.0).0)
                || placed.iter().any(|&p| distance(p, at) < ZONES_APART)
            {
                continue;
            }
            if let Some(sign) = stand(
                placer,
                net,
                (r, start, way),
                (thing::ROAD_SIGN, road_sign::ZONE_30),
                &[0.0, 1.0, 2.0, 3.0, -1.0, 4.0, 5.0, 6.0, 8.0],
            ) {
                placed.push(at);
                (out.wayside).record("30 zone sign", node, at, Ok((vec![sign], None)));
            }
        }
    }
}

fn dead_ends(
    osm: &Osm,
    placer: &mut Placer,
    net: &Net,
    houses: &Houses,
    driven: &dyn Fn(Point) -> bool,
    out: &mut Signs,
) {
    // How many ways of the map (paths and tracks too) go on from each node.
    let mut on_from: HashMap<i64, usize> = HashMap::new();
    for w in osm.ways.values() {
        if w.meta.deleted() || !w.meta.tags.contains_key("highway") {
            continue;
        }
        for (k, &node) in w.refs.iter().enumerate() {
            let ways = usize::from(k > 0) + usize::from(k + 1 < w.refs.len());
            *on_from.entry(node).or_default() += ways;
        }
    }
    let mut placed: Vec<Point> = Vec::new();
    for (&node, on) in &net.at_node {
        let end = on_from.get(&node) == Some(&1);
        let &[(r, i)] = on.as_slice() else {
            continue;
        };
        if !end || net.arms(node).len() != 1 {
            continue;
        }
        let way = if i == 0 { 1.0 } else { -1.0 };
        let Some((mouth, long, r, way)) = net.junction(r, net.along[r][i], way) else {
            continue;
        };
        let Some(&(_, i)) = net.at_node[&mouth].iter().find(|a| a.0 == r) else {
            continue;
        };
        // (Read by those turning in, so facing the mouth.)
        let start = net.along[r][i] - way * 9.0;
        let at = net.at(r, start).0;
        if !DEAD_END.contains(&long)
            || net.roads[r].facts.class < 5
            || !driven(at)
            || !houses.built(at)
            || placed.iter().any(|&p| distance(p, at) < DEAD_ENDS_APART)
        {
            continue;
        }
        placed.push(at);
        let sign = stand(
            placer,
            net,
            (r, start, -way),
            (thing::ROAD_SIGN, road_sign::DEAD_END),
            &[0.0, 1.0, 2.0, 3.0, -1.0, 4.0, 5.0, 6.0, 8.0],
        );
        let sign = sign.map(|s| (vec![s], None)).ok_or("no room by the road");
        out.wayside.record("dead end sign", node, at, sign);
    }
}

fn parking(
    osm: &Osm,
    frame: &Frame,
    placer: &mut Placer,
    net: &Net,
    driven: &dyn Fn(Point) -> bool,
    out: &mut Signs,
) {
    let mut placed: Vec<Point> = Vec::new();
    for (&id, w) in &osm.ways {
        let tag = |k: &str| w.meta.tags.get(k).map(String::as_str);
        if w.meta.deleted()
            || tag("amenity") != Some("parking")
            || !matches!(tag("access"), None | Some("yes" | "public"))
            || !matches!(tag("parking"), None | Some("surface"))
        {
            continue;
        }
        let ring: Vec<Point> = (w.refs.iter())
            .filter_map(|r| osm.nodes.get(r))
            .map(|n| frame.to_local(n.lat, n.lon))
            .collect();
        if ring.len() < 4 || crate::shapes::area(&ring).abs() < LOT {
            continue;
        }
        let n = ring.len() as f64;
        let mid = (ring.iter()).fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
        if !driven(mid) || placed.iter().any(|&p| distance(p, mid) < LOTS_APART) {
            continue;
        }
        // The street nearest to its outline.
        let by = (ring.iter())
            .filter_map(|&p| road_by(net.roads, p))
            .filter(|b| b.0 < 12.0 && street(&net.roads[b.1]))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, r, q, dir)) = by else {
            continue;
        };
        // On the lot's side: for those driving with it on their right.
        let on_right = dot((mid.0 - q.0, mid.1 - q.1), perp(dir)) > 0.0;
        let way = if on_right { 1.0 } else { -1.0 };
        if !net.legal(r, way) {
            continue;
        }
        let sign = stand(
            placer,
            net,
            (r, net.along(r, q), way),
            (thing::ROAD_SIGN, road_sign::PARKING),
            &both_ways(16),
        );
        if sign.is_some() {
            placed.push(mid);
        }
        let sign = sign.map(|s| (vec![s], None)).ok_or("no room by the road");
        out.wayside.record("parking sign", -id, q, sign);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roads::Facts;

    /// A road through points, its nodes numbered from `first`.
    fn road(points: &[Point], first: i64) -> Road {
        let way: Vec<(i64, Point)> = (points.iter().enumerate())
            .map(|(i, &p)| (first + i as i64, p))
            .collect();
        let mut road = Road::new(RoadKind::Asphalt, 6.0, false, &way);
        road.widths = vec![6.0; road.points.len()];
        road.facts = Facts {
            class: 4,
            ..Facts::default()
        };
        road
    }

    /// Both signs of a road between two villages name the other one, also where a sign
    /// stands at the joint of two ways and belongs to the one inside its village.
    #[test]
    fn the_next_place_is_found_both_ways_over_the_joints_of_ways() {
        // (Nodes 10, 11, 12: a way each side of the joints 11 and 12.)
        let roads = [
            road(&[(0.0, 0.0), (300.0, 0.0)], 10),
            road(&[(300.0, 0.0), (1500.0, 0.0)], 11),
            road(&[(1500.0, 0.0), (1800.0, 0.0)], 12),
        ];
        let net = Net::new(&roads);
        let entrance = |name: &str, road: usize, t: f64, way: f64| Entrance {
            name: name.into(),
            road,
            t,
            way,
            id: None,
        };
        let west = entrance("West", 0, net.length(0), -1.0);
        let east = entrance("East", 2, 0.0, 1.0);
        let signs = [(0, net.length(0), "West"), (2, 0.0, "East")];
        for (from, to) in [(&west, "East"), (&east, "West")] {
            let (name, d) = next_place(&net, &signs, &[], from).expect("a next place");
            assert_eq!(name, to);
            assert!((d - 1200.0).abs() < 2.0, "{d}");
        }
        // The leg into the middle one's joint begins at its other end.
        assert!((net.behind(1, 200.0, 1.0) - 200.0).abs() < 0.1);
        assert!((net.behind(1, 200.0, -1.0) - 1000.0).abs() < 0.1);
        // Into its own village, never out: nothing there.
        let turned = entrance("West", 0, net.length(0), 1.0);
        assert!(next_place(&net, &signs, &[], &turned).is_none());
    }
}
