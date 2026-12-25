//! What stands about the villages (`thing::NOTICE_BOARD` to `thing::POST_BOX`, and more of
//! the wayside's kinds there), placed as the wayside's objects are (`Placer`), after them.
//! - **Mapped**, where OSM has them: benches, fountains, drinking water (a trough), wells
//!   (a pump), notice boards and maps, bottle banks (`amenity=recycling`, not a recycling
//!   centre), post boxes, cable cabinets, hydrants (their signs, at most one within
//!   `HYDRANTS_APART`).
//! - **By rule**, in a village that has none of its own: a notice board by the road near
//!   its church (else its middle); a fountain (a town and some villages) or trough with
//!   benches and a tree on open ground of nobody's plot near there, hard ground first; a
//!   village cross by the church; now and then a wayside cross outside an entrance; a cable
//!   cabinet here and there along the streets.

use std::collections::BTreeMap;

use crate::Point;
use crate::format::{class, thing, village};
use crate::gardens::{Plant, PlantKind, add, dot, point_id, roll, scale};
use crate::osm::{Frame, Osm, Tags};
use crate::plots::{Plot, hard};
use crate::signs::{Houses, Place, Signs};
use crate::things::Thing;
use crate::wayside::{Facing, Piece, Placer, Wayside, axis_facing, cross, front_of, perp};

const HYDRANTS_APART: f64 = 130.0;
/// A village has its own fountain, board or cross with one mapped this near its church or
/// middle (m).
const ITS_OWN: f64 = 350.0;
/// How far from there they're put (m).
const SQUARE: f64 = 90.0;
/// Cable cabinets by rule are at least this far apart (m).
const CABINETS_APART: f64 = 220.0;
/// The share of entrances with a wayside cross by rule, and how far off another it is (m).
const CROSS_SHARE: f64 = 0.15;
const CROSSES_APART: f64 = 450.0;

pub struct Places {
    pub wayside: Wayside,
    /// The trees by the fountains.
    pub plants: Vec<Plant>,
}

/// What the rules look at beside the placer's map.
pub struct Around<'a> {
    pub plots: &'a [Plot],
    /// Whether a point is on a parking lot.
    pub lot: &'a dyn Fn(Point) -> bool,
    pub signs: &'a Signs,
    /// The wayside's objects so far.
    pub before: &'a [Thing],
}

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The mapped ones: what to call it, its thing.
fn mapped(tags: &Tags, id: u64) -> Option<(&'static str, Piece)> {
    let t = |k: &str| tags.get(k).map(String::as_str);
    let plain = |kind: u8, variant: u8| Piece::new(kind, variant, thing::BOX[kind as usize][2]);
    let of = |what, kind, variant| Some((what, plain(kind, variant)));
    match (
        t("amenity"),
        t("man_made"),
        t("information"),
        t("emergency"),
    ) {
        (Some("bench"), ..) => Some(("bench", Piece::new(thing::BENCH, 0, 0.85))),
        (Some("fountain"), ..) => of("fountain", thing::FOUNTAIN, u8::from(roll(id, 4) < 0.4)),
        (Some("drinking_water"), ..) => of("trough", thing::TROUGH, 0),
        (Some("post_box"), ..) => of("post box", thing::POST_BOX, 0),
        (Some("recycling"), ..) if t("recycling_type") != Some("centre") => {
            of("bottle banks", thing::BOTTLE_BANKS, 0)
        }
        (_, Some("water_well"), ..) => of("well", thing::PUMP, 0),
        (_, Some("street_cabinet"), ..) => of("cable cabinet", thing::CABINET, 0),
        (_, _, Some("board"), _) => of("notice board", thing::NOTICE_BOARD, 0),
        (_, _, Some("map"), _) => of("map board", thing::NOTICE_BOARD, 1),
        (.., Some("fire_hydrant")) => of("hydrant sign", thing::HYDRANT_SIGN, 0),
        _ => None,
    }
}

/// Where what the map has standing there will stand (one of these, a cross, shrine or
/// memorial), before any drive or path by rule is laid (`placer` has none), and how far each
/// reaches (m; sorted by z, as `plots::Map::stands` wants them): those are laid round it. Not
/// the hydrants' signs, slim ones.
pub fn standing(osm: &Osm, frame: &Frame, placer: &mut Placer) -> Vec<(Point, f64)> {
    let mut out: Vec<(Point, f64)> = Vec::new();
    for (&id, n) in osm.nodes.iter().filter(|(_, n)| !n.meta.deleted()) {
        let tags = &n.meta.tags;
        let t = |k: &str| tags.get(k).map(String::as_str);
        let on_wall = t("support") == Some("wall_mounted")
            || matches!(t("memorial"), Some("plaque" | "blue_plaque"));
        let piece = match (t("historic"), t("man_made")) {
            (Some("wayside_cross" | "wayside_shrine" | "memorial"), _) | (_, Some("cross")) => {
                Some(Piece::new(thing::SHRINE, 0, 2.5))
            }
            _ => mapped(tags, id as u64).map(|(_, piece)| piece),
        };
        let at = frame.to_local(n.lat, n.lon);
        let Some(piece) = piece.filter(|p| p.kind != thing::HYDRANT_SIGN) else {
            continue;
        };
        if on_wall || !(placer.inside)(at) {
            continue;
        }
        if let Ok((things, _)) = placer.place(at, &[piece], None, front_of(tags, id as u64), true) {
            out.extend(things.iter().map(|t| {
                let [l, w, _] = thing::BOX[t.kind as usize];
                (t.at, l.hypot(w))
            }));
        }
    }
    out.sort_by(|a, b| a.0.1.total_cmp(&b.0.1).then(a.0.0.total_cmp(&b.0.0)));
    out
}

pub fn places(
    osm: &Osm,
    frame: &Frame,
    placer: &mut Placer,
    places: &[Place],
    around: &Around,
) -> Places {
    let mut out = Places {
        wayside: Wayside::default(),
        plants: Vec::new(),
    };
    let mut objects: Vec<(i64, Point, &'static str, Piece, Facing)> = Vec::new();
    for (&id, n) in osm.nodes.iter().filter(|(_, n)| !n.meta.deleted()) {
        let uid = id as u64;
        if let Some((what, piece)) = mapped(&n.meta.tags, uid) {
            let at = frame.to_local(n.lat, n.lon);
            objects.push((id, at, what, piece, front_of(&n.meta.tags, uid)));
        }
    }
    objects.sort_by_key(|o| (o.3.kind, o.0));
    let mut hydrants: Vec<Point> = Vec::new();
    let own_search = placer.search;
    for (id, at, what, piece, facing) in objects {
        if !(placer.inside)(at) {
            continue;
        }
        if piece.kind == thing::HYDRANT_SIGN {
            if hydrants.iter().any(|&q| distance(q, at) < HYDRANTS_APART) {
                continue;
            }
            hydrants.push(at);
        }
        let result = placer.place(at, &[piece], None, facing, true);
        out.wayside.record(what, id, at, result);
    }
    placer.search = own_search;
    let near = |out: &Places, kinds: &[u8], p: Point, reach: f64| {
        (around.before.iter().chain(&out.wayside.things))
            .any(|t| kinds.contains(&t.kind) && distance(t.at, p) < reach)
    };
    // By rule, village by village.
    let churches = churches(osm, frame);
    let houses = Houses::new(placer.map);
    for place in places.iter().filter(|p| (placer.inside)(p.at)) {
        if place.hamlet || houses.count(place.at) < 5 {
            continue;
        }
        let church = (churches.iter())
            .filter(|&&(_, _, c)| distance(c, place.at) < 500.0)
            .min_by(|a, b| distance(a.2, place.at).total_cmp(&distance(b.2, place.at)));
        let middle = church.map_or(place.at, |c| c.2);
        let id = point_id(place.at) ^ 0x5e77_1e5a;
        // The square: open ground of nobody's.
        let plots: Vec<&Plot> = (around.plots.iter())
            .filter(|p| p.ring.iter().any(|q| distance(q.0, middle) < SQUARE + 60.0))
            .collect();
        let open = |placer: &Placer, p: Point, paved: bool| {
            let ground = (placer.map.ground)(p);
            let good = match ground {
                Some(g) if g != village::NONE => hard(g) == paved,
                _ => !paved && matches!((placer.map.land)(p), class::LAWN | class::RESIDENTIAL),
            };
            good && !plots.iter().any(|q| q.holds(p, -0.5))
                && !(placer.map.farmyard)(p)
                && !(around.lot)(p)
        };
        if !near(&out, &[thing::FOUNTAIN, thing::TROUGH], middle, ITS_OWN) {
            let kind = if roll(id, 1) < 0.55 {
                thing::FOUNTAIN
            } else {
                thing::TROUGH
            };
            square(placer, &open, (middle, kind, id), &mut out);
        }
        if !near(&out, &[thing::NOTICE_BOARD], middle, ITS_OWN) {
            let piece = Piece::new(thing::NOTICE_BOARD, 0, 2.15);
            let board = by_road(placer, middle, piece, SQUARE);
            let result = board.map(|t| (vec![t], None)).ok_or("no room by the road");
            (out.wayside).record("notice board by rule", 0, middle, result);
        }
        let monuments = [thing::WAR_MEMORIAL, thing::CROSS, thing::MEMORIAL];
        if let Some(&(church_id, ..)) = church
            && !near(&out, &monuments, middle, 120.0)
        {
            // (A stone cross, or the war memorial.)
            let piece = if roll(id, 2) < 0.5 {
                Piece::new(thing::WAR_MEMORIAL, 0, 3.2)
            } else {
                Piece::new(thing::CROSS, 0, 3.0)
            };
            let mut spots = spots(middle, 45.0);
            spots.retain(|&p| distance(p, middle) > 8.0);
            for paved in [false, true] {
                let Some(t) = spots.iter().find_map(|&p| {
                    let to = (middle.0 - p.0, middle.1 - p.1);
                    // (Its back to the church.)
                    let front = scale(to, -1.0 / to.0.hypot(to.1).max(1e-6));
                    let axis = axis_facing(front);
                    let t = Thing {
                        kind: piece.kind,
                        variant: piece.variant,
                        at: p,
                        angle: axis.1.atan2(axis.0),
                        height: piece.height,
                    };
                    let clear = open(placer, p, paved)
                        && placer.map.house_at(p, 2.0, |_| false).is_none()
                        && placer.why_not(&t).is_none();
                    clear.then_some(t)
                }) else {
                    continue;
                };
                placer.take(&t);
                let result = Ok((vec![t], None));
                (out.wayside).record("cross or memorial by the church", church_id, t.at, result);
                break;
            }
        }
    }
    // A cross outside some entrances, on the other side of the road from the sign.
    let holy = [thing::CROSS, thing::SHRINE, thing::CHAPEL];
    for board in &around.signs.boards {
        let id = point_id(board.at) ^ 0xc055;
        if roll(id, 1) >= CROSS_SHARE || near(&out, &holy, board.at, CROSSES_APART) {
            continue;
        }
        let Some(sign) = (around.signs.wayside.things.iter()).find(|t| t.at == board.at) else {
            continue;
        };
        let out_there = perp((sign.angle.cos(), sign.angle.sin()));
        let at = add(board.at, scale(out_there, 45.0 + 60.0 * roll(id, 2)));
        if houses.count(at) > 2 {
            continue;
        }
        let piece = cross(&Tags::default(), id);
        if let Ok(result) = placer.place(at, &[piece], None, Facing::Front(out_there), true) {
            (out.wayside).record("wayside cross by rule", 0, at, Ok(result));
        }
    }
    // Cable cabinets.
    let mut cabinets: Vec<Point> = (out.wayside.things.iter())
        .filter(|t| t.kind == thing::CABINET)
        .map(|t| t.at)
        .collect();
    let roads = placer.map.roads;
    for road in roads.iter().filter(|r| {
        r.drivable() && !r.path && !r.bridge && !r.aisle && (5..=6).contains(&r.facts.class)
    }) {
        let Some(&at) = road.points.get(road.points.len() / 2) else {
            continue;
        };
        if !(placer.inside)(at)
            || !houses.built(at)
            || cabinets.iter().any(|&q| distance(q, at) < CABINETS_APART)
        {
            continue;
        }
        let piece = Piece::new(thing::CABINET, 0, 1.15);
        if let Some(t) = by_road(placer, at, piece, 14.0) {
            cabinets.push(t.at);
            let result = Ok((vec![t], None));
            (out.wayside).record("cable cabinet by rule", 0, at, result);
        }
    }
    out
}

/// The churches: their ids, whether nodes, their middles.
fn churches(osm: &Osm, frame: &Frame) -> Vec<(i64, bool, Point)> {
    let church = |tags: &Tags| {
        tags.get("amenity").is_some_and(|a| a == "place_of_worship")
            || tags.get("building").is_some_and(|b| b == "church")
    };
    let mut out: Vec<(i64, bool, Point)> = (osm.nodes.iter())
        .filter(|(_, n)| !n.meta.deleted() && church(&n.meta.tags))
        .map(|(&id, n)| (id, true, frame.to_local(n.lat, n.lon)))
        .collect();
    for (&id, w) in &osm.ways {
        if w.meta.deleted() || !church(&w.meta.tags) {
            continue;
        }
        let ring: Vec<Point> = (w.refs.iter())
            .filter_map(|r| osm.nodes.get(r))
            .map(|n| frame.to_local(n.lat, n.lon))
            .collect();
        let n = ring.len().max(1) as f64;
        let mid = (ring.iter()).fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
        out.push((id, false, mid));
    }
    out.sort_by_key(|c| c.0);
    out
}

/// Points every 3 m within `reach` of `middle`, the nearest first.
fn spots(middle: Point, reach: f64) -> Vec<Point> {
    let n = (reach / 3.0) as i64;
    let mut out: Vec<Point> = (-n..=n)
        .flat_map(|x| (-n..=n).map(move |z| (x as f64 * 3.0, z as f64 * 3.0)))
        .filter(|d| d.0.hypot(d.1) <= reach)
        .map(|d| add(middle, d))
        .collect();
    out.sort_by(|a, b| distance(*a, middle).total_cmp(&distance(*b, middle)));
    out
}

/// Stands `piece` by a road, facing it, near `middle`.
fn by_road(placer: &mut Placer, middle: Point, piece: Piece, reach: f64) -> Option<Thing> {
    // The streets' points there, the nearest first.
    let roads = placer.map.roads;
    let mut near: Vec<(f64, Point, Point, f64)> = Vec::new();
    for road in roads.iter().filter(|r| {
        r.drivable() && !r.path && !r.bridge && !r.aisle && (2..=7).contains(&r.facts.class)
    }) {
        for (i, w) in road.points.windows(2).enumerate() {
            let d = distance(w[0], middle);
            let long = distance(w[0], w[1]);
            if d < reach && long > 1e-6 {
                let dir = scale((w[1].0 - w[0].0, w[1].1 - w[0].1), 1.0 / long);
                near.push((d, w[0], dir, road.widths[i] / 2.0));
            }
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, centre, dir, half) in near {
        // On the side of `middle` first.
        let to = dot((middle.0 - centre.0, middle.1 - centre.1), perp(dir));
        for side in [1.0f64.copysign(to), -1.0f64.copysign(to)] {
            let n = scale(perp(dir), side);
            for k in 0..14 {
                let depth = thing::BOX[piece.kind as usize][1];
                let off = half + crate::plots::OFF_ROAD + depth + 0.05 + 0.25 * f64::from(k);
                let axis = axis_facing((-n.0, -n.1));
                let t = Thing {
                    kind: piece.kind,
                    variant: piece.variant,
                    at: add(centre, scale(n, off)),
                    angle: axis.1.atan2(axis.0),
                    height: piece.height,
                };
                if placer.map.house_at(t.at, 1.4, |_| false).is_none()
                    && placer.why_not(&t).is_none()
                {
                    placer.take(&t);
                    return Some(t);
                }
            }
        }
    }
    None
}

/// A fountain or trough on open ground near `middle`, with benches facing it and a tree.
fn square(
    placer: &mut Placer,
    open: &dyn Fn(&Placer, Point, bool) -> bool,
    (middle, kind, id): (Point, u8, u64),
    out: &mut Places,
) {
    let make = |kind: u8, at: Point, front: Point, variant: u8, height: f64| {
        let axis = axis_facing(front);
        Thing {
            kind,
            variant,
            at,
            angle: axis.1.atan2(axis.0),
            height,
        }
    };
    let round = |p: Point, r: f64, n: usize| -> Vec<(Point, Point)> {
        (0..n)
            .map(|k| {
                let a = k as f64 * std::f64::consts::TAU / n as f64;
                let d = (a.cos(), a.sin());
                (add(p, scale(d, r)), d)
            })
            .collect()
    };
    // The nearest spot with open ground all round and a street to look at it from.
    let fits = |placer: &Placer, p: Point, paved: bool| -> Option<Thing> {
        if !open(placer, p, paved) || placer.map.house_at(p, 3.5, |_| false).is_some() {
            return None;
        }
        let street = crate::wayside::road_by(placer.map.roads, p)
            .filter(|b| b.0 < 14.0 && !placer.map.roads[b.1].path)?;
        let to = (street.2.0 - p.0, street.2.1 - p.1);
        let front = scale(to, 1.0 / to.0.hypot(to.1).max(1e-6));
        let variant = if kind == thing::FOUNTAIN {
            u8::from(roll(id, 3) < 0.4)
        } else {
            0
        };
        let t = make(kind, p, front, variant, thing::BOX[kind as usize][2]);
        let ground = round(p, 2.6, 8)
            .iter()
            .all(|&(q, _)| open(placer, q, true) || open(placer, q, false));
        (ground && placer.why_not(&t).is_none()).then_some(t)
    };
    let spots = spots(middle, SQUARE);
    let found = [true, false]
        .into_iter()
        .find_map(|paved| spots.iter().find_map(|&p| fits(placer, p, paved)));
    let what = "fountain or trough by rule";
    let Some(t) = found else {
        (out.wayside).record(what, 0, middle, Err("no open ground for it"));
        return;
    };
    placer.take(&t);
    (out.wayside).record(what, 0, middle, Ok((vec![t], None)));
    let free = |placer: &Placer, q: Point| open(placer, q, true) || open(placer, q, false);
    let front = perp((t.angle.cos(), t.angle.sin()));
    // Benches to its sides and behind it, looking at it.
    let mut benches: Vec<Point> = Vec::new();
    for (q, d) in round(t.at, 3.3, 12) {
        if dot(d, front) > 0.5 || benches.len() == 2 {
            continue;
        }
        let bench = make(thing::BENCH, q, (-d.0, -d.1), 0, 0.85);
        if free(placer, q)
            && benches.iter().all(|&b| distance(b, q) > 2.4)
            && placer.why_not(&bench).is_none()
        {
            placer.take(&bench);
            benches.push(q);
            (out.wayside).record("bench by a fountain", 0, q, Ok((vec![bench], None)));
        }
    }
    // A lime tree behind.
    let mut around = round(t.at, 5.2, 16);
    around.sort_by(|a, b| dot(a.1, front).total_cmp(&dot(b.1, front)));
    for (q, _) in around {
        let trunk = make(thing::BENCH, q, front, 0, 1.0);
        if free(placer, q)
            && placer.map.house_at(q, 3.0, |_| false).is_none()
            && placer.why_not(&trunk).is_none()
        {
            placer.reserve(q, 0.8);
            out.plants.push(Plant {
                at: q,
                kind: PlantKind::Broadleaf,
                size: 6.5 + 2.5 * roll(id, 6),
                crown: 0.0,
            });
            break;
        }
    }
}

/// How many there are of each kind of the villages'.
pub fn counts(things: &[Thing]) -> BTreeMap<(u8, u8), usize> {
    let mut out = BTreeMap::new();
    for t in things
        .iter()
        .filter(|t| usize::from(t.kind) >= thing::VILLAGE)
    {
        *out.entry((t.kind, t.variant)).or_default() += 1;
    }
    out
}
