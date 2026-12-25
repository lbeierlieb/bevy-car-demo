//! Tall things and the power's small buildings from OSM (user's decisions: from the map,
//! solid, the objects' keep-outs): masts (`man_made=mast`), towers (`man_made=tower` by
//! `tower:type`: communication, observation, bell towers; others, e.g. diving or cooling
//! towers, left out), flagpoles (`man_made=flagpole`), transformer stations
//! (`power=substation`) and wind turbines (`generator:source=wind`). Each is a thing of
//! the map's one list (`format::thing` from `TALL` on), placed with `wayside::Placer` as
//! the objects by the way are (as mapped where it fits, else moved off roads, houses,
//! drives …; what finds no place is a conflict).
//! - **Masts**: lattice or tubular by `tower:construction` or `structure`, else hashed
//!   (`LATTICE_SHARE`); an advertising mast (`tower:type=advertising`) is a pylon with a
//!   panel. **Towers**: a communication tower is a lattice tower where tagged so, else a
//!   concrete one or a lattice one by hash. Heights from `height`, else hashed within the
//!   kind's. A mast or tower node in a building (on its roof, a church's bell tower) and
//!   a tower mapped as a building are left out (the building is drawn).
//! - **Transformer stations**: a node, or an outline under `SMALL_STATION` that isn't a
//!   building, is a kiosk; in a village (residential land) a hashed share
//!   (`TOWER_SHARE`) is an old transformer tower ("Turmstation"). A bigger outline is a
//!   yard: a metal fence along it, transformers in a row along its middle and gantries
//!   beside them, each placed on its own. A station mapped as a building isn't placed
//!   here: the building is drawn as one (`houses::kind`).
//! - **Wind turbines**: hub height from `height:hub` (or `height` less half the rotor),
//!   rotor diameter from `rotor:diameter`, else hashed; the rotor faces the prevailing
//!   west-south-west wind, a little hashed (`WIND`).
//!
//! The game draws them (`src/things/tall.rs`), seen from afar, with red aviation lights at
//! night on turbines and on masts and towers from `LIT` up.

use std::collections::BTreeMap;

use crate::Point;
use crate::fences::{Fence, FenceKind};
use crate::format::{class, thing};
use crate::gardens::roll;
use crate::osm::{Frame, Osm, Tags};
use crate::wayside::{Facing, Piece, Placer, Wayside};

/// The share of untagged masts of lattice construction.
const LATTICE_SHARE: f64 = 0.5;
/// The share of untagged communication towers that are concrete (the rest lattice).
const CONCRETE_SHARE: f64 = 0.5;
/// A transformer station's outline under this (m²) is a kiosk, a bigger one a yard.
const SMALL_STATION: f64 = 60.0;
/// The share of village transformer stations that are old towers.
const TOWER_SHARE: f64 = 0.3;
/// The way the wind blows from (compass degrees) that turbines face, and how far either
/// way of it a turbine's hash turns it.
const WIND: f64 = 250.0;
const WIND_SPREAD: f64 = 20.0;
/// A yard's fence: its height (m), and how far in from the outline its pieces keep (m).
const YARD_FENCE: f64 = 2.0;
const YARD_MARGIN: f64 = 6.0;
/// Room between a yard's pieces along its row (m).
const YARD_GAP: f64 = 6.0;

/// What `tall` places: the things (in a `Wayside`, as the objects by the way) and the
/// yards' fences.
pub struct Tall {
    pub placed: Wayside,
    pub fences: Vec<Fence>,
}

/// A number in metres from a tag (`12`, `12 m`, `12.5m`).
fn metres(tags: &Tags, key: &str) -> Option<f64> {
    let v = tags.get(key)?;
    let v = v.trim().trim_end_matches('m').trim();
    v.parse::<f64>().ok().filter(|h| h.is_finite() && *h > 0.0)
}

/// A height between `lo` and `hi` by a roll of `id`.
fn hashed(id: u64, salt: u64, lo: f64, hi: f64) -> f64 {
    lo + (hi - lo) * roll(id, salt)
}

/// A tagged height within `range`, else a hashed one within `hashed`.
fn height(tags: &Tags, id: u64, range: (f64, f64), hash: (f64, f64)) -> f64 {
    metres(tags, "height")
        .filter(|h| (range.0..=range.1).contains(h))
        .unwrap_or_else(|| hashed(id, 3, hash.0, hash.1))
}

/// Whether the tags say lattice (`Some(true)`), tubular or solid (`Some(false)`).
fn lattice(tags: &Tags) -> Option<bool> {
    let v = tags
        .get("tower:construction")
        .or_else(|| tags.get("structure"))?;
    if v.contains("lattice") {
        Some(true)
    } else if ["tube", "tubular", "freestanding", "concrete", "monopole"]
        .iter()
        .any(|k| v.contains(k))
    {
        Some(false)
    } else {
        None
    }
}

/// The way a turbine's rotor faces (into the wind), in the file's frame.
fn into_wind(id: u64) -> Point {
    let deg = WIND + (roll(id, 11) * 2.0 - 1.0) * WIND_SPREAD;
    let b = deg.to_radians();
    // (x east, z south: the compass bearing the wind comes from.)
    (b.sin(), -b.cos())
}

/// A turbine's hub height and rotor diameter (m).
pub fn turbine_size(tags: &Tags, id: u64) -> (f64, f64) {
    let rotor = metres(tags, "rotor:diameter")
        .filter(|d| (20.0..=250.0).contains(d))
        .unwrap_or_else(|| hashed(id, 12, 110.0, 150.0));
    let hub = metres(tags, "height:hub")
        .or_else(|| metres(tags, "height").map(|h| h - rotor / 2.0))
        .filter(|h| (30.0..=thing::TALLEST - 20.0).contains(h))
        .unwrap_or_else(|| hashed(id, 3, 120.0, 160.0));
    (hub, rotor)
}

/// A turbine's piece: its hub height, its rotor's diameter in its variant.
pub fn turbine(hub: f64, rotor: f64) -> Piece {
    let steps = (rotor / thing::ROTOR_STEP).round();
    let most = f64::from(thing::VARIANTS[thing::TURBINE as usize] - 1);
    Piece::new(thing::TURBINE, steps.clamp(1.0, most) as u8, hub)
}

/// One mapped thing to place.
struct Object {
    id: i64,
    what: &'static str,
    at: Point,
    pieces: Vec<Piece>,
    facing: Facing,
    roads: bool,
}

/// The tall things and stations in `osm`, placed among what's on the map (after the
/// objects by the way, with the same `placer`).
pub fn tall(osm: &Osm, frame: &Frame, placer: &mut Placer) -> Tall {
    let local = |lat: f64, lon: f64| frame.to_local(lat, lon);
    let mut skipped: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut objects: Vec<Object> = Vec::new();
    let mut yards: Vec<(i64, Vec<Point>)> = Vec::new();
    let hashed_front = |id: u64| {
        let a = roll(id, 1) * std::f64::consts::TAU;
        Facing::Front((a.cos(), a.sin()))
    };
    let in_building = |p: Point| placer.map.house_at(p, 0.0, |_| false).is_some();
    let village = |p: Point| (placer.map.land)(p) == class::RESIDENTIAL;
    // A transformer station's piece at `at` (a kiosk, or in a village maybe a tower).
    let station = |id: u64, at: Point| {
        if village(at) && roll(id, 13) < TOWER_SHARE {
            (
                "transformer tower",
                Piece::new(
                    thing::TRANSFORMER_TOWER,
                    u8::from(roll(id, 14) < 0.35),
                    hashed(id, 3, 8.5, 11.0),
                ),
            )
        } else {
            (
                "transformer kiosk",
                Piece::new(
                    thing::KIOSK,
                    u8::from(roll(id, 14) < 0.4),
                    hashed(id, 3, 2.6, 3.0),
                ),
            )
        }
    };

    for (&id, n) in &osm.nodes {
        let tags = &n.meta.tags;
        if n.meta.deleted() {
            continue;
        }
        let uid = id as u64;
        let t = |k: &str| tags.get(k).map(String::as_str);
        let at = local(n.lat, n.lon);
        let (what, piece, facing, roads) = match (t("man_made"), t("power"), t("generator:source"))
        {
            (Some("mast"), ..) => {
                if in_building(at) {
                    *skipped.entry("masts on buildings").or_default() += 1;
                    continue;
                }
                if t("tower:type") == Some("advertising") {
                    let h = height(tags, uid, (6.0, 60.0), (16.0, 26.0));
                    (
                        "advertising mast",
                        Piece::new(thing::MAST, 1, h),
                        hashed_front(uid),
                        true,
                    )
                } else if lattice(tags).unwrap_or(roll(uid, 15) < LATTICE_SHARE) {
                    let h = height(tags, uid, (10.0, 290.0), (30.0, 55.0));
                    (
                        "lattice mast",
                        Piece::new(thing::LATTICE_MAST, 0, h),
                        hashed_front(uid),
                        false,
                    )
                } else {
                    let h = height(tags, uid, (10.0, 290.0), (25.0, 45.0));
                    (
                        "tubular mast",
                        Piece::new(thing::MAST, 0, h),
                        hashed_front(uid),
                        false,
                    )
                }
            }
            (Some("tower"), ..) => {
                if in_building(at) {
                    *skipped.entry("towers in or on buildings").or_default() += 1;
                    continue;
                }
                let kind = if t("amenity") == Some("bts") {
                    Some("communication")
                } else {
                    t("tower:type")
                };
                match kind {
                    Some("communication") => {
                        let concrete = match lattice(tags) {
                            Some(l) => !l,
                            None => roll(uid, 15) < CONCRETE_SHARE,
                        };
                        if concrete {
                            let h = height(tags, uid, (20.0, 290.0), (45.0, 75.0));
                            let p = Piece::new(thing::TELECOM_TOWER, 0, h);
                            ("telecom tower", p, hashed_front(uid), false)
                        } else {
                            let h = height(tags, uid, (10.0, 290.0), (35.0, 60.0));
                            let p = Piece::new(thing::LATTICE_MAST, 0, h);
                            ("lattice tower", p, hashed_front(uid), false)
                        }
                    }
                    Some("observation") | None => {
                        let h = height(tags, uid, (8.0, 60.0), (16.0, 26.0));
                        let p = Piece::new(thing::OBSERVATION_TOWER, 0, h);
                        ("observation tower", p, hashed_front(uid), true)
                    }
                    Some("bell_tower") => {
                        let h = height(tags, uid, (5.0, 40.0), (9.0, 14.0));
                        let p = Piece::new(thing::BELL_TOWER, 0, h);
                        ("bell tower", p, hashed_front(uid), true)
                    }
                    Some(_) => {
                        *skipped.entry("towers of other types").or_default() += 1;
                        continue;
                    }
                }
            }
            (Some("flagpole"), ..) => {
                let h = height(tags, uid, (4.0, 30.0), (7.0, 10.0));
                let variant = (roll(uid, 16) * 3.0) as u8;
                let p = Piece::new(thing::FLAGPOLE, variant.min(2), h);
                ("flagpole", p, hashed_front(uid), true)
            }
            (_, Some("substation"), _) => {
                if in_building(at) {
                    *skipped.entry("stations in buildings").or_default() += 1;
                    continue;
                }
                let (what, p) = station(uid, at);
                (what, p, hashed_front(uid), true)
            }
            (_, Some("generator"), Some("wind")) => {
                let (hub, rotor) = turbine_size(tags, uid);
                let p = turbine(hub, rotor);
                // The rotor's front faces into the wind.
                ("wind turbine", p, Facing::Front(into_wind(uid)), false)
            }
            _ => continue,
        };
        objects.push(Object {
            id,
            what,
            at,
            pieces: vec![piece],
            facing,
            roads,
        });
    }
    for (&id, w) in &osm.ways {
        let tags = &w.meta.tags;
        if w.meta.deleted() {
            continue;
        }
        let t = |k: &str| tags.get(k).map(String::as_str);
        let tower = t("man_made") == Some("tower");
        let substation = t("power") == Some("substation");
        if !tower && !substation {
            continue;
        }
        if tags.contains_key("building") {
            *skipped
                .entry(if tower {
                    "towers mapped as buildings"
                } else {
                    "stations mapped as buildings"
                })
                .or_default() += 1;
            continue;
        }
        let points: Vec<Point> = (w.refs.iter())
            .filter_map(|r| osm.nodes.get(r).filter(|n| !n.meta.deleted()))
            .map(|n| local(n.lat, n.lon))
            .collect();
        if points.len() < 3 {
            continue;
        }
        let uid = id as u64;
        let mid = centroid(&points);
        if tower {
            let h = height(tags, uid, (8.0, 60.0), (16.0, 26.0));
            let p = Piece::new(thing::OBSERVATION_TOWER, 0, h);
            objects.push(Object {
                id: -id,
                what: "observation tower",
                at: mid,
                pieces: vec![p],
                facing: hashed_front(uid),
                roads: true,
            });
        } else if area(&points) < SMALL_STATION {
            let (what, p) = station(uid, mid);
            objects.push(Object {
                id: -id,
                what,
                at: mid,
                pieces: vec![p],
                facing: hashed_front(uid),
                roads: true,
            });
        } else {
            yards.push((-id, points));
        }
    }
    objects.sort_by_key(|o| o.id);
    yards.sort_by_key(|y| y.0);

    let mut out = Tall {
        placed: Wayside {
            things: Vec::new(),
            dropped: Vec::new(),
            counts: BTreeMap::new(),
            skipped,
            moved: BTreeMap::new(),
            farthest: 0.0,
        },
        fences: Vec::new(),
    };
    for o in objects {
        let placed = &mut out.placed;
        if !(placer.inside)(o.at) {
            *placed.skipped.entry("off the map's chunks").or_default() += 1;
            continue;
        }
        let result = placer.place(o.at, &o.pieces, None, o.facing, o.roads);
        placed.record(o.what, o.id, o.at, result);
    }
    for (id, points) in yards {
        let mid = centroid(&points);
        if !(placer.inside)(mid) {
            *out.placed
                .skipped
                .entry("off the map's chunks")
                .or_default() += 1;
            continue;
        }
        let (axis, length, width) = extent(&points, mid);
        let front = (-axis.1, axis.0);
        // Transformers in a row along the middle, gantries beside them.
        let room = (length / 2.0 - YARD_MARGIN).max(0.0);
        let [gl, gw, _] = thing::BOX[thing::GANTRY as usize];
        let count = ((2.0 * room) / (2.0 * gl + YARD_GAP))
            .floor()
            .clamp(1.0, 4.0) as usize;
        let side = (width / 2.0 - YARD_MARGIN).clamp(0.0, 12.0);
        let mut pieces = Vec::new();
        for k in 0..count {
            let along = (k as f64 + 0.5 - count as f64 / 2.0) * (2.0 * gl + YARD_GAP);
            let at = (mid.0 + axis.0 * along, mid.1 + axis.1 * along);
            // (Across the row: the transformer to one side, its gantry to the other; a
            // gantry's axis runs across the yard.)
            let off = |d: f64| (at.0 + front.0 * d, at.1 + front.1 * d);
            pieces.push((
                off(side * 0.5),
                Piece::new(thing::TRANSFORMER, 0, 4.0 + roll(id as u64 + k as u64, 3)),
                (axis.1, -axis.0),
                "substation transformer",
            ));
            pieces.push((
                off(-side * 0.5 - gw),
                Piece::new(thing::GANTRY, 0, 10.0),
                axis,
                "substation gantry",
            ));
        }
        for (at, piece, faces, what) in pieces {
            let result = placer.place(at, &[piece], None, Facing::Front(faces), false);
            out.placed.record(what, id, at, result);
        }
        let mut ring = points.clone();
        if ring.first() != ring.last() {
            ring.push(ring[0]);
        }
        out.fences.push(Fence {
            way: id.abs(),
            home: None,
            kind: FenceKind::Metal,
            height: YARD_FENCE,
            width: 0.0,
            points: ring,
        });
    }
    out
}

fn centroid(points: &[Point]) -> Point {
    let n = points.len() as f64;
    points
        .iter()
        .fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n))
}

/// An outline's area (m²; closed or not).
fn area(points: &[Point]) -> f64 {
    let n = points.len();
    let twice: f64 = (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    twice.abs() / 2.0
}

/// An outline's longest side's direction, and its length and width along and across it.
fn extent(points: &[Point], mid: Point) -> (Point, f64, f64) {
    let longest = points
        .windows(2)
        .map(|w| (w[1].0 - w[0].0, w[1].1 - w[0].1))
        .max_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)))
        .unwrap_or((1.0, 0.0));
    let len = longest.0.hypot(longest.1).max(1e-9);
    let axis = (longest.0 / len, longest.1 / len);
    let (mut a, mut c) = ((f64::MAX, f64::MIN), (f64::MAX, f64::MIN));
    for p in points {
        let d = (p.0 - mid.0, p.1 - mid.1);
        let along = d.0 * axis.0 + d.1 * axis.1;
        let across = -d.0 * axis.1 + d.1 * axis.0;
        a = (a.0.min(along), a.1.max(along));
        c = (c.0.min(across), c.1.max(across));
    }
    (axis, a.1 - a.0, c.1 - c.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plots::Map;

    /// A turbine, a mast and a substation's yard from a small map: the turbine's sizes
    /// from its tags, the yard's pieces inside its outline and its fence round it.
    #[test]
    fn tall_things_are_placed_from_the_map() {
        // About 80 m by 50 m: 1e-5 degrees are 1.11 m north, 0.72 m east here.
        let xml = "<?xml version='1.0' encoding='UTF-8'?>\n<osm version='0.6'>\n\
            <node id='1' version='1' lat='50.0' lon='10.8'><tag k='power' v='generator' />\
            <tag k='generator:source' v='wind' /><tag k='height:hub' v='166' />\
            <tag k='rotor:diameter' v='175' /></node>\n\
            <node id='2' version='1' lat='50.001' lon='10.8'><tag k='man_made' v='mast' />\
            <tag k='tower:construction' v='lattice' /><tag k='height' v='40' /></node>\n\
            <node id='3' version='1' lat='50.002' lon='10.8' />\n\
            <node id='4' version='1' lat='50.002' lon='10.80111' />\n\
            <node id='5' version='1' lat='50.00245' lon='10.80111' />\n\
            <node id='6' version='1' lat='50.00245' lon='10.8' />\n\
            <way id='7' version='1'><nd ref='3' /><nd ref='4' /><nd ref='5' /><nd ref='6' />\
            <nd ref='3' /><tag k='power' v='substation' /></way>\n\
            </osm>\n";
        let osm = Osm::parse(xml).unwrap();
        let frame = Frame::around(50.0, 10.8);
        let land = |_: Point| class::MEADOW;
        let map = Map::new(&[], &[], &[], &[], &[], &land);
        let inside = |_: Point| true;
        let mut placer = Placer::new(&map, &[], &[], &[], &inside);
        let tall = tall(&osm, &frame, &mut placer);
        let of = |kind: u8| (tall.placed.things.iter()).filter(move |t| t.kind == kind);
        let turbine: Vec<_> = of(thing::TURBINE).collect();
        assert_eq!(turbine.len(), 1);
        assert_eq!(turbine[0].height, 166.0);
        assert_eq!(f64::from(turbine[0].variant) * thing::ROTOR_STEP, 176.0);
        let mast: Vec<_> = of(thing::LATTICE_MAST).collect();
        assert_eq!((mast.len(), mast[0].height), (1, 40.0));
        let ring = &tall.fences[0].points;
        assert_eq!(tall.fences.len(), 1);
        assert_eq!(ring.first(), ring.last());
        let yard: Vec<_> = of(thing::TRANSFORMER).chain(of(thing::GANTRY)).collect();
        assert!(yard.len() >= 2, "{yard:?}");
        for t in yard {
            assert!(crate::terrain::inside(ring, t.at), "{t:?}");
        }
    }

    #[test]
    fn tags_give_sizes() {
        let mut tags = Tags::new();
        tags.insert("height:hub".into(), "166".into());
        tags.insert("rotor:diameter".into(), "175 m".into());
        assert_eq!(turbine_size(&tags, 1), (166.0, 175.0));
        let p = turbine(166.0, 175.0);
        assert_eq!(f64::from(p.variant) * thing::ROTOR_STEP, 176.0);
        let mut mast = Tags::new();
        mast.insert("tower:construction".into(), "guyed_lattice".into());
        assert_eq!(lattice(&mast), Some(true));
        mast.insert("height".into(), "40".into());
        assert_eq!(height(&mast, 5, (10.0, 290.0), (30.0, 55.0)), 40.0);
        // Out of reason: hashed.
        mast.insert("height".into(), "4000".into());
        let h = height(&mast, 5, (10.0, 290.0), (30.0, 55.0));
        assert!((30.0..=55.0).contains(&h));
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)];
        assert_eq!(area(&square), 50.0);
        let (axis, l, w) = extent(&square, centroid(&square));
        assert_eq!((axis.0.abs(), axis.1, l, w), (1.0, 0.0, 10.0, 5.0));
    }
}
