//! What each building is, part by part: the map's own tags where they tell something, else
//! the survey's (`lod2::Purpose`), whose "business" is everything from a barn to an inn and
//! is told apart by size, shape and place (`business`). Kinds are `houses`' numbers.
//!
//! - A survey building goes to the OSM outline it stands in (`owners`; a shape can hold
//!   several outlines). A tag decides for all of an outline's parts, but an outline tagged
//!   (or plainly) a home keeps its barns, garages and carports beside the home part.
//! - An outline's own kind (`Kinds::buildings`: what the plots, parked cars and the simple
//!   box go by) is a home's if a part is a home, else its biggest part's.
//! - Gates (`gates`): each barn's, hall's and garage's wall for its gate or doors, once the
//!   plots, drives and fences are known: room before it, hard ground, its drive, its home,
//!   the road. Where no wall will do there's no gate.

use std::collections::{HashMap, HashSet};

use crate::Point;
use crate::fences::Fence;
use crate::gardens::{Index, add, dot, fit, scale, to_segment};
use crate::houses::{
    BARN, CARPORT, CHURCH, FIRE_STATION, GARAGE, HALL, HOUSE, PLAIN, SHED, STATION,
};
use crate::lod2::Purpose;
use crate::plots::{Drive, DriveKind, Map, hard};
use crate::shapes::{Part, Shape, area, inside_ring};

/// The smallest outbuildings (m²) are sheds, and somewhat bigger ones if low.
const SHED_SMALL: f64 = 25.0;
const SHED_MOST: f64 = 60.0;
/// An eave under this is a shed's (m), over this a barn's whatever its size.
const SHED_EAVE: f64 = 3.2;
/// Beside a home outside the old cores, one of this size (m²) under this high an eave (m) is
/// its garage (if a wall will do for the door: `gates`).
const GARAGE_AREA: std::ops::RangeInclusive<f64> = 14.0..=60.0;
const GARAGE_EAVE: f64 = 4.2;
/// This near a home's middle is beside it (m).
const BESIDE: f64 = 20.0;
/// A business with a roof flatter than this (degrees) is a hall from this size on (m²), a
/// steep one only from the bigger (a barn is rarely longer than 50 m).
const HALL_PITCH: f64 = 22.0;
const HALL_AREA: (f64, f64) = (120.0, 700.0);
/// One with an address of its own, this big and high, is an inn, a shop or offices.
const ADDRESSED: std::ops::RangeInclusive<f64> = 60.0..=500.0;
const ADDRESSED_EAVE: f64 = 4.0;
/// An outline without a shape (no height known) beside a home outside the old cores is its
/// garage up to this size (m²; a double one and what links it to the house).
const DOUBLE_GARAGE: f64 = 130.0;
/// A home part this big makes its outline a home (m²).
const HOME_LEAST: f64 = 30.0;

/// What a part is made of, for `business`.
#[derive(Clone, Copy, Debug)]
pub struct Build {
    pub purpose: Purpose,
    pub address: bool,
    pub area: f64,
    pub eave: f64,
    pub pitch: f64,
    /// On industrial or commercial land.
    pub works: bool,
    /// Beside a home that isn't in a village's old core.
    pub beside: bool,
}

/// A barn, a hall, a shed, or a house among the survey's businesses.
fn business(b: &Build) -> u8 {
    let low = b.eave < SHED_EAVE;
    if b.beside && !b.works && GARAGE_AREA.contains(&b.area) && b.eave < GARAGE_EAVE {
        GARAGE
    } else if b.area < SHED_SMALL || (b.area < SHED_MOST && (low || b.pitch < 15.0)) {
        SHED
    } else if b.address && !b.works && ADDRESSED.contains(&b.area) && b.eave >= ADDRESSED_EAVE {
        if b.pitch < 15.0 { PLAIN } else { HOUSE }
    } else if (b.pitch < HALL_PITCH && b.area >= HALL_AREA.0) || b.area >= HALL_AREA.1 {
        HALL
    } else if b.works {
        PLAIN
    } else {
        BARN
    }
}

/// A part's kind by the survey alone.
pub fn by_survey(b: &Build) -> u8 {
    match b.purpose {
        Purpose::Home => HOUSE,
        Purpose::Business => business(b),
        Purpose::Garage => GARAGE,
        Purpose::Canopy => CARPORT,
        Purpose::Church => CHURCH,
        Purpose::Public => PLAIN,
        Purpose::Station => STATION,
        Purpose::Unknown if b.area < SHED_SMALL => SHED,
        Purpose::Unknown => HOUSE,
    }
}

/// A part's kind: its outline's `tag` over the survey's, but the outbuildings beside a
/// `home` part under one outline stay what they are.
fn of_part(tag: Option<u8>, survey: u8, home: bool) -> u8 {
    match (tag, survey) {
        (None, k) => k,
        (Some(HOUSE), GARAGE | CARPORT) => survey,
        (Some(HOUSE), BARN | SHED | HALL) if home => survey,
        (Some(GARAGE), CARPORT) => CARPORT,
        (Some(tag), _) => tag,
    }
}

/// An OSM building for `kinds`: its outline, what its tags say (`houses::tagged`), what the
/// survey has there if it got no shape.
pub struct Outline<'a> {
    pub points: &'a [Point],
    pub tag: Option<u8>,
    pub survey: Option<Purpose>,
}

fn middle(ring: &[Point]) -> Point {
    let n = ring.len().max(1) as f64;
    let sum = ring.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
    (sum.0 / n, sum.1 / n)
}

/// Per shape, per part the building whose outline it stands in (its middle), else the
/// shape's own.
pub fn owners(shapes: &[Shape], buildings: &[Outline]) -> Vec<Vec<usize>> {
    (shapes.iter())
        .map(|s| {
            (s.parts.iter())
                .map(|p| {
                    let c = middle(&p.footprint[0]);
                    (s.covers.iter().copied())
                        .find(|&b| inside_ring(buildings[b].points, c))
                        .unwrap_or(s.building)
                })
                .collect()
        })
        .collect()
}

/// Sets every part's kind; gives every building's.
pub fn kinds(
    shapes: &mut [Shape],
    owners: &[Vec<usize>],
    buildings: &[Outline],
    cores: &[bool],
    works: &dyn Fn(Point) -> bool,
) -> Vec<u8> {
    let cell = |p: Point| ((p.0 / BESIDE).floor() as i64, (p.1 / BESIDE).floor() as i64);
    let mut homes: HashMap<(i64, i64), Vec<Point>> = HashMap::new();
    for p in shapes.iter().flat_map(|s| &s.parts) {
        if p.purpose == Purpose::Home && p.area() >= HOME_LEAST {
            let c = middle(&p.footprint[0]);
            homes.entry(cell(c)).or_default().push(c);
        }
    }
    let beside = |c: Point, building: usize| {
        let (x, z) = cell(c);
        !cores[building]
            && (x - 1..=x + 1)
                .flat_map(|x| (z - 1..=z + 1).map(move |z| (x, z)))
                .flat_map(|k| homes.get(&k).into_iter().flatten())
                .any(|h| (h.0 - c.0).hypot(h.1 - c.1) < BESIDE)
    };
    let mut of_building: HashMap<usize, Vec<(u8, f64)>> = HashMap::new();
    for (shape, owners) in shapes.iter_mut().zip(owners) {
        let survey: Vec<u8> = (shape.parts.iter().zip(owners))
            .map(|(p, &owner)| {
                by_survey(&Build {
                    purpose: p.purpose,
                    address: p.address,
                    area: p.area(),
                    eave: p.eave(),
                    pitch: p.pitch(),
                    works: works(middle(&p.footprint[0])),
                    beside: beside(middle(&p.footprint[0]), owner),
                })
            })
            .collect();
        for (k, &owner) in owners.iter().enumerate() {
            let home = (0..survey.len()).any(|i| {
                owners[i] == owner && survey[i] == HOUSE && shape.parts[i].area() >= HOME_LEAST
            });
            // (Outside the old cores a small part as high as a house beside the home is a
            // wing of it.)
            let part = &shape.parts[k];
            let wing = home
                && survey[k] == BARN
                && !cores[owner]
                && part.area() <= *GARAGE_AREA.end()
                && part.eave() >= GARAGE_EAVE;
            let kind = if wing {
                HOUSE
            } else {
                of_part(buildings[owner].tag, survey[k], home)
            };
            shape.parts[k].kind = kind;
            (of_building.entry(owner).or_default()).push((kind, shape.parts[k].area()));
        }
    }
    (buildings.iter().enumerate())
        .map(|(k, b)| {
            let parts = of_building.get(&k).map_or(&[][..], Vec::as_slice);
            let home = parts.iter().any(|&(k, a)| k == HOUSE && a >= HOME_LEAST);
            let biggest = parts.iter().max_by(|a, b| a.1.total_cmp(&b.1));
            match (b.tag, biggest, b.survey) {
                (Some(tag), ..) => tag,
                (None, Some(_), _) if home => HOUSE,
                (None, Some(&(kind, _)), _) => kind,
                // (Only its outline: as high and steep as most.)
                (None, None, Some(Purpose::Business))
                    if area(b.points) <= DOUBLE_GARAGE
                        && area(b.points) >= *GARAGE_AREA.start()
                        && beside(middle(b.points), k)
                        && !works(middle(b.points)) =>
                {
                    GARAGE
                }
                (None, None, Some(purpose)) => by_survey(&Build {
                    purpose,
                    address: false,
                    area: area(b.points),
                    eave: SHED_EAVE,
                    pitch: 30.0,
                    works: works(middle(b.points)),
                    beside: beside(middle(b.points), k),
                }),
                (None, None, None) => HOUSE,
            }
        })
        .collect()
}

/// A gate's wall is this long at least (m) and has this much room before it (m), for a
/// barn, a hall, a garage; its eave this high at least.
const WALL: [f64; 3] = [3.4, 4.0, 2.3];
const CLEAR: [f64; 3] = [3.5, 4.0, 3.0];
const GATE_EAVE: f64 = 2.0;
/// The ground before a wall is read this far out (m).
const BEFORE: f64 = 7.0;
/// A home this near is the one a barn's gate looks towards (m).
const HOME_NEAR: f64 = 45.0;
/// Things in gardens and yards keep this far off the middle of the ground before a gate (m).
pub const APPROACH: f64 = 1.6;
/// A wall scoring less than this gets no gate.
const LEAST_SCORE: f64 = 0.45;

/// Sets which way every barn's, hall's and garage's gate or doors face (`Part::way`);
/// gives the ground before them (points `APPROACH` round which nothing should stand), and
/// how many of those parts are left without. `kinds`: the buildings'; one with no shape has
/// its gate where the game puts it, on its box's side to the road.
pub fn gates(
    shapes: &mut [Shape],
    owners: &[Vec<usize>],
    kinds: &[u8],
    map: &Map,
    drives: &[Drive],
    fences: &[Fence],
) -> (Vec<Point>, usize) {
    let fence_index =
        Index::new((fences.iter().enumerate()).map(|(k, f)| (k, f.points.as_slice(), false)));
    let ends: Vec<(Point, Point)> = (drives.iter())
        .filter(|d| d.kind != DriveKind::Path)
        .map(|d| {
            let len = d.length().max(1e-6);
            (
                d.end,
                ((d.mouth.0 - d.end.0) / len, (d.mouth.1 - d.end.1) / len),
            )
        })
        .collect();
    // The homes' middles, and every part's footprint (what stands before a wall).
    let cell = |p: Point| ((p.0 / 32.0).floor() as i64, (p.1 / 32.0).floor() as i64);
    let mut homes: HashMap<(i64, i64), Vec<Point>> = HashMap::new();
    let mut rings: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
    for (s, shape) in shapes.iter().enumerate() {
        for (k, p) in shape.parts.iter().enumerate() {
            let c = middle(&p.footprint[0]);
            if p.kind == HOUSE && p.area() >= HOME_LEAST {
                homes.entry(cell(c)).or_default().push(c);
            }
            let (lo, hi) = crate::shapes::bounds(&p.footprint[0]);
            let (a, b) = (cell(lo), cell(hi));
            for x in a.0..=b.0 {
                for z in a.1..=b.1 {
                    rings.entry((x, z)).or_default().push((s, k));
                }
            }
        }
    }
    let home_near = |c: Point| -> Option<Point> {
        let (cx, cz) = cell(c);
        (cx - 2..=cx + 2)
            .flat_map(|x| (cz - 2..=cz + 2).map(move |z| (x, z)))
            .flat_map(|k| homes.get(&k).into_iter().flatten().copied())
            .map(|h| ((h.0 - c.0).hypot(h.1 - c.1), h))
            .filter(|&(d, _)| d > 1.0 && d < HOME_NEAR)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(d, h)| ((h.0 - c.0) / d, (h.1 - c.1) / d))
    };
    let built = |p: Point, of: (usize, usize)| {
        rings.get(&cell(p)).is_some_and(|near| {
            (near.iter())
                .any(|&(s, k)| (s, k) != of && inside_ring(&shapes[s].parts[k].footprint[0], p))
        })
    };
    let fenced = |p: Point| {
        (fence_index.near(p).iter())
            .any(|&(f, i)| to_segment(p, fences[f].points[i], fences[f].points[i + 1]) < 0.5)
    };
    // The best wall of a part, if one will do: the way out of it.
    let best = |s: usize, k: usize, part: &Part| -> Option<(Point, Point)> {
        let sort = match part.kind {
            BARN => 0,
            HALL | FIRE_STATION => 1,
            _ => 2,
        };
        if part.eave() < GATE_EAVE {
            return None;
        }
        let ring = &part.footprint[0];
        let c = middle(ring);
        let turn = if crate::shapes::signed(ring) > 0.0 {
            1.0
        } else {
            -1.0
        };
        let home = home_near(c);
        let road = map.houses[owners[s][k]].front;
        let mut found: Option<(f64, Point, Point)> = None;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            if len < WALL[sort] {
                continue;
            }
            let along = ((b.0 - a.0) / len, (b.1 - a.1) / len);
            let out = (along.1 * turn, -along.0 * turn);
            let m = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let drive =
                (ends.iter()).any(|&(e, back)| to_segment(e, a, b) < 1.6 && dot(back, out) > 0.7);
            // Out from the wall, in three rows: the room, and the ground there.
            let half = (len / 2.0 - 0.3).min(1.4);
            let (mut room, mut seen, mut paved) = (0.0f64, 0usize, 0usize);
            let mut d = 0.6;
            'out: while d <= BEFORE {
                for t in [-half, 0.0, half] {
                    let p = add(add(m, scale(along, t)), scale(out, d));
                    if built(p, (s, k)) || fenced(p) || map.near_water(p, 0.5) {
                        break 'out;
                    }
                    if map.road_at(p, 0.0, usize::MAX).is_some() {
                        // (A road before it: hard, and room enough beyond this.)
                        seen += 1;
                        paved += 1;
                    } else if let Some(c) = (map.ground)(p) {
                        seen += 1;
                        paved += usize::from(hard(c));
                    }
                }
                room = d;
                d += 0.5;
            }
            if room < CLEAR[sort] && !drive {
                continue;
            }
            let ground = if seen >= 6 {
                paved as f64 / seen as f64
            } else {
                0.4
            };
            let towards = |way: Option<Point>| way.map_or(0.0, |w| dot(w, out).max(0.0));
            let score = ground
                + if drive { 3.0 } else { 0.0 }
                + 0.3 * towards(home)
                + if sort == 2 || part.kind == FIRE_STATION {
                    0.8
                } else {
                    0.35
                } * towards(road)
                + 0.25 * (len / 12.0).min(1.0)
                + 0.1 * (room / BEFORE).min(1.0);
            if score >= LEAST_SCORE && found.is_none_or(|(f, ..)| score > f) {
                found = Some((score, out, m));
            }
        }
        found.map(|(_, out, m)| (out, m))
    };
    let ways: Vec<(usize, usize, Option<(Point, Point)>)> = (shapes.iter().enumerate())
        .flat_map(|(s, shape)| (shape.parts.iter().enumerate()).map(move |(k, p)| (s, k, p)))
        .filter(|(_, _, p)| matches!(p.kind, BARN | HALL | GARAGE | FIRE_STATION))
        .map(|(s, k, p)| (s, k, best(s, k, p)))
        .collect();
    let without = ways.iter().filter(|w| w.2.is_none()).count();
    let mut before = Vec::new();
    for (s, k, way) in ways {
        let part = &mut shapes[s].parts[k];
        part.way = way.map(|(out, _)| out);
        for d in [APPROACH, 2.5 * APPROACH] {
            before.extend(way.map(|(out, m)| add(m, scale(out, d))));
        }
        // (One the survey has as a business, with no way in: a shed.)
        if part.kind == GARAGE && way.is_none() && part.purpose == Purpose::Business {
            part.kind = SHED;
        }
    }
    let shaped: HashSet<usize> = (shapes.iter().flat_map(|s| &s.covers).copied()).collect();
    for (b, house) in map.houses.iter().enumerate() {
        let Some(front) = house.front.filter(|_| !shaped.contains(&b)) else {
            continue;
        };
        if matches!(kinds[b], BARN | HALL | GARAGE | FIRE_STATION) {
            let (c, axis, hl, hw) = fit(house.outline);
            let across = (-axis.1, axis.0);
            let (a, w) = (dot(front, axis), dot(front, across));
            let (out, half) = if a.abs() > w.abs() {
                (scale(axis, a.signum()), hl)
            } else {
                (scale(across, w.signum()), hw)
            };
            for d in [APPROACH, 2.5 * APPROACH] {
                before.push(add(c, scale(out, half + d)));
            }
        }
    }
    (before, without)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: Build = Build {
        purpose: Purpose::Business,
        address: false,
        area: 150.0,
        eave: 5.0,
        pitch: 45.0,
        works: false,
        beside: false,
    };

    #[test]
    fn businesses_are_told_apart_by_their_build() {
        assert_eq!(by_survey(&BUILD), BARN);
        let hall = Build {
            area: 600.0,
            pitch: 10.0,
            ..BUILD
        };
        assert_eq!(by_survey(&hall), HALL);
        let shed = Build {
            area: 18.0,
            eave: 2.2,
            ..BUILD
        };
        assert_eq!(by_survey(&shed), SHED);
        let garage = Build {
            area: 30.0,
            eave: 2.5,
            beside: true,
            ..BUILD
        };
        assert_eq!(by_survey(&garage), GARAGE);
        let inn = Build {
            address: true,
            ..BUILD
        };
        assert_eq!(by_survey(&inn), HOUSE);
    }

    /// The map's tag wins; a home's outline keeps the barn beside the home part.
    #[test]
    fn a_home_with_a_barn_is_both() {
        assert_eq!(of_part(Some(PLAIN), BARN, false), PLAIN);
        assert_eq!(of_part(Some(HOUSE), BARN, false), HOUSE);
        assert_eq!(of_part(Some(HOUSE), BARN, true), BARN);
        assert_eq!(of_part(None, GARAGE, true), GARAGE);

        let square = |x: f64| vec![(x, 0.0), (x + 10.0, 0.0), (x + 10.0, 10.0), (x, 10.0)];
        let part = |x: f64, purpose| Part {
            id: 0,
            footprint: vec![square(x)],
            ground: 0.0,
            faces: Vec::new(),
            purpose,
            address: false,
            young: false,
            kind: 0,
            tone: 0,
            way: None,
        };
        let mut shapes = [Shape {
            building: 0,
            covers: vec![0],
            parts: vec![part(0.0, Purpose::Home), part(10.0, Purpose::Business)],
        }];
        let outline = [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)];
        let buildings = [Outline {
            points: &outline,
            tag: None,
            survey: None,
        }];
        let owners = owners(&shapes, &buildings);
        let kinds = kinds(&mut shapes, &owners, &buildings, &[true], &|_| false);
        assert_eq!(kinds, [HOUSE]);
        assert_eq!(shapes[0].parts[0].kind, HOUSE);
        assert_ne!(shapes[0].parts[1].kind, HOUSE);
    }
}
