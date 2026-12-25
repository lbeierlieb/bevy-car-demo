//! When each home was built, as one of a few classes (`looks::OLD` to `looks::BLOCK`), for
//! the game to draw an old core, a street of the 1960s and a new estate apart.
//!
//! No source on hand gives a year (OSM has none here), so it's told from what tends to go
//! with one: the survey's register number (a kind given only since the early 2010s: a new
//! house), the roof's pitch, tone and eave, the ground plan, barns around it, how near it is
//! to the church, the road and its neighbour, whether it's one of a pair built alike, its
//! street's name. Each adds to a class's
//! score (`score`); then neighbours pull each other along (`agree`), those on the same
//! street more, so whole streets agree and a mix has grown edges. Flats go by their tag or
//! size alone. Which old homes are half-timbered nothing tells: a share by id among those
//! that could be, more near a church.
//!
//! `BAKE_AGES=<file>` writes what was known of each home and its class, a line each.

use std::collections::HashMap;
use std::fmt::Write;

use crate::Point;
use crate::format::looks;
use crate::gardens::to_segment;
use crate::houses::{BARN, CARPORT, CHURCH, GARAGE, HOUSE};
use crate::roads::Road;
use crate::shapes::{Shape, area};

/// What's known of a home, for `ages`.
#[derive(Clone, Debug, Default)]
pub struct Home {
    /// The building's place in the map's, its middle.
    pub building: usize,
    pub at: Point,
    pub id: u64,
    pub area: f64,
    pub length: f64,
    pub width: f64,
    /// Its lowest eave, its ridge over the ground, its roof's pitch (degrees); 0 without a
    /// shape of the survey's.
    pub eave: f64,
    pub ridge: f64,
    pub pitch: f64,
    pub faces: usize,
    pub young: bool,
    pub tone: u8,
    /// Homes under one shape with it.
    pub barns: usize,
    pub garages: usize,
    pub church: f64,
    /// Its wall to the nearest road's edge, and to the nearest other home (m).
    pub road: f64,
    pub near: f64,
    /// Whether it's one of a pair or row built alike (a post-war estate's).
    pub twin: bool,
    /// Homes within 60 m.
    pub around: usize,
    pub road_class: u8,
    pub levels: f64,
    pub tag: String,
    pub street: String,
}

fn middle(ring: &[Point]) -> Point {
    let n = ring.len().max(1) as f64;
    let sum = ring.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
    (sum.0 / n, sum.1 / n)
}

const CELL: f64 = 32.0;
fn cell(p: Point) -> (i64, i64) {
    ((p.0 / CELL).floor() as i64, (p.1 / CELL).floor() as i64)
}

/// Things by place.
struct Near<T> {
    cells: HashMap<(i64, i64), Vec<(Point, T)>>,
}

impl<T: Copy> Near<T> {
    fn new(items: impl Iterator<Item = (Point, T)>) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<(Point, T)>> = HashMap::new();
        for (p, t) in items {
            cells.entry(cell(p)).or_default().push((p, t));
        }
        Self { cells }
    }

    fn within(&self, p: Point, reach: f64) -> impl Iterator<Item = (f64, Point, T)> + '_ {
        let (lo, hi) = (
            cell((p.0 - reach, p.1 - reach)),
            cell((p.0 + reach, p.1 + reach)),
        );
        (lo.0..=hi.0)
            .flat_map(move |x| (lo.1..=hi.1).map(move |z| (x, z)))
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .map(move |&(q, t)| ((q.0 - p.0).hypot(q.1 - p.1), q, t))
            .filter(move |&(d, ..)| d <= reach)
    }
}

/// The distance between two rings' walls (m; 0 where they touch or cross).
fn gap(a: &[Point], b: &[Point]) -> f64 {
    let one = |a: &[Point], b: &[Point]| {
        a.iter()
            .flat_map(|&p| (0..b.len()).map(move |i| to_segment(p, b[i], b[(i + 1) % b.len()])))
            .fold(f64::MAX, f64::min)
    };
    one(a, b).min(one(b, a))
}

/// A building of the map: its id, outline, storeys, what its tag says.
pub struct Building<'a> {
    pub id: u64,
    pub outline: &'a [Point],
    pub kind: u8,
    pub levels: f64,
    pub tag: &'a str,
}

/// What's known of every home.
pub fn homes(
    shapes: &[Shape],
    owners: &[Vec<usize>],
    buildings: &[Building],
    tones: &[u8],
    roads: &[(&Road, &str)],
) -> Vec<Home> {
    let mut parts: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    let mut barns: Vec<(Point, ())> = Vec::new();
    let mut garages: Vec<(Point, ())> = Vec::new();
    let mut churches: Vec<Point> = Vec::new();
    let mut shaped = vec![false; buildings.len()];
    for (s, (shape, owners)) in shapes.iter().zip(owners).enumerate() {
        for &b in &shape.covers {
            shaped[b] = true;
        }
        for (k, (part, &owner)) in shape.parts.iter().zip(owners).enumerate() {
            let c = middle(&part.footprint[0]);
            match part.kind {
                HOUSE => parts.entry(owner).or_default().push((s, k)),
                BARN if part.area() >= 40.0 => barns.push((c, ())),
                GARAGE | CARPORT => garages.push((c, ())),
                _ => {}
            }
        }
    }
    for (k, b) in buildings.iter().enumerate() {
        let c = middle(b.outline);
        match b.kind {
            CHURCH => churches.push(c),
            BARN if !shaped[k] && area(b.outline) >= 40.0 => barns.push((c, ())),
            GARAGE | CARPORT if !shaped[k] => garages.push((c, ())),
            _ => {}
        }
    }
    let barns = Near::new(barns.into_iter());
    let garages = Near::new(garages.into_iter());
    let homes_at = Near::new(
        (buildings.iter().enumerate())
            .filter(|(_, b)| b.kind == HOUSE && area(b.outline) >= 40.0)
            .map(|(k, b)| (middle(b.outline), k)),
    );
    let street_points =
        Near::new((roads.iter().enumerate()).flat_map(|(r, (road, _))| {
            (0..road.points.len()).map(move |i| (road.points[i], (r, i)))
        }));
    let mut homes: Vec<Home> = (buildings.iter().enumerate())
        .filter(|(_, b)| b.kind == HOUSE && area(b.outline) >= 25.0)
        .map(|(k, b)| {
            let at = middle(b.outline);
            let mine = parts.get(&k).map_or(&[][..], Vec::as_slice);
            let part = |&(s, k): &(usize, usize)| &shapes[s].parts[k];
            let main = (mine.iter().map(part)).max_by(|a, b| a.area().total_cmp(&b.area()));
            let ring = main.map_or(b.outline, |p| p.footprint[0].as_slice());
            let (_, _, hl, hw) = crate::gardens::fit(ring);
            let mut street: Option<(f64, usize)> = None;
            for (_, _, (r, i)) in street_points.within(at, 45.0) {
                let road = roads[r].0;
                let j = (i + 1).min(road.points.len() - 1);
                let d = (0..ring.len())
                    .flat_map(|e| {
                        let (p, q) = (ring[e], ring[(e + 1) % ring.len()]);
                        [p, ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0)]
                    })
                    .map(|p| to_segment(p, road.points[i], road.points[j]))
                    .fold(f64::MAX, f64::min)
                    - road.widths[i] / 2.0;
                if street.is_none_or(|(e, _)| d < e) {
                    street = Some((d, r));
                }
            }
            let near = (homes_at.within(at, 45.0))
                .filter(|&(.., o)| o != k)
                .map(|(.., o)| gap(b.outline, buildings[o].outline))
                .fold(45.0, f64::min);
            Home {
                building: k,
                at,
                id: b.id,
                area: main.map_or(area(b.outline), |_| {
                    mine.iter().map(|p| part(p).area()).sum()
                }),
                length: 2.0 * hl,
                width: 2.0 * hw,
                eave: main.map_or(0.0, |p| p.eave()),
                ridge: main.map_or(0.0, |p| p.heights().fold(0.0, f64::max)),
                pitch: main.map_or(0.0, |p| p.pitch()),
                faces: main.map_or(0, |p| p.faces.iter().filter(|f| f.roof).count()),
                young: main.is_some_and(|p| p.young),
                tone: tones[k],
                barns: barns.within(at, 50.0).count(),
                garages: garages.within(at, 25.0).count(),
                church: (churches.iter())
                    .map(|c| (c.0 - at.0).hypot(c.1 - at.1))
                    .fold(9999.0, f64::min),
                road: street.map_or(45.0, |s| s.0.max(0.0)),
                near,
                twin: false,
                around: homes_at.within(at, 60.0).count(),
                road_class: street.map_or(99, |s| roads[s.1].0.facts.class),
                levels: b.levels,
                tag: b.tag.to_string(),
                street: street.map_or(String::new(), |s| roads[s.1].1.to_string()),
            }
        })
        .collect();
    let places = Near::new(homes.iter().enumerate().map(|(k, h)| (h.at, k)));
    let twins: Vec<bool> = (homes.iter().enumerate())
        .map(|(k, h)| (places.within(h.at, 20.0)).any(|(.., o)| o != k && alike(h, &homes[o])))
        .collect();
    for (home, twin) in homes.iter_mut().zip(twins) {
        home.twin = twin;
    }
    homes
}

/// Whether two homes standing against others are the same house twice.
fn alike(a: &Home, b: &Home) -> bool {
    let small = |h: &Home| h.near < 0.6 && h.area < 150.0;
    small(a)
        && small(b)
        && (0.87..1.15).contains(&(b.area / a.area))
        && (a.pitch - b.pitch).abs() < 2.0
        && (a.ridge - b.ridge).abs() < 0.6
}

/// Parts of street names of old village streets, of the first estates after the war, of
/// later ones.
const OLD_NAMES: [&str; 14] = [
    "haupt", "kirch", "dorf", "markt", "schmied", "mühl", "gasse", "anger", "pfarr", "rathaus",
    "graben", "schloss", "bach", "brunnen",
];
const POSTWAR_NAMES: [&str; 27] = [
    "siedlung",
    "schlesi",
    "sudeten",
    "egerland",
    "flur",
    "garten",
    "jahn",
    "frieden",
    "ahorn",
    "birken",
    "buchen",
    "eichen",
    "fichten",
    "tannen",
    "linden",
    "ulmen",
    "amsel",
    "finken",
    "meisen",
    "drossel",
    "lerchen",
    "mozart",
    "haydn",
    "wagner",
    "goethe",
    "schiller",
    "beethoven",
];
const LATER_NAMES: [&str; 7] = [
    "äcker", "leite", "blick", "ring", "wiese", "steinig", "sonnen",
];

/// The classes neighbours agree on, in the order of the scores: old, post-war, the eighties
/// and nineties, recent.
const CLASSES: [u8; 4] = [looks::OLD, looks::POSTWAR, looks::EIGHTIES, looks::RECENT];
type Scores = [f64; 4];

/// How well each class fits what's known of a home (logarithms: they add up).
fn score(h: &Home) -> Scores {
    let [mut old, mut postwar, mut eighties, mut recent] = [0.0, 0.3, 0.2, -1.0];
    if h.young {
        recent += 5.0;
    }
    // Farmyards.
    let barns = h.barns.min(6) as f64;
    old += 0.45 * barns - 0.8;
    eighties -= 0.15 * barns;
    recent -= 0.2 * barns;
    old += match h.church {
        ..150.0 => 1.0,
        ..300.0 => 0.4,
        ..500.0 => 0.0,
        _ => -0.8,
    };
    if h.eave > 0.0 {
        match h.pitch {
            46.0.. => old += 1.2,
            40.0.. => {
                old += 0.5;
                eighties += 0.6;
            }
            34.0.. => {
                eighties += 0.8;
                postwar += 0.1;
            }
            24.0.. => {
                postwar += 0.9;
                recent += 0.4;
                old -= 0.8;
            }
            10.0.. => {
                recent += 0.8;
                postwar += 0.3;
                old -= 1.5;
            }
            _ => {
                recent += 0.5;
                postwar += 0.4;
                old -= 1.5;
            }
        }
        if h.eave > 5.5 && h.pitch >= 40.0 {
            old += 0.4;
        }
        match h.width {
            ..8.5 => {
                old += 0.6;
                postwar += 0.3;
            }
            ..10.0 => postwar += 0.4,
            ..12.5 => {
                eighties += 0.5;
                recent += 0.1;
            }
            _ => eighties += 0.4,
        }
        if h.length > 14.0 && h.width < 10.0 {
            old += 0.6;
        }
    }
    // At the street, against its neighbour.
    old += match h.road {
        ..1.5 => 1.2,
        ..3.0 => 0.5,
        ..=6.0 => 0.0,
        _ => -0.7,
    };
    old += match h.near {
        ..1.0 => 0.5,
        ..=6.0 => 0.0,
        _ => -0.4,
    };
    if h.twin {
        old -= 1.6;
        postwar += 0.9;
    }
    if h.barns == 0 && h.church > 300.0 {
        old -= 1.0;
    }
    if h.garages > 0 {
        old -= 0.4;
        eighties += 0.2;
    }
    match h.tone {
        looks::DARK | looks::GREY => {
            recent += 0.9;
            old -= 0.6;
        }
        looks::WEATHERED => {
            recent -= 1.0;
            old += 0.3;
        }
        _ => {}
    }
    let street = h.street.to_lowercase();
    let named = |names: &[&str]| names.iter().any(|n| street.contains(n));
    if named(&POSTWAR_NAMES) {
        postwar += 0.6;
        old -= 0.8;
    } else if named(&LATER_NAMES) {
        eighties += 0.4;
        recent += 0.2;
        old -= 0.8;
    } else if named(&OLD_NAMES) {
        old += 0.8;
    }
    [old, postwar, eighties, recent]
}

/// How strongly neighbours pull a home to their class, how far (m) and how much more on the
/// same street.
const PULL: f64 = 2.4;
const REACH: f64 = 25.0;
const SAME_STREET: f64 = 1.8;
const OTHER_STREET: f64 = 0.8;

fn shares(scores: Scores) -> Scores {
    let most = scores.iter().copied().fold(f64::MIN, f64::max);
    let e = scores.map(|s| (s - most).exp());
    let sum: f64 = e.iter().sum();
    e.map(|x| x / sum)
}

/// Each home's share of each class once neighbours have pulled each other along.
fn agree(homes: &[Home], scores: &[Scores]) -> Vec<Scores> {
    let places = Near::new(homes.iter().enumerate().map(|(k, h)| (h.at, k)));
    let near: Vec<Vec<(usize, f64)>> = (homes.iter().enumerate())
        .map(|(k, h)| {
            (places.within(h.at, 70.0))
                .filter(|&(.., o)| o != k)
                .map(|(d, _, o)| {
                    let same = !h.street.is_empty() && h.street == homes[o].street;
                    let by = if same { SAME_STREET } else { OTHER_STREET };
                    (o, (-d / REACH).exp() * by)
                })
                .collect()
        })
        .collect();
    let mut now: Vec<Scores> = scores.iter().map(|&s| shares(s)).collect();
    for _ in 0..20 {
        now = (near.iter().zip(scores))
            .map(|(near, own)| {
                let all: f64 = 0.35 + near.iter().map(|n| n.1).sum::<f64>();
                shares(std::array::from_fn(|c| {
                    let pull: f64 = near.iter().map(|&(o, w)| w * now[o][c]).sum();
                    own[c] + PULL * pull / all
                }))
            })
            .collect();
    }
    now
}

/// Whether it's a block of flats: tagged so and big enough, or far too tall and big for a
/// house, away from farms and the church.
fn flats(h: &Home) -> bool {
    let tagged = h.tag == "apartments" && h.area >= 180.0 && !(0.1..5.0).contains(&h.eave);
    let big = h.eave >= 7.5 && h.area >= 260.0 && h.barns < 2 && h.church > 150.0;
    tagged || big || h.levels >= 4.0
}

/// Whether an old home shows its timber frame: a share by id of those with a steep roof and
/// of a house's size, more round a church.
fn timbered(h: &Home) -> bool {
    let village = h.barns > 0 || h.church < 250.0;
    let could = village && h.pitch >= 40.0 && h.area < 260.0 && h.width < 13.0;
    let mut x = (h.id as u32)
        .wrapping_mul(2_654_435_761)
        .wrapping_add(283_521);
    x = (x ^ (x >> 16)).wrapping_mul(0x45d9_f3b);
    x ^= x >> 16;
    let share = if h.church < 200.0 { 0.32 } else { 0.14 };
    could && f64::from(x) / f64::from(u32::MAX) < share
}

/// Every home's class (as `homes`).
pub fn classes(homes: &[Home]) -> Vec<u8> {
    let scores: Vec<Scores> = homes.iter().map(score).collect();
    (homes.iter().zip(agree(homes, &scores)))
        .map(|(h, shares)| {
            let best = (0..4).max_by(|&a, &b| shares[a].total_cmp(&shares[b]));
            match CLASSES[best.unwrap_or(1)] {
                _ if flats(h) => looks::BLOCK,
                looks::OLD if timbered(h) => looks::TIMBERED,
                class => class,
            }
        })
        .collect()
}

/// A line for the log: how many homes of each class.
pub fn counts(classes: &[u8]) -> String {
    let of = |c: u8| classes.iter().filter(|&&k| k == c).count();
    format!(
        "{} homes by age: {} old, {} half-timbered, {} post-war, {} of the 80s and 90s, \
         {} recent, {} blocks of flats",
        classes.len(),
        of(looks::OLD),
        of(looks::TIMBERED),
        of(looks::POSTWAR),
        of(looks::EIGHTIES),
        of(looks::RECENT),
        of(looks::BLOCK)
    )
}

/// What `BAKE_AGES` writes: tab-separated, the class first, the outline last.
pub fn dump(homes: &[Home], classes: &[u8], buildings: &[Building]) -> String {
    let mut out = String::new();
    for (h, class) in homes.iter().zip(classes) {
        let _ = write!(
            out,
            "{class}\t{}\t{:.1}\t{:.1}\t{}\t{:.1}\t{:.1}\t{:.1}\t{:.2}\t{:.2}\t{:.1}\t{}\t{}\t{}\t{}\t{}\t{:.0}\t{:.1}\t{:.1}\t{}\t{}\t{}\t{}\t{}\t",
            h.building,
            h.at.0,
            h.at.1,
            h.id,
            h.area,
            h.length,
            h.width,
            h.eave,
            h.ridge,
            h.pitch,
            h.faces,
            u8::from(h.young),
            h.tone,
            h.barns,
            h.garages,
            h.church,
            h.road,
            h.near,
            h.around,
            h.road_class,
            h.levels,
            h.tag,
            h.street
        );
        for p in buildings[h.building].outline {
            let _ = write!(out, "{:.1} {:.1} ", p.0, p.1);
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of homes 20 m apart on one street, each as `home` makes it.
    fn row(n: usize, home: impl Fn(usize) -> Home) -> Vec<Home> {
        (0..n)
            .map(|k| Home {
                at: (20.0 * k as f64, 0.0),
                id: k as u64,
                street: "Am Hang".into(),
                ..home(k)
            })
            .collect()
    }

    fn old() -> Home {
        Home {
            area: 120.0,
            length: 15.0,
            width: 8.0,
            eave: 5.6,
            pitch: 48.0,
            barns: 5,
            church: 90.0,
            road: 1.0,
            near: 0.5,
            tone: looks::WEATHERED,
            ..Home::default()
        }
    }

    fn postwar() -> Home {
        Home {
            area: 90.0,
            length: 10.0,
            width: 9.0,
            eave: 5.2,
            pitch: 28.0,
            church: 700.0,
            road: 7.0,
            near: 12.0,
            ..Home::default()
        }
    }

    #[test]
    fn a_farm_an_estate_and_a_new_street_are_told_apart() {
        let farms = classes(&row(6, |_| old()));
        assert!((farms.iter()).all(|&c| matches!(c, looks::OLD | looks::TIMBERED)));
        assert_eq!(classes(&row(6, |_| postwar())), [looks::POSTWAR; 6]);
        let new = row(6, |_| Home {
            young: true,
            ..postwar()
        });
        assert_eq!(classes(&new), [looks::RECENT; 6]);
    }

    /// Pairs of steep houses built alike are an estate's, not a village's.
    #[test]
    fn twins_are_no_farmhouses() {
        let steep = |twin| {
            row(6, |_| Home {
                pitch: 46.0,
                near: 0.0,
                church: 400.0,
                road: 5.0,
                twin,
                ..postwar()
            })
        };
        assert_eq!(classes(&steep(true)), [looks::POSTWAR; 6]);
        assert!(alike(&steep(true)[0], &steep(true)[1]));
    }

    /// One odd roof in a street doesn't make a house of another age; one the register
    /// says is new stays new among old ones.
    #[test]
    fn a_street_agrees_but_a_new_house_stands_out() {
        let steep = row(9, |k| Home {
            pitch: if k == 4 { 42.0 } else { 28.0 },
            width: if k == 4 { 11.0 } else { 9.0 },
            ..postwar()
        });
        assert_eq!(classes(&steep), [looks::POSTWAR; 9]);
        let gap = classes(&row(9, |k| Home {
            young: k == 4,
            pitch: if k == 4 { 24.0 } else { 28.0 },
            ..postwar()
        }));
        assert_eq!((gap[3], gap[4], gap[5]), (3, looks::RECENT, 3));
    }

    #[test]
    fn flats_go_by_their_tag_and_size() {
        let block = Home {
            tag: "apartments".into(),
            area: 300.0,
            eave: 8.0,
            ..postwar()
        };
        assert_eq!(classes(&row(1, |_| block.clone())), [looks::BLOCK]);
        // (A small house split into flats is a house.)
        let small = Home {
            area: 120.0,
            ..block
        };
        assert_eq!(classes(&row(1, |_| small.clone())), [looks::POSTWAR]);
    }
}
