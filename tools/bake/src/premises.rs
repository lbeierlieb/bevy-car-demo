//! Buildings that aren't homes, looking like what they are (`format::premises`): big shops,
//! car dealers, workshops, works' halls, village shops.
//!
//! - `bake shops` (`shops`) brings what kind of shop or craft is in a building onto the
//!   building itself in the map file: OpenStreetMap has most as a point inside a building
//!   tagged only `building=yes`. Only the keys `KEYS` and their values, never a name, a brand
//!   or an address; only added, never changed. Several in one building: their values with
//!   ";" between, as OSM writes lists.
//! - `tell` decides by fixed rules from the building's tags, the survey (home or not, its
//!   size, its eaves) and the land. In doubt nothing: an inn, a bank, an office or a
//!   workshop in a home stays the house it is, a fuel station what it is.
//! - `place` finds each one's walls: the glass front towards its parking lot (else the road),
//!   the delivery or roller doors on another wall with hard ground before it.

use std::collections::{BTreeMap, BTreeSet};

use crate::format::premises::*;
use crate::geometry::{add, area, bounds, dot, inside, middle, scale, signed_area};
use crate::houses::{BARN, CARPORT, CHURCH, FIRE_STATION, GARAGE, HALL, HOUSE, PLAIN, SHED};
use crate::lod2::Purpose;
use crate::osm::Osm;
use crate::plots::{Map, hard};
use crate::shapes::{Part, Shape};
use crate::{Error, Frame, Point, Region, Tags};

/// The keys `shops` brings (an `amenity` only if it's one of `AMENITIES`).
pub const KEYS: [&str; 3] = ["shop", "craft", "amenity"];
/// The amenities that are shops with a window on the street.
const AMENITIES: [&str; 1] = ["pharmacy"];

/// Shops that fill a big low building of their own.
const MARKETS: [&str; 10] = [
    "supermarket",
    "department_store",
    "chemist",
    "wholesale",
    "doityourself",
    "trade",
    "variety_store",
    "furniture",
    "beverages",
    "garden_centre",
];
/// Cars sold; cars and motorcycles mended.
const DEALERS: [&str; 1] = ["car"];
const GARAGES: [&str; 4] = ["car_repair", "motorcycle_repair", "tyres", "car_parts"];
/// Not (or no longer) a shop one looks into.
const NO_SHOP: [&str; 5] = ["no", "vacant", "storage_rental", "massage", "yes"];
/// Crafts that don't need a workshop's doors.
const NO_WORKSHOP: [&str; 4] = ["brewery", "distillery", "winery", "upholsterer"];

/// A big shop's floor (m²): on retail or commercial land or so tagged, and anywhere.
const SHOP_FLOOR: (f64, f64) = (300.0, 600.0);
/// Its eaves are no higher than this (m).
const SHOP_EAVE: f64 = 9.0;
/// A dealer's or workshop's floor at least; a craft's from this on is a works' hall (m²).
const WORKSHOP_FLOOR: f64 = 60.0;
const WORKS_FLOOR: f64 = 500.0;
/// A works' hall's floor at least (m²).
const HALL_FLOOR: f64 = 150.0;
/// A village shop's house (m²).
const VILLAGE_FLOOR: f64 = 50.0;
/// A part of a building smaller than this (m²) isn't the shop.
const PART: f64 = 25.0;

/// `bake shops`: brings the shops' and crafts' kinds of a fresh extract (the OSM file
/// `extract`, or Overpass' answer for the chunk list's chunks) onto the map file's buildings.
pub fn shops(
    map: &str,
    extract: Option<&str>,
    list: Option<(&str, &str, &str)>,
) -> Result<(), Error> {
    let mut osm = Osm::parse(&std::fs::read_to_string(map)?)?;
    let mut fresh = Osm::default();
    if let Some(path) = extract {
        fresh.merge(Osm::parse(&std::fs::read_to_string(path)?)?);
    }
    if let Some((lat, lon, list)) = list {
        let (center, chunks) = crate::extent(lat, lon, list)?;
        let frame = Frame::in_zone(center.0, center.1, Region::at(center)?.zone());
        for b in chunks.boxes(|_| false) {
            let geo = crate::geo_box(&chunks, &frame, b);
            let bbox = format!("{:.6},{:.6},{:.6},{:.6}", geo[0], geo[1], geo[2], geo[3]);
            let amenities = AMENITIES.join("|");
            let query = format!(
                "[out:xml][timeout:600];(node[\"shop\"]({bbox});node[\"craft\"]({bbox});\
                 node[\"amenity\"~\"^({amenities})$\"]({bbox}););out;\
                 (way[\"building\"][\"shop\"]({bbox});way[\"building\"][\"craft\"]({bbox});\
                 way[\"building\"][\"amenity\"~\"^({amenities})$\"]({bbox}););out tags;"
            );
            let hash = crate::fnv(query.as_bytes());
            let xml = crate::cached(&format!("shops_{hash:016x}_{bbox}.xml"), || {
                crate::overpass(&query, &bbox)
            })?;
            fresh.merge(Osm::parse(&String::from_utf8(xml)?)?);
        }
    }
    let (added, outside) = bring(&mut osm, &fresh);
    std::fs::write(map, osm.write())?;
    eprintln!("{map}: {added} tags added to buildings; {outside} points in no building");
    Ok(())
}

/// The kinds `fresh` tells, onto `osm`'s buildings that lack the key: a way's by its id, a
/// point's to the building it's in. How many tags, and how many points are in no building.
fn bring(osm: &mut Osm, fresh: &Osm) -> (usize, usize) {
    let told = |tags: &Tags| -> Vec<(&'static str, String)> {
        (KEYS.iter())
            .filter_map(|&k| Some((k, tags.get(k)?.clone())))
            .filter(|(k, v)| *k != "amenity" || AMENITIES.contains(&v.as_str()))
            .collect()
    };
    let corners = |osm: &Osm, refs: &[i64]| -> Vec<Point> {
        (refs.iter())
            .filter_map(|r| osm.nodes.get(r).filter(|n| !n.meta.deleted()))
            .map(|n| (n.lon, n.lat))
            .collect()
    };
    let built = |t: &Tags| t.contains_key("building");
    // Every building's outlines (degrees; straight enough over a house).
    let mut outlines: Vec<((bool, i64), Vec<Point>)> = (osm.ways.iter())
        .filter(|(_, w)| !w.meta.deleted() && built(&w.meta.tags))
        .map(|(&id, w)| ((false, id), corners(osm, &w.refs)))
        .collect();
    for (&id, r) in (osm.relations.iter()).filter(|(_, r)| !r.meta.deleted() && built(&r.meta.tags))
    {
        for m in r
            .members
            .iter()
            .filter(|m| m.kind == "way" && m.role != "inner")
        {
            if let Some(way) = osm.ways.get(&m.id) {
                outlines.push(((true, id), corners(osm, &way.refs)));
            }
        }
    }
    let boxes: Vec<(Point, Point)> = outlines.iter().map(|(_, r)| bounds(r)).collect();
    let mut found: BTreeMap<((bool, i64), &str), BTreeSet<String>> = BTreeMap::new();
    for (&id, way) in &fresh.ways {
        for (key, value) in told(&way.meta.tags) {
            found.entry(((false, id), key)).or_default().insert(value);
        }
    }
    let mut outside = 0;
    for node in fresh.nodes.values() {
        let told = told(&node.meta.tags);
        if told.is_empty() {
            continue;
        }
        let p = (node.lon, node.lat);
        let within = |(lo, hi): &(Point, Point)| {
            (lo.0..=hi.0).contains(&p.0) && (lo.1..=hi.1).contains(&p.1)
        };
        let of = (outlines.iter().zip(&boxes))
            .filter(|((_, ring), b)| within(b) && inside(ring, p))
            // (The smallest: one under a roof over several.)
            .min_by(|a, b| area(&a.0.1).total_cmp(&area(&b.0.1)));
        let Some(((of, _), _)) = of else {
            outside += 1;
            continue;
        };
        for (key, value) in told {
            found.entry((*of, key)).or_default().insert(value);
        }
    }
    let mut added = 0;
    for (((relation, id), key), values) in found {
        let meta = if relation {
            osm.relations.get_mut(&id).map(|r| &mut r.meta)
        } else {
            osm.ways.get_mut(&id).map(|w| &mut w.meta)
        };
        let Some(meta) = meta.filter(|m| !m.deleted() && built(&m.tags)) else {
            continue;
        };
        if !meta.tags.contains_key(key) {
            let values: Vec<String> = values.into_iter().collect();
            meta.tags.insert(key.into(), values.join(";"));
            added += 1;
        }
    }
    (added, outside)
}

/// What `tell` goes by.
#[derive(Clone, Debug)]
pub struct Told<'a> {
    pub tags: &'a Tags,
    /// Its kind as `purpose::kinds` has it.
    pub kind: u8,
    /// Its whole outline's area (m²).
    pub area: f64,
    /// Whether most of it is a home by the survey, and its biggest part's eaves (m).
    pub home: bool,
    pub eave: f64,
    /// Whether the survey (if it knows it) has it as a business.
    pub business: bool,
    /// On industrial, commercial or retail land.
    pub works: bool,
}

/// What a building is (`format::premises`).
pub fn tell(b: &Told) -> u8 {
    let tag = |k: &str| b.tags.get(k).map_or("", String::as_str);
    let values = |k: &str| tag(k).split(';').map(str::trim).filter(|v| !v.is_empty());
    let any = |k: &str, of: &[&str]| values(k).any(|v| of.contains(&v));
    if matches!(b.kind, CARPORT | CHURCH | FIRE_STATION | GARAGE | SHED)
        || matches!(tag("amenity"), "fuel" | "car_wash")
    {
        return NONE;
    }
    let building = tag("building");
    let trade = matches!(building, "retail" | "commercial" | "supermarket");
    if !b.home && b.area >= WORKSHOP_FLOOR {
        if any("shop", &DEALERS) {
            return CAR_DEALER;
        }
        if any("shop", &GARAGES) {
            return WORKSHOP;
        }
    }
    let crafts = values("craft").any(|v| !NO_WORKSHOP.contains(&v));
    if crafts && !b.home && b.area >= WORKSHOP_FLOOR {
        return if b.area < WORKS_FLOOR {
            WORKSHOP
        } else {
            WORKS
        };
    }
    let cars = |v: &str| DEALERS.contains(&v) || GARAGES.contains(&v);
    let shop = values("shop").any(|v| !NO_SHOP.contains(&v) && !cars(v));
    let (near, anywhere) = SHOP_FLOOR;
    let big = b.area >= anywhere || b.area >= near && (b.works || trade || any("shop", &MARKETS));
    if (shop || matches!(building, "retail" | "supermarket"))
        && big
        && !b.home
        && b.eave < SHOP_EAVE
    {
        return BIG_SHOP;
    }
    if (shop || any("amenity", &AMENITIES))
        && matches!(b.kind, HOUSE | PLAIN)
        && b.area >= VILLAGE_FLOOR
    {
        return VILLAGE_SHOP;
    }
    let industry = matches!(building, "industrial" | "warehouse" | "manufacture");
    let hall = b.kind == HALL && (b.works || industry)
        || b.kind == PLAIN && (building == "commercial" || b.works && b.business);
    if hall && !b.home && b.area >= HALL_FLOOR && tag("amenity").is_empty() {
        return WORKS;
    }
    NONE
}

/// What a building or a shape's part is, and the ways its shop front (a workshop's side
/// with its door and windows, a hall's with its office) and its delivery or roller doors
/// face, if a wall will do.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Premises {
    pub kind: u8,
    pub front: Option<Point>,
    pub door: Option<Point>,
}

/// Gives the kinds to the buildings and to the parts of their shapes, and sets those a
/// shop or workshop now is (`PLAIN`, `HALL`) instead of the house or barn the survey's
/// rules had; homes beside it under one outline stay homes. `told`: each building's
/// (`tell`), `outlines` theirs. A building with a home in it keeps its own kind (its plot is
/// the home's).
pub fn kinds(
    told: &[u8],
    outlines: &[&[Point]],
    house_kinds: &mut [u8],
    shapes: &mut [Shape],
    owners: &[Vec<usize>],
) -> (Vec<Premises>, Vec<Vec<Premises>>) {
    let drawn_as = |kind: u8| match kind {
        BIG_SHOP | CAR_DEALER => Some(PLAIN),
        WORKSHOP => Some(HALL),
        _ => None,
    };
    let mut of_building: Vec<Premises> = (told.iter())
        .map(|&kind| Premises {
            kind,
            ..Default::default()
        })
        .collect();
    let mut of_parts: Vec<Vec<Premises>> = Vec::with_capacity(shapes.len());
    let mut with_home = vec![false; told.len()];
    for (shape, owners) in shapes.iter_mut().zip(owners) {
        let mut parts = vec![Premises::default(); shape.parts.len()];
        for (k, &owner) in owners.iter().enumerate() {
            let kind = told[owner];
            let area = shape.parts[k].area();
            let home = shape.parts[k].purpose == Purpose::Home;
            let own = || (0..owners.len()).filter(|&i| owners[i] == owner);
            let fits = match kind {
                BIG_SHOP | CAR_DEALER | WORKSHOP => {
                    with_home[owner] |= home;
                    !home && area >= PART && !matches!(shape.parts[k].kind, CARPORT | GARAGE | SHED)
                }
                WORKS => area >= PART && matches!(shape.parts[k].kind, HALL | PLAIN | BARN),
                // (In the biggest part of its house.)
                VILLAGE_SHOP => {
                    let lived = |i: usize| matches!(shape.parts[i].kind, HOUSE | PLAIN);
                    let biggest = own()
                        .filter(|&i| lived(i))
                        .max_by(|&a, &b| shape.parts[a].area().total_cmp(&shape.parts[b].area()));
                    biggest == Some(k)
                }
                _ => false,
            };
            if fits {
                parts[k].kind = kind;
                if let Some(as_) = drawn_as(kind) {
                    shape.parts[k].kind = as_;
                }
            }
        }
        // (A shop in a house the survey has as one with its neighbour's: the part it's in.)
        for &b in &shape.covers {
            if told[b] == VILLAGE_SHOP && !owners.contains(&b) {
                let c = middle(outlines[b]);
                let of = (shape.parts.iter())
                    .position(|p| matches!(p.kind, HOUSE | PLAIN) && inside(&p.footprint[0], c));
                if let Some(k) = of.filter(|&k| parts[k].kind == NONE) {
                    parts[k].kind = VILLAGE_SHOP;
                }
            }
        }
        of_parts.push(parts);
    }
    for (b, premises) in of_building.iter_mut().enumerate() {
        if with_home[b] {
            premises.kind = NONE;
        } else if let Some(as_) = drawn_as(premises.kind) {
            house_kinds[b] = as_;
        }
    }
    (of_building, of_parts)
}

/// What's before a wall.
struct Before {
    /// How long it is, the way out of it.
    length: f64,
    out: Point,
    /// How far it's free (m), the shares of the ground there that are hard (near) and a
    /// parking lot (farther).
    room: f64,
    hard: f64,
    lot: f64,
}

/// A shop's glass front at least (m), and how far out its parking lot is looked for.
const FRONT: f64 = 4.0;
const LOT_REACH: f64 = 34.0;
/// How far the hard ground before a door is looked for, and its room at least (m).
const YARD_REACH: f64 = 9.0;
const DOOR_ROOM: f64 = 5.0;
/// A roller door's wall at least, its eaves (m).
const DOOR_WALL: f64 = 3.6;
const DOOR_EAVE: f64 = 2.7;
/// The share of hard ground a delivery door needs before it.
const DOOR_HARD: f64 = 0.5;

/// Sets each one's ways. `gates` has been run: a hall's `Part::way` is its roller doors'.
/// `lot`: whether a point is on a parking lot.
pub fn place(
    (of_building, of_parts): (&mut [Premises], &mut [Vec<Premises>]),
    shapes: &[Shape],
    owners: &[Vec<usize>],
    map: &Map,
    lot: &dyn Fn(Point) -> bool,
) {
    let shaped: BTreeSet<usize> = shapes.iter().flat_map(|s| &s.covers).copied().collect();
    let boxes: Vec<Vec<Point>> = (map.houses.iter().enumerate())
        .map(|(b, h)| match shaped.contains(&b) {
            true => Vec::new(),
            false => box_of(h.outline),
        })
        .collect();
    // Every footprint by its cell: what stands before a wall.
    let rings: Vec<&[Point]> = (shapes.iter().flat_map(|s| &s.parts))
        .map(|p| p.footprint[0].as_slice())
        .chain(boxes.iter().filter(|b| !b.is_empty()).map(Vec::as_slice))
        .collect();
    let cell = |p: Point| ((p.0 / 32.0).floor() as i64, (p.1 / 32.0).floor() as i64);
    let mut index: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (k, ring) in rings.iter().enumerate() {
        let (lo, hi) = bounds(*ring);
        let (a, b) = (cell(lo), cell(hi));
        for x in a.0..=b.0 {
            for z in a.1..=b.1 {
                index.entry((x, z)).or_default().push(k);
            }
        }
    }
    let built = |p: Point| {
        (index.get(&cell(p))).is_some_and(|near| near.iter().any(|&k| inside(rings[k], p)))
    };
    let hard_at = |p: Point| {
        map.road_at(p, 0.0, usize::MAX).is_some()
            || match (map.ground)(p) {
                Some(class) => hard(class),
                None => (map.land)(p) == crate::format::class::PAVED,
            }
    };
    let walls = |ring: &[Point]| -> Vec<Before> {
        let turn = if signed_area(ring) > 0.0 { 1.0 } else { -1.0 };
        (0..ring.len())
            .filter_map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                let length = (b.0 - a.0).hypot(b.1 - a.1);
                if length < 2.5 {
                    return None;
                }
                let along = ((b.0 - a.0) / length, (b.1 - a.1) / length);
                let out = (along.1 * turn, -along.0 * turn);
                let (mut room, mut paved, mut near) = (0.0f64, 0, 0);
                let (mut lots, mut far) = (0, 0);
                let rows = [0.15, 0.32, 0.5, 0.68, 0.85];
                let mut open = [true; 5];
                let mut d = 0.6;
                while d < LOT_REACH {
                    for (k, t) in rows.iter().enumerate() {
                        let p = add(add(a, scale(along, t * length)), scale(out, d));
                        open[k] &= !built(p) && !map.near_water(p, 0.5);
                        far += 1;
                        if d < YARD_REACH {
                            near += 1;
                            paved += i32::from(open[k] && hard_at(p));
                        }
                        lots += i32::from(open[k] && lot(p));
                    }
                    if open.iter().filter(|o| **o).count() >= 4 {
                        room = d;
                    }
                    d += if d < YARD_REACH { 0.7 } else { 2.0 };
                }
                Some(Before {
                    length,
                    out,
                    room,
                    hard: f64::from(paved) / f64::from(near.max(1)),
                    lot: f64::from(lots) / f64::from(far.max(1)),
                })
            })
            .collect()
    };
    let front = |kind: u8, walls: &[Before], road: Option<Point>| -> Option<(f64, Point)> {
        let village = kind == VILLAGE_SHOP;
        (walls.iter())
            .filter(|w| w.length >= if village { 2.5 } else { FRONT } && w.room >= 1.3)
            .map(|w| {
                let road = road.map_or(0.0, |r| dot(r, w.out));
                let long = (w.length / 25.0).min(1.0);
                let score = if village {
                    1.5 * road + long
                } else {
                    2.5 * w.lot.min(0.6) + 0.5 * w.hard + 0.6 * road + 0.9 * long
                };
                (score, w.out)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
    };
    let door = |walls: &[Before], front: Option<Point>| -> Option<Point> {
        (walls.iter())
            .filter(|w| w.length >= DOOR_WALL && w.room >= DOOR_ROOM && w.hard >= DOOR_HARD)
            .filter(|w| front.is_none_or(|f| dot(f, w.out) < 0.5))
            .map(|w| {
                let back = front.map_or(0.0, |f| -dot(f, w.out));
                (
                    w.hard + 0.3 * back + 0.3 * (w.length / 15.0).min(1.0) - 0.6 * w.lot,
                    w.out,
                )
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, out)| out)
    };
    // Whether one of the walls faces `out` in the open.
    let faces = |walls: &[Before], out: Point| {
        (walls.iter()).any(|w| dot(w.out, out) > 0.97 && w.length >= 6.0 && w.room >= 6.0)
    };
    for (s, shape) in shapes.iter().enumerate() {
        let of = |p: &Part| walls(&p.footprint[0]);
        let told: Vec<usize> = (0..shape.parts.len())
            .filter(|&k| of_parts[s][k].kind != NONE)
            .collect();
        // Per building the best front over its parts, which the others take if they have a
        // wall that way in the open.
        let mut best: BTreeMap<usize, (f64, usize, Point)> = BTreeMap::new();
        for &k in &told {
            let road = map.houses[owners[s][k]].front;
            if let Some((score, out)) = front(of_parts[s][k].kind, &of(&shape.parts[k]), road)
                && (best.get(&owners[s][k])).is_none_or(|b| {
                    let bigger = shape.parts[k].area() > 2.0 * shape.parts[b.1].area();
                    score > b.0 || bigger && score > b.0 - 0.5
                })
            {
                best.insert(owners[s][k], (score, k, out));
            }
        }
        for &k in &told {
            let part = &shape.parts[k];
            let walls = of(part);
            let main = best.get(&owners[s][k]);
            let ahead = main.filter(|(_, of, out)| *of == k || faces(&walls, *out));
            let premises = &mut of_parts[s][k];
            premises.front = ahead.map(|b| b.2);
            premises.door = part.way.or_else(|| {
                if part.eave() < DOOR_EAVE || premises.kind == VILLAGE_SHOP {
                    return None;
                }
                door(&walls, main.map(|b| b.2))
            });
        }
        // (Its building's are the main part's, for the list.)
        for (b, (_, k, _)) in best {
            let Premises { front, door, .. } = of_parts[s][k];
            of_building[b] = Premises {
                front,
                door,
                ..of_building[b]
            };
        }
    }
    // The boxes: an outline split into several has its front on the one where it's best, and on
    // the others that face the same way in the open.
    let boxed: Vec<(usize, Vec<Before>)> = (boxes.iter().enumerate())
        .filter(|&(b, ring)| of_building[b].kind != NONE && !ring.is_empty())
        .map(|(b, ring)| (b, walls(ring)))
        .collect();
    let mut best: BTreeMap<u64, (f64, usize, Point)> = BTreeMap::new();
    for (b, walls) in &boxed {
        let house = &map.houses[*b];
        if let Some((score, out)) = front(of_building[*b].kind, walls, house.front)
            && best.get(&house.id).is_none_or(|b| score > b.0)
        {
            best.insert(house.id, (score, *b, out));
        }
    }
    for (b, walls) in &boxed {
        let premises = &mut of_building[*b];
        let main = best.get(&map.houses[*b].id);
        let ahead = main.filter(|(_, of, out)| of == b || faces(walls, *out));
        premises.front = ahead.map(|b| b.2);
        if premises.kind != VILLAGE_SHOP {
            premises.door = door(walls, main.map(|b| b.2));
        }
        // (A workshop must have one, where the road is.)
        if premises.kind == WORKSHOP {
            premises.door = premises.door.or(premises.front);
        }
    }
}

/// The rectangle the game draws an outline without a shape as.
fn box_of(outline: &[Point]) -> Vec<Point> {
    let (c, axis, hl, hw) = crate::gardens::fit(outline);
    let across = (-axis.1, axis.0);
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .map(|(a, p)| add(c, add(scale(axis, a * hl), scale(across, p * hw))))
        .to_vec()
}

/// As the map file has them: the buildings that are something (count u32; each its place
/// u32, kind u8, its front's and its door's way, `format::looks::byte_of_way`), then the
/// shapes' parts (count u32; each its shape's place u32, its own there u16, the same).
pub fn bytes(of_building: &[Premises], of_parts: &[Vec<Premises>]) -> Vec<u8> {
    let looks = |p: &Premises| {
        let way =
            |w: Option<Point>| w.map_or(0, |w| crate::format::looks::byte_of_way(w.1.atan2(w.0)));
        [p.kind, way(p.front), way(p.door)]
    };
    let buildings: Vec<(usize, &Premises)> = (of_building.iter().enumerate())
        .filter(|(_, p)| p.kind != NONE)
        .collect();
    let parts: Vec<(usize, usize, &Premises)> = (of_parts.iter().enumerate())
        .flat_map(|(s, parts)| parts.iter().enumerate().map(move |(k, p)| (s, k, p)))
        .filter(|(.., p)| p.kind != NONE)
        .collect();
    let mut out = Vec::new();
    out.extend((buildings.len() as u32).to_le_bytes());
    for (b, p) in buildings {
        out.extend((b as u32).to_le_bytes());
        out.extend(looks(p));
    }
    out.extend((parts.len() as u32).to_le_bytes());
    for (s, k, p) in parts {
        out.extend((s as u32).to_le_bytes());
        out.extend((k as u16).to_le_bytes());
        out.extend(looks(p));
    }
    out
}

/// How many of each, for the log.
pub fn counts(of_building: &[Premises], of_parts: &[Vec<Premises>]) -> String {
    let mut out = String::from("premises (with a front, with a door):");
    for (kind, name) in NAMES.iter().enumerate().skip(1) {
        let of = || (of_building.iter()).filter(|p| usize::from(p.kind) == kind);
        let parts = (of_parts.iter().flatten()).filter(|p| usize::from(p.kind) == kind);
        out += &format!(
            " {} {name} ({}, {}; {} parts),",
            of().count(),
            of().filter(|p| p.front.is_some()).count(),
            of().filter(|p| p.door.is_some()).count(),
            parts.count()
        );
    }
    out.trim_end_matches(',').into()
}

/// What `BAKE_PREMISES` writes: a line per building with its id, kind, middle, area, the
/// kind it has for the game, where its front and its door face (degrees, x towards z).
pub fn dump(
    premises: &[Premises],
    buildings: &[(u64, &[Point])],
    house_kinds: &[u8],
    told: &[Told],
) -> String {
    let way = |p: Option<Point>| {
        p.map_or("-".into(), |p| {
            format!("{:.0}", p.1.atan2(p.0).to_degrees())
        })
    };
    let mut out = String::from(
        "id\tkind\tx\tz\tarea\tdrawn as\tfront\tdoor\thome\teave\tbusiness\tworks\ttags\n",
    );
    for (b, p) in premises.iter().enumerate() {
        let t = &told[b];
        let asked = KEYS
            .iter()
            .any(|k| *k != "amenity" && t.tags.contains_key(*k));
        if p.kind == NONE && !asked {
            continue;
        }
        let (id, outline) = buildings[b];
        let c = middle(outline);
        let tags: Vec<String> = ["building", "shop", "craft", "amenity"]
            .iter()
            .filter_map(|k| Some(format!("{k}={}", t.tags.get(*k)?)))
            .collect();
        out += &format!(
            "{id}\t{}\t{:.0}\t{:.0}\t{:.0}\t{}\t{}\t{}\t{}\t{:.1}\t{}\t{}\t{}\n",
            NAMES[usize::from(p.kind)],
            c.0,
            c.1,
            t.area,
            house_kinds[b],
            way(p.front),
            way(p.door),
            t.home,
            t.eave,
            t.business,
            t.works,
            tags.join(" ")
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        (pairs.iter())
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    /// The same building with other tags, sizes and land.
    #[test]
    fn what_a_building_is_follows_its_tags_and_its_build() {
        let of = |pairs: &[(&str, &str)], kind: u8, area: f64, home: bool, works: bool| {
            tell(&Told {
                tags: &tags(pairs),
                kind,
                area,
                home,
                eave: 4.5,
                business: !home,
                works,
            })
        };
        let yes = ("building", "yes");
        let market = [yes, ("shop", "bakery;supermarket")];
        assert_eq!(of(&market, HOUSE, 1500.0, false, false), BIG_SHOP);
        assert_eq!(of(&market, BARN, 320.0, false, false), BIG_SHOP);
        // A baker's in a house, and one in a hall of its own on commercial land.
        let baker = [yes, ("shop", "bakery")];
        assert_eq!(of(&baker, HOUSE, 200.0, true, false), VILLAGE_SHOP);
        assert_eq!(of(&baker, HALL, 900.0, false, true), BIG_SHOP);
        let car = [yes, ("shop", "car")];
        assert_eq!(of(&car, HALL, 400.0, false, false), CAR_DEALER);
        let mended = [yes, ("shop", "car_repair")];
        assert_eq!(of(&mended, BARN, 160.0, false, false), WORKSHOP);
        assert_eq!(of(&mended, HOUSE, 160.0, true, false), NONE);
        let joiner = [yes, ("craft", "joiner")];
        assert_eq!(of(&joiner, BARN, 300.0, false, false), WORKSHOP);
        assert_eq!(of(&joiner, HALL, 1200.0, false, true), WORKS);
        assert_eq!(of(&joiner, HOUSE, 150.0, true, false), NONE);
        assert_eq!(of(&[yes], HALL, 1200.0, false, true), WORKS);
        // A farm's hall, an inn, a shop given up, a fuel station's roof: as they are.
        assert_eq!(of(&[yes], HALL, 1200.0, false, false), NONE);
        let inn = [yes, ("amenity", "restaurant")];
        assert_eq!(of(&inn, HOUSE, 400.0, false, false), NONE);
        assert_eq!(of(&inn, PLAIN, 800.0, false, true), NONE);
        let vacant = [yes, ("shop", "vacant")];
        assert_eq!(of(&vacant, HOUSE, 490.0, false, false), NONE);
        let fuel = [("building", "roof"), ("amenity", "fuel"), ("shop", "kiosk")];
        assert_eq!(of(&fuel, CARPORT, 100.0, false, false), NONE);
    }

    /// Only the kind of a shop comes onto the building it's in, never a name; a tag there
    /// stays, and a second run adds nothing.
    #[test]
    fn a_points_kind_goes_to_its_building() {
        let here = "<osm version='0.6'>\n\
            <node id='1' version='1' lat='50' lon='10' /><node id='2' version='1' lat='50' lon='10.01' />\n\
            <node id='3' version='1' lat='50.01' lon='10.01' /><node id='4' version='1' lat='50.01' lon='10' />\n\
            <way id='10' version='1'><nd ref='1' /><nd ref='2' /><nd ref='3' /><nd ref='4' /><nd ref='1' />\
            <tag k='building' v='yes' /><tag k='craft' v='joiner' /></way></osm>";
        let fresh = "<osm version='0.6'>\n\
            <node id='21' lat='50.004' lon='10.004'><tag k='shop' v='supermarket' /><tag k='name' v='N' /></node>\n\
            <node id='22' lat='50.006' lon='10.004'><tag k='shop' v='bakery' /><tag k='craft' v='baker' /></node>\n\
            <node id='23' lat='50.006' lon='10.006'><tag k='amenity' v='bank' /></node>\n\
            <node id='24' lat='50.5' lon='10.004'><tag k='shop' v='kiosk' /></node></osm>";
        let mut osm = Osm::parse(here).unwrap();
        let fresh = Osm::parse(fresh).unwrap();
        assert_eq!(bring(&mut osm, &fresh), (1, 1));
        let expected = [
            ("building", "yes"),
            ("craft", "joiner"),
            ("shop", "bakery;supermarket"),
        ];
        assert_eq!(osm.ways[&10].meta.tags, tags(&expected));
        assert_eq!(bring(&mut osm, &fresh), (0, 1));
    }

    /// The glass looks at the parking lot though the road is on the other side, the delivery
    /// door at the hard ground behind; on a village shop the window looks at the road.
    #[test]
    fn a_shops_front_faces_its_parking_lot() {
        let outline = [(0.0, 0.0), (40.0, 0.0), (40.0, 25.0), (0.0, 25.0)];
        let houses = [crate::gardens::House {
            shop: false,
            id: 1,
            outline: &outline,
            kind: PLAIN,
            may: false,
            front: Some((0.0, -1.0)),
            age: crate::format::looks::NO_AGE,
        }];
        let land = |_: Point| 0;
        // Hard all round but on the east; the lot to the south (+z).
        let ground = |p: Point| Some(u8::from(p.0 < 40.0) * crate::format::village::ASPHALT);
        let map = Map::new(&houses, &[], &[], &[], &[], &land).with_ground(&ground);
        let lot = |p: Point| p.1 > 27.0 && p.1 < 60.0;
        let placed = |kind: u8| {
            let mut of = [Premises {
                kind,
                ..Default::default()
            }];
            place((&mut of, &mut []), &[], &[], &map, &lot);
            of[0]
        };
        let faces = |way: Option<Point>, to: Point| dot(way.unwrap(), to) > 0.99;
        let shop = placed(BIG_SHOP);
        assert!(faces(shop.front, (0.0, 1.0)), "{shop:?}");
        assert!(faces(shop.door, (0.0, -1.0)), "{shop:?}");
        let village = placed(VILLAGE_SHOP);
        assert!(faces(village.front, (0.0, -1.0)) && village.door.is_none());
        assert_eq!(placed(NONE), Premises::default());
    }
}
