//! The street space and the yards where the parcel map is traced (`parcels.rs`): what the
//! plots, gardens, borders and the villages' ground go by there instead of their own rules.
//! User's decisions: the property lines say where the street ends, the aerial photo what is
//! grass or paving inside a yard.
//!
//! - **Yards** (`Yards`): a parcel, and with it the parcels without a home of their own
//!   beside it (its garden, its barn's: `ADOPT`), so nothing fences a home off from its own
//!   garden.
//! - **Borders** (`borders`): fences, hedges and walls on the property lines, by the plots'
//!   distance rules (off roads, houses, drives, corners). Along the street only where the
//!   photo shows lawn behind it, in one piece from a corner to the drive or the gate; between
//!   two yards none where both are paved (`open`). The survey's walls as they stand.
//! - **The ground** (`ground`), half a metre a cell over all the listed places at once: in the
//!   street's parcels everything beside the carriageway is paved, but verges (`VERGE`) stay
//!   green, away from it (`VERGE_FAR`) any green the photo shows, and banks (`BANK`) always;
//!   in a yard what the photo shows, smoothed inside its lines and without patches smaller
//!   than `PATCH`.
//! - **Its borders** (`outlined`, `outlines.rs`) are lines, not cells' steps.
//! - **Edgings** (`edgings`): a row of setts along the carriageways' edges where it's paved
//!   beside them, a narrow kerb along the property lines between paving and green (none
//!   where paving meets paving), only seen.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::Point;
use crate::fences::{Fence, FenceKind};
use crate::format::{class, village};
use crate::gardens::{add, scale};
use crate::outlines::{self, Border};
use crate::parcels::{Line, Parcels, Runs, straighten};
use crate::plots::{self, GATE, Map, Plot, STEP, hard};
use crate::roads::RoadKind;

/// A parcel without a home, up to this big (m²), goes with the home's it shares its longest
/// line with, this long at least (m).
const ADOPT: f64 = 2500.0;
const ADOPT_ALONG: f64 = 8.0;
/// Borders in pieces of about this long (m) are judged by the ground this far either side.
const PIECE: f64 = 3.0;
const READ: f64 = 3.0;
/// A border's piece shorter than this is left out (between two yards or at the back: the
/// second), and a gap the photo makes in a front fence shorter than this closed (m).
const SHORTEST: f64 = 4.0;
const SHORTEST_SIDE: f64 = 8.0;
const CLOSED: f64 = 2.5;
/// A raised sidewalk shorter than this in the street space is left out (m).
const SIDEWALK: f64 = 25.0;
/// ...if a house stopped it this near one of its ends (m).
const BROKEN_BY: f64 = 25.0;
/// The survey's walls' height (m).
const WALL: f64 = 1.2;

/// The ground's cell (m).
const HALF: f64 = 0.5;
/// The photo this near a line may show what's beyond it (cells).
const LINE: usize = 1;
/// How much farther the street's paving is than it is (cells), for what isn't seen in a yard.
const PAVING_IN: usize = 3;
/// The majority round a cell of a yard is taken this far (cells), this many times.
const ROUND: i64 = 3;
const PASSES: usize = 3;
/// What's seen of one kind in a yard in a patch smaller than this isn't told by (m²).
const SPECK: f64 = 6.0;
/// The street space takes the yard's paving where it's this narrow (cells, to the line and
/// to the carriageway).
const NARROW: u16 = 2;
/// A patch smaller than this in a yard takes what's most round it (m²)...
const PATCH: f64 = 12.0;
/// ...soil (the photo takes a lawn dried up in high summer for it) smaller than this...
const SOIL_PATCH: f64 = 60.0;
/// ...and paving of one kind in another smaller than this.
const PAVED_PATCH: f64 = 45.0;
/// Green in the street space stays where it's this wide (cells: twice this and one) and big
/// (m²).
const VERGE: i64 = 2;
const VERGE_LEAST: f64 = 25.0;
/// Green this far from the carriageway (cells), on squares, greens and the paths' own strips,
/// stays however narrow.
const VERGE_FAR: u16 = 16;
/// Paving in such green in a patch smaller than this isn't there (m²).
const PAVED_SCRAP: f64 = 25.0;
/// The street space is a bank, never paved (its trees' shade looks like paving), nor a yard
/// where the photo doesn't tell, where the ground climbs at least this much (m per m) along
/// all of three steps of `BANK_STEP` (m): a retaining wall is steep only once.
const BANK: f64 = 0.2;
const BANK_STEP: f64 = 1.0;
/// Its foot and its top go with it, this far (cells), if it's big (`VERGE_LEAST`).
const BANK_FOOT: i64 = 5;
/// This near a house (m) a slope is a yard or a forecourt like any other.
const BANK_HOUSE: f64 = 4.0;
/// A parcel with no home at a street, mostly mapped as grass and no bigger than this (m²), is a
/// green: so is mapped grass in the street space, both only with built-up land round most of
/// them (no road's verge or meadow outside). Beside it the street space belongs to its
/// ground this far (cells).
const GREEN_MOST: f64 = 6000.0;
const GREEN_ROUND: usize = 8;
/// Green along a house's wall narrower than this before paving is paved too (cells).
const BY_WALL: i64 = 3;
/// The ground before a house goes on this far under it (cells).
const UNDER_WALL: usize = 2;
/// The street space is asphalt, not pavers, where the photo shows mostly that this far round
/// (cells) and it reaches this far from the carriageway (cells).
const WIDE: i64 = 8;
const WIDE_ROOM: u16 = 6;

/// Edgings shorter than these are left out (m): kerbstones at a property line, setts along a
/// carriageway, which close gaps up to `KERB_GAP`.
const KERB_LEAST: f64 = 2.0;
const SETTS_LEAST: f64 = 4.0;
const KERB_GAP: f64 = 5.0;
/// No setts where a green or a verge begins this near the carriageway (m).
const BEFORE_GREEN: f64 = 10.0;
/// The setts reach this far onto the carriageway (m), so no ground shows between.
const LAPPED: f64 = 0.05;

/// The parcels as the plots see them.
pub struct Yards {
    pub parcels: Parcels,
    /// Per parcel the one it goes with (itself, or the home's beside it); `None` for the
    /// street's and those not wholly known.
    of: Vec<Option<u32>>,
    /// The parcels with a home on them.
    homes: BTreeSet<u32>,
    /// The ground, once laid (`lay`).
    pub ground: Option<Ground>,
}

impl Yards {
    /// The yards, `homes` the parcels with a home on them, `village` whether the land at a
    /// point is built-up.
    pub fn new(parcels: Parcels, homes: &BTreeSet<u32>, village: &dyn Fn(Point) -> bool) -> Self {
        let known = |k: u32| parcels.list[k as usize].whole && !parcels.street[k as usize];
        let mut of: Vec<Option<u32>> = (0..parcels.list.len() as u32)
            .map(|k| known(k).then_some(k))
            .collect();
        let mut along: BTreeMap<u32, BTreeMap<u32, f64>> = BTreeMap::new();
        for l in &parcels.lines {
            for (a, b) in [(l.sides[0], l.sides[1]), (l.sides[1], l.sides[0])] {
                if known(a) && !homes.contains(&a) && homes.contains(&b) {
                    let m = l.points[l.points.len() / 2];
                    let built = village(l.points[0]) || village(m);
                    if built && parcels.list[a as usize].area <= ADOPT {
                        *along.entry(a).or_default().entry(b).or_default() += length(&l.points);
                    }
                }
            }
        }
        for (a, homes) in along {
            let best = homes.iter().max_by(|x, y| x.1.total_cmp(y.1));
            if let Some((&home, &length)) = best
                && length >= ADOPT_ALONG
            {
                of[a as usize] = Some(home);
            }
        }
        Self {
            parcels,
            of,
            homes: homes.clone(),
            ground: None,
        }
    }

    /// Lays the ground (`ground`; `lo` the map's corner).
    pub fn lay(mut self, map: &Map, lo: Point) -> Self {
        self.ground = Some(Ground {
            places: (self.parcels.groups().iter())
                .map(|tiles| ground(map, &self, tiles, lo))
                .collect(),
        });
        self
    }

    /// The ground's class at a point as laid.
    pub fn class(&self, p: Point) -> Option<u8> {
        Some(self.ground.as_ref()?.at(p)?.0)
    }

    /// The yard at a point: none in the street, off the places listed, or in a parcel
    /// reaching past them.
    pub fn at(&self, p: Point) -> Option<u32> {
        self.of[self.parcels.at(p)? as usize]
    }

    pub fn street(&self, p: Point) -> bool {
        (self.parcels.at(p)).is_some_and(|k| self.parcels.street[k as usize])
    }

    /// The yard an outline stands in: most of its inside.
    pub fn under(&self, outline: &[Point]) -> Option<u32> {
        most(outline, |p| self.at(p))
    }

    /// The property lines of a yard (those inside it left out).
    fn lines(&self) -> impl Iterator<Item = (&Line, [Option<u32>; 2])> {
        (self.parcels.lines.iter())
            .map(|l| (l, l.sides.map(|s| self.of[s as usize])))
            .filter(|(_, sides)| sides[0].is_none() || sides[0] != sides[1])
    }

    /// Per yard its property lines along streets, those running on into each other joined.
    pub fn fronts(&self) -> BTreeMap<u32, Vec<Vec<Point>>> {
        let mut out: BTreeMap<u32, Vec<Vec<Point>>> = BTreeMap::new();
        for l in &self.parcels.lines {
            let street = l.sides.map(|s| self.parcels.street[s as usize]);
            let yard = match street {
                [true, false] => self.of[l.sides[1] as usize],
                [false, true] => self.of[l.sides[0] as usize],
                _ => None,
            };
            if let Some(y) = yard {
                out.entry(y).or_default().push(l.points.clone());
            }
        }
        for lines in out.values_mut() {
            *lines = joined(std::mem::take(lines));
        }
        out
    }

    /// Per yard its property lines' points.
    pub fn rims(&self) -> HashMap<u32, Vec<Point>> {
        let mut out: HashMap<u32, Vec<Point>> = HashMap::new();
        for (l, sides) in self.lines() {
            for s in sides.into_iter().flatten() {
                out.entry(s).or_default().extend(&l.points);
            }
        }
        out
    }
}

/// Lines joined end to end where they meet.
fn joined(mut lines: Vec<Vec<Point>>) -> Vec<Vec<Point>> {
    let meet = |a: Point, b: Point| (a.0 - b.0).hypot(a.1 - b.1) < 0.05;
    let mut out: Vec<Vec<Point>> = Vec::new();
    while !lines.is_empty() {
        let mut line = lines.remove(0);
        while let Some((k, at_end, turned)) = (lines.iter().enumerate()).find_map(|(k, l)| {
            let (a, b) = (l[0], l[l.len() - 1]);
            let (start, end) = (line[0], line[line.len() - 1]);
            if meet(end, a) {
                Some((k, true, false))
            } else if meet(end, b) {
                Some((k, true, true))
            } else if meet(start, b) {
                Some((k, false, false))
            } else {
                meet(start, a).then_some((k, false, true))
            }
        }) {
            let mut other = lines.remove(k);
            if turned {
                other.reverse();
            }
            if at_end {
                line.extend(&other[1..]);
            } else {
                other.pop();
                other.extend(line);
                line = other;
            }
        }
        out.push(line);
    }
    out
}

/// What `of` says on most of an outline's inside (a lattice of half metres; some may say
/// nothing), if it's half of it at least.
pub fn most<T: Copy + Ord>(outline: &[Point], of: impl Fn(Point) -> Option<T>) -> Option<T> {
    let (lo, hi) = crate::shapes::bounds(outline);
    let mut votes: BTreeMap<T, usize> = BTreeMap::new();
    let mut all = 0;
    let mut z = lo.1 + 0.25;
    while z < hi.1 {
        let mut x = lo.0 + 0.25;
        while x < hi.0 {
            if crate::terrain::inside(outline, (x, z)) {
                all += 1;
                if let Some(t) = of((x, z)) {
                    *votes.entry(t).or_default() += 1;
                }
            }
            x += 0.5;
        }
        z += 0.5;
    }
    (votes.into_iter())
        .max_by_key(|&(_, n)| n)
        .filter(|&(_, n)| 2 * n >= all)
        .map(|(t, _)| t)
}

/// Whether a sidewalk beside a road is only a short bit in the traced street space that
/// the houses (where they `stopped` it) left of a longer one.
pub fn sidewalk_bit(parcels: &Parcels, points: &[Point], stopped: &[Point]) -> bool {
    let middle = parcels.at(points[points.len() / 2]);
    let near = |p: Point| (stopped.iter()).any(|s| (s.0 - p.0).hypot(s.1 - p.1) < BROKEN_BY);
    length(points) < SIDEWALK
        && middle.is_some_and(|k| parcels.street[k as usize])
        && (near(points[0]) || near(points[points.len() - 1]))
}

fn length(points: &[Point]) -> f64 {
    points
        .windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum()
}

/// Points about `step` apart along a line, its corners kept.
pub fn along(points: &[Point], step: f64) -> Vec<Point> {
    let mut out = vec![points[0]];
    for s in points.windows(2) {
        let (a, b) = (s[0], s[1]);
        let n = ((b.0 - a.0).hypot(b.1 - a.1) / step).ceil().max(1.0) as usize;
        for k in 1..=n {
            let t = k as f64 / n as f64;
            out.push(add(a, scale((b.0 - a.0, b.1 - a.1), t)));
        }
    }
    out
}

/// The way across a line at its point `i` (unit).
fn across(points: &[Point], i: usize) -> Point {
    let (a, b) = (
        points[i.saturating_sub(1)],
        points[(i + 1).min(points.len() - 1)],
    );
    let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
    (-(b.1 - a.1) / l, (b.0 - a.0) / l)
}

/// What the photo shows one side of a line's points: mostly hard ground, mostly green, or
/// too little.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Hard,
    Green,
    Unseen,
}

fn side(yards: &Yards, points: &[Point], range: std::ops::Range<usize>, sign: f64) -> Side {
    let (mut told, mut paved, mut all) = (0usize, 0usize, 0usize);
    for i in range {
        let n = scale(across(points, i), sign);
        let mut d = 0.75;
        while d <= READ {
            all += 1;
            if let Some(c) = yards.class(add(points[i], scale(n, d))) {
                told += 1;
                paved += usize::from(hard(c));
            }
            d += HALF;
        }
    }
    if told * 3 < all || told < 3 {
        Side::Unseen
    } else if 2 * paved >= told {
        Side::Hard
    } else {
        Side::Green
    }
}

/// Runs of points kept, as long as `least` at least.
fn runs(points: &[Point], keep: &[bool], least: f64) -> Vec<Vec<Point>> {
    let mut out = Vec::new();
    let mut run = Vec::new();
    for (p, k) in points.iter().zip(keep) {
        if *k {
            run.push(*p);
        } else if !run.is_empty() {
            out.push(std::mem::take(&mut run));
        }
    }
    out.push(run);
    out.retain(|r| r.len() > 1 && length(r) >= least);
    out
}

/// The fences and hedges on the property lines, each with whether it's a side or rear border
/// (else it's a front's). `clear` tells whether a fence this thick may stand at a point;
/// `gates` are where the paths to the doors begin.
pub fn borders(
    map: &Map,
    yards: &Yards,
    plots: &[Plot],
    gates: &[Point],
    clear: &dyn Fn(Point, f64) -> bool,
) -> Vec<(Fence, bool)> {
    let mut homes: BTreeMap<u32, Vec<&Plot>> = BTreeMap::new();
    for p in plots {
        if let Some(y) = p.yard_id() {
            homes.entry(y).or_default().push(p);
        }
    }
    let id_of = |y: u32| (homes[&y].iter()).map(|p| map.houses[p.house].id).min();
    let age_of = |y: u32| {
        (homes[&y].iter())
            .map(|p| &map.houses[p.house])
            .min_by_key(|h| h.id)
            .map_or(0, |h| h.age)
    };
    let farm = |y: u32| homes[&y].iter().any(|p| p.farm);
    // The gates by squares.
    let square = |p: Point| ((p.0 / GATE).floor() as i64, (p.1 / GATE).floor() as i64);
    let mut gates_in: HashMap<(i64, i64), Vec<Point>> = HashMap::new();
    for &g in gates {
        gates_in.entry(square(g)).or_default().push(g);
    }
    let mut out: Vec<(Fence, bool)> = Vec::new();
    // (The lines from the longest: where two run alongside the long one stays.)
    let mut lines: Vec<(&Line, [Option<u32>; 2])> = yards.lines().collect();
    lines.sort_by(|a, b| length(&b.0.points).total_cmp(&length(&a.0.points)));
    for pass in [true, false] {
        for &(line, sides) in &lines {
            let street = line.sides.map(|s| yards.parcels.street[s as usize]);
            let front = street[0] || street[1];
            if front != pass || (street[0] && street[1]) {
                continue;
            }
            let lived: Vec<u32> = (sides.iter().flatten().copied())
                .filter(|y| homes.contains_key(y))
                .collect();
            // (A farm's yard is open to the street and has no border of its own.)
            let fenced: Vec<u32> = lived.iter().copied().filter(|&y| !farm(y)).collect();
            let Some(&first) = fenced.first() else {
                continue;
            };
            let id = id_of(first).unwrap();
            let points = along(&line.points, STEP);
            let n = points.len();
            let middle = points[n / 2];
            let (kind, height) = if front {
                plots::front_style(id, age_of(first))
            } else if lived.len() == 2 {
                let other = id_of(if lived[0] == first {
                    lived[1]
                } else {
                    lived[0]
                })
                .unwrap();
                plots::border_style(id.min(other) ^ id.max(other).rotate_left(23))
            } else if yards.at(middle).is_none()
                || [-2.0, 2.0].iter().any(|&d| {
                    let p = add(middle, scale(across(&points, n / 2), d));
                    (class::FARMLAND..=class::WATER).contains(&(map.land)(p))
                })
            {
                plots::field_style(id)
            } else {
                plots::border_style(id ^ 0x5bd1_e995 ^ u64::from(line.sides[0] ^ line.sides[1]))
            };
            let thick = plots::thickness(kind);
            // Which side is the fenced yard's.
            let own = fenced
                .iter()
                .filter_map(|&y| {
                    let votes = (0..n).step_by(3).fold(0i32, |v, i| {
                        let a = across(&points, i);
                        let at = |s: f64| yards.at(add(points[i], scale(a, s))) == Some(y);
                        v + i32::from(at(0.6)) - i32::from(at(-0.6))
                    });
                    (votes != 0).then(|| f64::from(votes.signum()))
                })
                .next()
                .unwrap_or(1.0);
            // By the photo, piece by piece.
            let pieces = ((length(&points) / PIECE).round() as usize).max(1);
            let mut open = vec![false; n];
            for k in 0..pieces {
                let range = n * k / pieces..(n * (k + 1) / pieces).max(n * k / pieces + 1);
                let (a, b) = (
                    side(yards, &points, range.clone(), own),
                    side(yards, &points, range.clone(), -own),
                );
                let gone = if front {
                    a == Side::Hard
                } else {
                    // (Paved both sides, or as far as it's seen: one yard, or two open to
                    // each other.)
                    matches!(
                        (a, b),
                        (Side::Hard, Side::Hard | Side::Unseen) | (Side::Unseen, Side::Hard)
                    )
                };
                for o in &mut open[range] {
                    *o = gone;
                }
            }
            // (No hole for a trodden spot.)
            let mut i = 0;
            while i < n {
                let mut j = i;
                while j < n && open[j] {
                    j += 1;
                }
                if j > i && i > 0 && j < n && length(&points[i..j]) < CLOSED {
                    open[i..j].fill(false);
                }
                i = j.max(i + 1);
            }
            let near = |p: Point| {
                (fenced.iter().flat_map(|y| &homes[y]))
                    .find(|plot| plot.in_ring(p, -1.0))
                    .copied()
            };
            let mut keep = vec![false; n];
            let mut low = vec![false; n];
            for i in 0..n {
                let p = points[i];
                let Some(plot) = near(p).filter(|_| !open[i]) else {
                    continue;
                };
                let gate = || {
                    let (x, z) = square(p);
                    (z - 1..=z + 1)
                        .flat_map(|z| (x - 1..=x + 1).map(move |x| (x, z)))
                        .filter_map(|s| gates_in.get(&s))
                        .flatten()
                        .any(|g| (g.0 - p.0).hypot(g.1 - p.1) < GATE / 2.0)
                };
                let built = (map.land)(p) != class::FOREST;
                keep[i] = built && clear(p, thick) && !(front && gate());
                let (_, d) = plot.frame.local(p);
                low[i] = !plot.far && d < plot.house_span.2;
            }
            for run in runs(&points, &keep, if front { SHORTEST } else { SHORTEST_SIDE }) {
                // (Lower in front of the house.)
                let at = |p: &Point| points.iter().position(|q| q == p).unwrap();
                let mut start = 0;
                for i in 1..=run.len() {
                    let ends = i == run.len();
                    if !ends && low[at(&run[i])] == low[at(&run[start])] {
                        continue;
                    }
                    let piece = &run[start..(i + 1).min(run.len())];
                    let height = if low[at(&run[start])] {
                        height.min(plots::FRONT_HIGHEST)
                    } else {
                        height
                    };
                    if piece.len() > 1 {
                        out.push((
                            Fence {
                                way: 0,
                                home: None,
                                kind,
                                height,
                                width: 0.0,
                                points: piece.to_vec(),
                            },
                            !front,
                        ));
                    }
                    start = i;
                }
            }
        }
    }
    out
}

/// The survey's walls (not lines of parcels: walls as they stand) where one may stand.
pub fn walls(yards: &Yards, clear: &dyn Fn(Point, f64) -> bool) -> Vec<Fence> {
    let thick = plots::thickness(FenceKind::Wall);
    (yards.parcels.walls.iter())
        .flat_map(|w| {
            let points = along(w, STEP);
            let keep: Vec<bool> = points.iter().map(|&p| clear(p, thick)).collect();
            runs(&points, &keep, SHORTEST)
        })
        .map(|points| Fence {
            way: 0,
            home: None,
            kind: FenceKind::Wall,
            height: WALL,
            width: 0.0,
            points,
        })
        .collect()
}

// ---------------------------------------------------------------------------------------
// The ground.

/// The street space's and the yards' ground, a piece per group of listed tiles.
pub struct Ground {
    places: Vec<Place>,
}

/// The ground over the rectangle round a group of tiles.
struct Place {
    lo: Point,
    size: (usize, usize),
    /// Per cell its class (`village`), `NONE` where the parcels aren't known.
    kinds: Runs<u8>,
    /// Per cell its zone: `STREET`, a yard or `NOWHERE`.
    zone: Runs<u32>,
    /// Per cell whether it's a green's (1).
    green: Runs<u8>,
    /// The lines its borders take through its cells, once outlined (`outlined`).
    borders: HashMap<u32, Border>,
}

impl Place {
    fn cell(&self, p: Point) -> Option<(usize, usize)> {
        let (x, z) = ((p.0 - self.lo.0) / HALF, (p.1 - self.lo.1) / HALF);
        (x >= 0.0 && z >= 0.0 && (x as usize) < self.size.0 && (z as usize) < self.size.1)
            .then_some((x as usize, z as usize))
    }
}

impl Ground {
    /// The class at a point (`village`) and whether it's street space.
    pub fn at(&self, p: Point) -> Option<(u8, bool)> {
        self.places.iter().find_map(|place| {
            let (x, z) = place.cell(p)?;
            let kind = place.kinds.at(x, z);
            (kind != village::NONE).then(|| (kind, place.zone.at(x, z) == STREET))
        })
    }

    /// Whether a point is on a green or right beside it (`GREEN_MOST`).
    pub fn green(&self, p: Point) -> bool {
        (self.places.iter()).any(|q| q.cell(p).is_some_and(|(x, z)| q.green.at(x, z) == 1))
    }

    /// The line through the cell at a point.
    pub fn border(&self, p: Point) -> Option<Border> {
        self.places.iter().find_map(|place| {
            let (x, z) = place.cell(p)?;
            place.borders.get(&((z * place.size.0 + x) as u32)).copied()
        })
    }
}

const UNSEEN: u8 = 0xff;
const STREET: u32 = u32::MAX - 1;
const NOWHERE: u32 = u32::MAX;

/// Cells of a grid `nx` wide in connected patches of one zone for which `same` holds.
fn patches(zone: &[u32], nx: usize, of: &dyn Fn(usize) -> Option<u8>) -> Vec<(u8, Vec<usize>)> {
    let mut done = vec![false; zone.len()];
    let mut out = Vec::new();
    for start in 0..zone.len() {
        let Some(kind) = of(start).filter(|_| !done[start]) else {
            continue;
        };
        done[start] = true;
        let mut cells = vec![start];
        let mut i = 0;
        while i < cells.len() {
            let k = cells[i];
            i += 1;
            for d in around(k, nx, zone.len()) {
                if !done[d] && zone[d] == zone[k] && of(d) == Some(kind) {
                    done[d] = true;
                    cells.push(d);
                }
            }
        }
        out.push((kind, cells));
    }
    out
}

fn around(k: usize, nx: usize, all: usize) -> impl Iterator<Item = usize> {
    let x = k % nx;
    [
        (x > 0).then(|| k - 1),
        (x + 1 < nx).then(|| k + 1),
        (k >= nx).then(|| k - nx),
        (k + nx < all).then_some(k + nx),
    ]
    .into_iter()
    .flatten()
}

/// The unseen cells take the nearest seen one's class in their zone.
fn fill(kinds: &mut [u8], zone: &[u32], nx: usize) {
    let mut queue: std::collections::VecDeque<usize> = (0..kinds.len())
        .filter(|&k| zone[k] != NOWHERE && kinds[k] != UNSEEN)
        .collect();
    while let Some(k) = queue.pop_front() {
        for d in around(k, nx, zone.len()) {
            if kinds[d] == UNSEEN && zone[d] == zone[k] {
                kinds[d] = kinds[k];
                queue.push_back(d);
            }
        }
    }
}

/// The yards' cells of green slivers between a house's wall and paving (`BY_WALL`), with the
/// paving's class.
fn by_walls(
    map: &Map,
    kinds: &[u8],
    zone: &[u32],
    nx: usize,
    middle: &dyn Fn(usize) -> Point,
) -> Vec<(usize, u8)> {
    let (all, nz) = (kinds.len(), kinds.len() / nx);
    // The green cells in no square of `BY_WALL` cells of green out of doors.
    let open: Vec<bool> = (0..all)
        .map(|k| {
            zone[k] != NOWHERE
                && kinds[k] == village::LAWN
                && map.house_at(middle(k), 0.0, |_| false).is_none()
        })
        .collect();
    let n = BY_WALL as usize;
    let mut wide = vec![false; all];
    for z in 0..=nz - n {
        for x in 0..=nx - n {
            let mut cells = (0..n * n).map(|i| (z + i / n) * nx + x + i % n);
            if cells.clone().all(|k| open[k]) {
                cells.by_ref().for_each(|k| wide[k] = true);
            }
        }
    }
    let mut out = Vec::new();
    for (_, cells) in patches(zone, nx, &|k| {
        (zone[k] < STREET && open[k] && !wide[k]).then_some(1)
    }) {
        let (mut wall, mut beside) = (false, [0usize; village::COUNT as usize]);
        for d in cells.iter().flat_map(|&k| around(k, nx, all)) {
            if zone[d] == NOWHERE {
                continue;
            }
            if hard(kinds[d]) {
                beside[usize::from(kinds[d])] += 1;
            }
            wall |= !open[d]
                && kinds[d] == village::LAWN
                && map.house_at(middle(d), 0.0, |_| false).is_some();
        }
        let best = (1..beside.len()).max_by_key(|&c| (beside[c], c)).unwrap();
        // (Paving along most of it, not just at its end.)
        if wall && 4 * beside[best] > cells.len() {
            out.extend(cells.into_iter().map(|k| (k, best as u8)));
        }
    }
    out
}

/// Whether `p` is on a bank (`BANK`) by the ground's `height`.
pub fn bank(p: Point, height: impl Fn(Point) -> f64) -> bool {
    let at = |along: f64, way: Point| height(add(p, scale(way, along * BANK_STEP)));
    let climb = |way: Point| at(0.5, way) - at(-0.5, way);
    let (x, z) = (climb((1.0, 0.0)), climb((0.0, 1.0)));
    let steep = x.hypot(z);
    if steep < BANK * BANK_STEP {
        return false;
    }
    let up = (x / steep, z / steep);
    let line = [-1.5, -0.5, 0.5, 1.5].map(|k| at(k, up));
    line.windows(2).all(|w| w[1] - w[0] >= BANK * BANK_STEP)
}

/// The cells of the greens (`GREEN_MOST`).
fn greens(
    map: &Map,
    yards: &Yards,
    zone: &[u32],
    nx: usize,
    middle: &dyn Fn(usize) -> Point,
) -> Vec<bool> {
    let grass: Vec<bool> = (0..zone.len())
        .map(|k| zone[k] != NOWHERE && (map.land)(middle(k)) == class::MEADOW)
        .collect();
    let built = |k: usize| {
        matches!(
            (map.land)(middle(k)),
            class::RESIDENTIAL | class::LAWN | class::YARD
        )
    };
    // Per yard its cells, those of grass, whether it's at a street, and the cells round it
    // and those of them that are built-up.
    let mut told: BTreeMap<u32, (usize, usize, bool, [usize; 2])> = BTreeMap::new();
    for k in (0..zone.len()).filter(|&k| zone[k] < STREET) {
        let t = told.entry(zone[k]).or_default();
        t.0 += 1;
        t.1 += usize::from(grass[k]);
        for d in around(k, nx, zone.len()).filter(|&d| zone[d] != zone[k]) {
            t.2 |= zone[d] == STREET;
            t.3[0] += 1;
            t.3[1] += usize::from(built(d));
        }
    }
    told.retain(|y, (cells, grass, street, round)| {
        let area = *cells as f64 * HALF * HALF;
        *street
            && 2 * *grass > *cells
            && 2 * round[1] > round[0]
            && area <= GREEN_MOST
            && !yards.homes.contains(y)
    });
    let mut out: Vec<bool> = zone.iter().map(|z| told.contains_key(z)).collect();
    for (_, cells) in patches(zone, nx, &|k| {
        (zone[k] == STREET && grass[k] && map.road_at(middle(k), 0.0, usize::MAX).is_none())
            .then_some(1)
    }) {
        let area = cells.len() as f64 * HALF * HALF;
        let (mut all, mut village) = (0, 0);
        for d in cells.iter().flat_map(|&k| around(k, nx, zone.len())) {
            if !(grass[d] && zone[d] == STREET) {
                all += 1;
                village += usize::from(built(d));
            }
        }
        if (VERGE_LEAST..=GREEN_MOST).contains(&area) && 2 * village > all {
            for k in cells {
                out[k] = true;
            }
        }
    }
    out
}

/// The greens' cells and the street space's by them (`GREEN_ROUND`).
fn beside_greens(greens: &[bool], zone: &[u32], nx: usize) -> Vec<u8> {
    let mut out: Vec<u8> = greens.iter().map(|&g| u8::from(g)).collect();
    let mut now: Vec<usize> = (0..zone.len()).filter(|&k| greens[k]).collect();
    for _ in 0..GREEN_ROUND {
        let mut next = Vec::new();
        for k in now {
            for d in around(k, nx, zone.len()) {
                if out[d] == 0 && zone[d] == STREET {
                    out[d] = 1;
                    next.push(d);
                }
            }
        }
        now = next;
    }
    out
}

/// The offsets of a disc `reach` cells round.
fn disc(reach: i64) -> Vec<(i64, i64)> {
    (-reach..=reach)
        .flat_map(|v| (-reach..=reach).map(move |u| (u, v)))
        .filter(|(u, v)| u * u + v * v <= reach * reach + reach)
        .collect()
}

/// The ground of a group of listed tiles, its cells the villages' (`lo` the map's corner).
fn ground(map: &Map, yards: &Yards, tiles: &BTreeSet<(i64, i64)>, lo: Point) -> Place {
    let (a, b) = yards.parcels.bounds(tiles);
    // On the villages' cells.
    let corner = |v: f64, o: f64| o + ((v - o) / 2.0).floor() * 2.0;
    let from = (corner(a.0, lo.0), corner(a.1, lo.1));
    let (nx, nz) = (
        ((b.0 - from.0) / HALF).ceil() as usize,
        ((b.1 - from.1) / HALF).ceil() as usize,
    );
    let all = nx * nz;
    let middle = |k: usize| {
        (
            from.0 + ((k % nx) as f64 + 0.5) * HALF,
            from.1 + ((k / nx) as f64 + 0.5) * HALF,
        )
    };
    let shifted = |k: usize, u: i64, v: i64| -> Option<usize> {
        let (x, z) = ((k % nx) as i64 + u, (k / nx) as i64 + v);
        (x >= 0 && z >= 0 && x < nx as i64 && z < nz as i64).then(|| z as usize * nx + x as usize)
    };
    let zone: Vec<u32> = (0..all)
        .map(|k| {
            let p = middle(k);
            if !tiles.contains(&yards.parcels.tile(p)) {
                NOWHERE
            } else if yards.street(p) {
                STREET
            } else {
                yards.at(p).unwrap_or(NOWHERE)
            }
        })
        .collect();
    let mut kinds: Vec<u8> = (0..all)
        .map(|k| match zone[k] {
            NOWHERE => UNSEEN,
            _ => (map.ground)(middle(k)).unwrap_or(UNSEEN),
        })
        .collect();
    // Beside a line the photo's cell is half the neighbour's.
    let before = kinds.clone();
    for k in (0..all).filter(|&k| zone[k] != NOWHERE) {
        let reach = LINE as i64;
        let beside = (-reach..=reach)
            .flat_map(|v| (-reach..=reach).map(move |u| (u, v)))
            .filter_map(|(u, v)| shifted(k, u, v))
            .any(|d| zone[d] != zone[k]);
        kinds[k] = if beside { UNSEEN } else { before[k] };
    }
    // The greens: grass but for the paving that's really seen (the shade of their trees tells
    // nothing).
    let green_cells = greens(map, yards, &zone, nx, &middle);
    let small: Vec<usize> = patches(&zone, nx, &|k| {
        (green_cells[k] && kinds[k] != UNSEEN && hard(kinds[k])).then_some(1)
    })
    .into_iter()
    .filter(|(_, cells)| cells.len() as f64 * HALF * HALF < PAVED_PATCH)
    .flat_map(|(_, cells)| cells)
    .collect();
    for k in small {
        kinds[k] = UNSEEN;
    }
    for k in (0..all).filter(|&k| green_cells[k]) {
        if kinds[k] == UNSEEN {
            kinds[k] = village::LAWN;
        }
    }

    // The street space. How far each of its cells is from a carriageway, and whether the
    // nearest is paved.
    let mut off = vec![u16::MAX; all];
    let mut paved = vec![true; all];
    let mut queue = std::collections::VecDeque::new();
    for k in (0..all).filter(|&k| zone[k] == STREET) {
        if let Some(r) = map.road_at(middle(k), 0.0, usize::MAX) {
            let road = &map.roads[r];
            if road.drivable() && !road.path && !road.raised {
                off[k] = 0;
                paved[k] = matches!(road.kind, RoadKind::Asphalt | RoadKind::Cobbles);
                queue.push_back(k);
            }
            kinds[k] = UNSEEN;
        }
    }
    while let Some(k) = queue.pop_front() {
        for d in around(k, nx, all) {
            if zone[d] == STREET && off[d] == u16::MAX {
                off[d] = off[k].saturating_add(1);
                paved[d] = paved[k];
                queue.push_back(d);
            }
        }
    }
    // The banks, in the yards where the photo doesn't tell.
    let foot = disc(BANK_FOOT);
    let wild = |k: usize| map.house_at(middle(k), BANK_HOUSE, |_| false).is_none();
    for (_, cells) in patches(&zone, nx, &|k| {
        let off_road = zone[k] != STREET || off[k] > 0;
        (zone[k] != NOWHERE && off_road && wild(k) && (map.banks)(middle(k))).then_some(1)
    }) {
        if cells.len() as f64 * HALF * HALF < VERGE_LEAST {
            continue;
        }
        for k in cells {
            for d in foot.iter().filter_map(|&(u, v)| shifted(k, u, v)) {
                let untold =
                    (zone[d] == STREET && off[d] > 0) || (zone[d] < STREET && kinds[d] == UNSEEN);
                if untold && wild(d) {
                    kinds[d] = village::LAWN;
                }
            }
        }
    }
    let green = |c: u8| matches!(c, village::LAWN | village::SOIL);
    // Its verges: green as wide as `VERGE`, and big.
    let shape = disc(VERGE);
    let beside_road = |k: usize| zone[k] == STREET && off[k] > 0;
    let mut filled = kinds.clone();
    fill(&mut filled, &zone, nx);
    let core: Vec<bool> = (0..all)
        .map(|k| {
            beside_road(k)
                && (shape.iter()).all(|&(u, v)| {
                    shifted(k, u, v)
                        .is_some_and(|d| beside_road(d) && filled[d] != UNSEEN && green(filled[d]))
                })
        })
        .collect();
    let mut verge = vec![false; all];
    for k in (0..all).filter(|&k| core[k]) {
        for &(u, v) in &shape {
            if let Some(d) = shifted(k, u, v).filter(|&d| beside_road(d)) {
                verge[d] = true;
            }
        }
    }
    for k in 0..all {
        verge[k] |=
            beside_road(k) && off[k] >= VERGE_FAR && filled[k] != UNSEEN && green(filled[k]);
    }
    let before = patches(&zone, nx, &|k| verge[k].then_some(1));
    // Its edge evened out as the yards' patches are (under trees and in their shade the photo
    // shows it in shreds), and no scraps of paving in it.
    let near = disc(ROUND);
    for _ in 0..PASSES {
        let before = verge.clone();
        for k in (0..all).filter(|&k| beside_road(k)) {
            let (mut told, mut grown) = (0, 0);
            for &(u, v) in &near {
                if let Some(d) = shifted(k, u, v).filter(|&d| beside_road(d)) {
                    told += 1;
                    grown += usize::from(before[d]);
                }
            }
            if 2 * grown != told {
                verge[k] = 2 * grown > told;
            }
        }
    }
    // (A strip too narrow for that stays: a path's, beside a square.)
    for (_, cells) in before {
        if 2 * cells.iter().filter(|&&k| verge[k]).count() < cells.len() {
            for k in cells {
                verge[k] = true;
            }
        }
    }
    for (_, cells) in patches(&zone, nx, &|k| (beside_road(k) && !verge[k]).then_some(1)) {
        if cells.len() as f64 * HALF * HALF < PAVED_SCRAP {
            let beside = (cells.iter().flat_map(|&k| around(k, nx, all)))
                .filter(|&d| zone[d] != NOWHERE && !(beside_road(d) && !verge[d]));
            let (mut grown, mut other) = (0, 0);
            for d in beside {
                if verge[d] {
                    grown += 1;
                } else {
                    other += 1;
                }
            }
            if grown > other {
                for k in cells {
                    verge[k] = true;
                }
            }
        }
    }
    for (_, cells) in patches(&zone, nx, &|k| verge[k].then_some(1)) {
        if cells.len() as f64 * HALF * HALF < VERGE_LEAST {
            for k in cells {
                verge[k] = false;
            }
        }
    }
    // The rest paved: pavers, or asphalt where it's wide and looks it.
    let around_wide = disc(WIDE);
    let mut space = vec![village::NONE; all];
    for k in (0..all).filter(|&k| zone[k] == STREET) {
        space[k] = if verge[k] {
            village::LAWN
        } else if !paved[k] {
            village::GRAVEL
        } else {
            let (mut asphalt, mut told, mut far) = (0, 0, 0);
            for &(u, v) in &around_wide {
                if let Some(d) = shifted(k, u, v).filter(|&d| beside_road(d) && !verge[d]) {
                    far = far.max(if off[d] == u16::MAX { 0 } else { off[d] });
                    if kinds[d] != UNSEEN {
                        told += 1;
                        asphalt += usize::from(kinds[d] == village::ASPHALT);
                    }
                }
            }
            if far >= WIDE_ROOM && 2 * asphalt > told {
                village::ASPHALT
            } else {
                village::PAVERS
            }
        };
    }
    drop((core, verge, filled));

    // The yards: the photo's classes filled in, smoothed and tidied inside their lines. What
    // isn't seen takes the nearest, the street's paving before the line too (a forecourt in
    // the shade), but that only from `PAVING_IN` on.
    let yard = |k: usize| zone[k] < STREET;
    for k in (0..all).filter(|&k| zone[k] == STREET) {
        kinds[k] = space[k];
    }
    // (A speck of grass at the edge of a shadow doesn't tell what's in the shadow.)
    let specks: Vec<usize> = patches(&zone, nx, &|k| {
        (yard(k) && kinds[k] != UNSEEN).then_some(kinds[k])
    })
    .into_iter()
    .filter(|(_, cells)| cells.len() as f64 * HALF * HALF < SPECK)
    .flat_map(|(_, cells)| cells)
    .collect();
    for k in specks {
        kinds[k] = UNSEEN;
    }
    let mut late: Vec<usize> = Vec::new();
    let mut now: Vec<usize> = Vec::new();
    for k in 0..all {
        if yard(k) && kinds[k] != UNSEEN {
            now.push(k);
        } else if zone[k] == STREET && hard(kinds[k]) && around(k, nx, all).any(yard) {
            late.push(k);
        }
    }
    let mut round = 0;
    while !now.is_empty() || round <= PAVING_IN {
        if round == PAVING_IN {
            now.append(&mut late);
        }
        round += 1;
        let mut next = Vec::new();
        for k in now {
            for d in around(k, nx, all) {
                let into = zone[d] == zone[k] || (zone[k] == STREET && yard(d));
                if kinds[d] == UNSEEN && into {
                    kinds[d] = kinds[k];
                    next.push(d);
                }
            }
        }
        now = next;
    }
    for k in 0..all {
        if yard(k) && kinds[k] == UNSEEN {
            kinds[k] = village::LAWN;
        }
    }
    let round = near;
    for _ in 0..PASSES {
        let before = kinds.clone();
        for k in (0..all).filter(|&k| yard(k)) {
            // (Alike all round: nothing to vote on.)
            if around(k, nx, all).all(|d| before[d] == before[k])
                && round.iter().all(|&(u, v)| {
                    shifted(k, u, v).is_none_or(|d| zone[d] != zone[k] || before[d] == before[k])
                })
            {
                continue;
            }
            let mut votes = [0usize; village::COUNT as usize];
            for &(u, v) in &round {
                if let Some(d) = shifted(k, u, v).filter(|&d| zone[d] == zone[k]) {
                    votes[usize::from(before[d])] += 1;
                }
            }
            let best = (1..village::COUNT as usize)
                .max_by_key(|&c| (votes[c], c == usize::from(before[k])))
                .unwrap();
            kinds[k] = best as u8;
        }
    }
    let of_kind = |least: f64, among: fn(u8) -> bool, into: fn(u8) -> bool, kinds: &mut Vec<u8>| {
        let mut found = patches(&zone, nx, &|k| {
            (yard(k) && among(kinds[k])).then_some(kinds[k])
        });
        found.sort_by_key(|(_, cells)| (cells.len(), cells[0]));
        for (kind, cells) in found {
            if cells.len() as f64 * HALF * HALF >= least {
                break;
            }
            let mut beside = [0usize; village::COUNT as usize];
            for &k in &cells {
                for d in around(k, nx, all) {
                    if zone[d] == zone[k] && kinds[d] != kind && into(kinds[d]) {
                        beside[usize::from(kinds[d])] += 1;
                    }
                }
            }
            let best = (1..village::COUNT as usize)
                .max_by_key(|&c| (beside[c], c))
                .unwrap();
            if beside[best] > 0 {
                for k in cells {
                    kinds[k] = best as u8;
                }
            }
        }
    };
    let any = |_: u8| true;
    of_kind(PATCH, any, any, &mut kinds);
    of_kind(SOIL_PATCH, |c| c == village::SOIL, any, &mut kinds);
    of_kind(PAVED_PATCH, hard, hard, &mut kinds);
    of_kind(PATCH, any, any, &mut kinds);
    for (k, class) in by_walls(map, &kinds, &zone, nx, &middle) {
        kinds[k] = class;
    }
    // Under a house's edge the ground goes on as before its wall: a cell half under it shows.
    let housed: Vec<bool> = (0..all)
        .map(|k| yard(k) && map.house_at(middle(k), 0.0, |_| false).is_some())
        .collect();
    let mut now: Vec<usize> = (0..all)
        .filter(|&k| zone[k] != NOWHERE && !housed[k])
        .filter(|&k| around(k, nx, all).any(|d| housed[d]))
        .collect();
    let mut open = housed;
    for _ in 0..UNDER_WALL {
        let mut next = Vec::new();
        for k in now {
            for d in around(k, nx, all) {
                if std::mem::take(&mut open[d]) {
                    kinds[d] = kinds[k];
                    next.push(d);
                }
            }
        }
        now = next;
    }
    // A sliver of street space before a paved yard is paved as the yard.
    let mut reached: Vec<usize> = (0..all).filter(|&k| yard(k) && hard(kinds[k])).collect();
    let mut taken = vec![false; all];
    for _ in 0..NARROW {
        let mut next = Vec::new();
        for k in reached {
            for d in around(k, nx, all) {
                if beside_road(d) && off[d] <= NARROW && !taken[d] && hard(kinds[d]) {
                    taken[d] = true;
                    kinds[d] = kinds[k];
                    next.push(d);
                }
            }
        }
        reached = next;
    }
    for k in 0..all {
        if zone[k] == NOWHERE {
            kinds[k] = village::NONE;
        }
    }
    Place {
        lo: from,
        size: (nx, nz),
        kinds: Runs::of(&kinds, nx),
        zone: Runs::of(&zone, nx),
        green: Runs::of(&beside_greens(&green_cells, &zone, nx), nx),
        borders: HashMap::new(),
    }
}

/// The laid ground with its borders as lines (`outlines.rs`), run up to the houses' walls and
/// the drives' slabs; and the edgings.
pub fn outlined(
    map: &Map,
    yards: &Yards,
    drives: &[plots::Drive],
) -> Option<(Ground, Vec<Edging>)> {
    let mut along = Vec::new();
    let places = (yards.ground.as_ref()?.places.iter())
        .map(|place| outlined_place(map, yards, drives, place, &mut along))
        .collect();
    let ground = Ground { places };
    let edgings = edgings(map, yards, &ground, &along);
    Some((ground, edgings))
}

/// ...a group of tiles', the lines on its property lines added to `along`.
fn outlined_place(
    map: &Map,
    yards: &Yards,
    drives: &[plots::Drive],
    ground: &Place,
    along: &mut Vec<([u8; 2], Vec<Point>)>,
) -> Place {
    let (nx, nz) = ground.size;
    let (kinds, zone) = (ground.kinds.cells(), ground.zone.cells());
    let mut covered: Vec<bool> = (0..nx * nz)
        .map(|k| {
            let p = (
                ground.lo.0 + ((k % nx) as f64 + 0.5) * HALF,
                ground.lo.1 + ((k / nx) as f64 + 0.5) * HALF,
            );
            kinds[k] != village::NONE && map.house_at(p, 0.0, |_| false).is_some()
        })
        .collect();
    for drive in drives.iter().filter(|d| d.kind != plots::DriveKind::Yard) {
        let outline = drive.corners();
        let (lo, hi) = outline
            .iter()
            .fold(((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)), |(a, b), p| {
                ((a.0.min(p.0), a.1.min(p.1)), (b.0.max(p.0), b.1.max(p.1)))
            });
        let index = |v: f64, lo: f64, n: usize| (((v - lo) / HALF).max(0.0) as usize).min(n);
        for j in index(lo.1, ground.lo.1, nz)..index(hi.1 + HALF, ground.lo.1, nz) {
            for i in index(lo.0, ground.lo.0, nx)..index(hi.0 + HALF, ground.lo.0, nx) {
                let p = (
                    ground.lo.0 + (i as f64 + 0.5) * HALF,
                    ground.lo.1 + (j as f64 + 0.5) * HALF,
                );
                let k = j * nx + i;
                covered[k] |= zone[k] < STREET && crate::terrain::inside(&outline, p);
            }
        }
    }
    let zone_of = |parcel: u32| {
        if yards.parcels.street[parcel as usize] {
            STREET
        } else {
            yards.of[parcel as usize].unwrap_or(NOWHERE)
        }
    };
    let lines = (yards.parcels.lines.iter())
        .map(|l| Line {
            points: l.points.clone(),
            sides: l.sides.map(zone_of),
        })
        .filter(|l| l.sides[0] != l.sides[1])
        .collect();
    let cells = outlines::Cells {
        lo: ground.lo,
        size: ground.size,
        cell: HALF,
        kinds: &kinds,
        zone: &zone,
        covered: &covered,
    };
    let out = outlines::outline(&cells, lines);
    along.extend(out.along);
    Place {
        lo: ground.lo,
        size: ground.size,
        kinds: Runs::of(&out.kinds, nx),
        zone: Runs::of(&zone, nx),
        green: Runs::of(&ground.green.cells(), nx),
        borders: out.borders,
    }
}

/// Drives over yards that are paved anyway have no paving of their own: a slab across the
/// paving would be none.
pub fn over_paving(plots: &[Plot], drives: &mut [plots::Drive], yards: &Yards) {
    let Some(ground) = &yards.ground else {
        return;
    };
    let ours: BTreeSet<usize> = (plots.iter())
        .filter(|p| p.yard.is_some())
        .map(|p| p.house)
        .collect();
    for drive in drives.iter_mut().filter(|d| ours.contains(&d.house)) {
        let (a, b) = (drive.mouth, drive.end);
        let steps = ((b.0 - a.0).hypot(b.1 - a.1) / HALF).ceil().max(1.0) as usize;
        let (mut told, mut paved) = (0, 0);
        for i in 0..=steps {
            let p = add(a, scale((b.0 - a.0, b.1 - a.1), i as f64 / steps as f64));
            if let Some((kind, false)) = ground.at(p) {
                told += 1;
                paved += usize::from(hard(kind));
            }
        }
        if 10 * paved >= 7 * told {
            drive.kind = plots::DriveKind::Yard;
        }
    }
}

// ---------------------------------------------------------------------------------------
// Edgings.

/// An edging (`format::edging`), its middle line.
#[derive(Clone, Debug)]
pub struct Edging {
    pub kind: u8,
    pub points: Vec<Point>,
}

/// The edgings of the street space: setts along the carriageways' edges where the ground
/// beside them is paved, kerbstones along the property lines (`along`, the ground's outlines
/// there) between paving and green.
fn edgings(
    map: &Map,
    yards: &Yards,
    ground: &Ground,
    along_lines: &[([u8; 2], Vec<Point>)],
) -> Vec<Edging> {
    use crate::format::edging::{KERBSTONE, SETTS, WIDTH};
    let mut out = Vec::new();
    let village = |p: Point| {
        matches!(
            (map.land)(p),
            class::RESIDENTIAL | class::LAWN | class::YARD
        ) || map.house_at(p, 8.0, |_| false).is_some()
    };
    let mut add_runs = |kind: u8, points: &[Point], keep: &[bool], least: f64| {
        out.extend(runs(points, keep, least).into_iter().map(|points| Edging {
            kind,
            points: straighten(&points, 0.03),
        }));
    };
    for (classes, points) in along_lines {
        if classes.contains(&village::NONE) || hard(classes[0]) == hard(classes[1]) {
            continue;
        }
        let points = along(points, STEP);
        let keep: Vec<bool> = (0..points.len())
            .map(|i| {
                let p = points[i];
                let a = across(&points, i);
                let street = [-0.7, 0.7].map(|s| yards.street(add(p, scale(a, s))));
                street[0] != street[1]
                    && village(p)
                    && map.house_at(p, 0.1, |_| false).is_none()
                    && map
                        .road_at(p, WIDTH[KERBSTONE as usize], usize::MAX)
                        .is_none()
            })
            .collect();
        add_runs(KERBSTONE, &points, &keep, KERB_LEAST);
    }
    // Along a green in the street space the carriageway just ends.
    let before_green = |p: Point, out: Point| {
        let n = scale(out, 1.0 / out.0.hypot(out.1));
        (1..=(BEFORE_GREEN / HALF) as usize)
            .map(|k| add(p, scale(n, k as f64 * HALF)))
            .map_while(|q| Some((ground.at(q)?, ground.green(q))))
            .take_while(|&((_, street), green)| street || green)
            .any(|((c, _), _)| !hard(c))
    };
    for (r, road) in map.roads.iter().enumerate() {
        if road.kind != RoadKind::Asphalt || road.path || road.raised || road.bridge {
            continue;
        }
        let half = WIDTH[SETTS as usize] / 2.0;
        for sign in [-1.0, 1.0] {
            let points: Vec<Point> = (0..road.points.len())
                .map(|i| {
                    let n = across(&road.points, i);
                    add(
                        road.points[i],
                        scale(n, sign * (road.widths[i] / 2.0 + half - LAPPED)),
                    )
                })
                .collect();
            let points = along(&points, STEP);
            let free: Vec<bool> = (points.iter())
                .map(|&p| {
                    village(p)
                        && map.road_at(p, half, r).is_none()
                        && !map.on_corner(p, 0.0)
                        && map.house_at(p, 0.1, |_| false).is_none()
                })
                .collect();
            let mut keep: Vec<bool> = (0..points.len())
                .map(|i| {
                    let out = scale(across(&points, i), sign * (half + 0.35));
                    free[i]
                        && (ground.at(add(points[i], out))).is_some_and(|(c, _)| hard(c))
                        && !before_green(points[i], out)
                })
                .collect();
            // (Not broken by a few metres of green.)
            let mut from = None;
            for i in 0..keep.len() {
                if !keep[i] {
                    continue;
                }
                if let Some(a) = from.replace(i)
                    && length(&points[a..=i]) <= KERB_GAP
                    && free[a..i].iter().all(|&f| f)
                {
                    keep[a..i].fill(true);
                }
            }
            add_runs(SETTS, &points, &keep, SETTS_LEAST);
        }
    }
    out
}

/// The edgings cut at the chunks' borders (`size` m apart from `lo` on), each piece with the
/// chunk (`of`) it's on.
pub fn by_chunk(
    edgings: &[Edging],
    lo: Point,
    size: f64,
    of: impl Fn(Point) -> Option<u32>,
) -> Vec<(u32, Edging)> {
    let mut out: Vec<(u32, Edging)> = Vec::new();
    for edging in edgings {
        let mut last = None;
        for s in edging.points.windows(2) {
            let (a, b) = (s[0], s[1]);
            // Where the stretch crosses borders.
            let mut cuts = vec![0.0, 1.0];
            for (p, q, lo) in [(a.0, b.0, lo.0), (a.1, b.1, lo.1)] {
                let (p, q) = ((p - lo) / size, (q - lo) / size);
                let mut line = p.min(q).ceil();
                while line < p.max(q) {
                    cuts.push((line - p) / (q - p));
                    line += 1.0;
                }
            }
            cuts.sort_by(f64::total_cmp);
            let at = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            for t in cuts.windows(2).filter(|t| t[1] - t[0] > 1e-6) {
                let chunk = of(at((t[0] + t[1]) / 2.0));
                if let Some(c) = chunk {
                    if last == chunk {
                        out.last_mut().unwrap().1.points.push(at(t[1]));
                    } else {
                        out.push((
                            c,
                            Edging {
                                kind: edging.kind,
                                points: vec![at(t[0]), at(t[1])],
                            },
                        ));
                    }
                }
                last = chunk;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::format::edging;
    use crate::gardens::House;
    use crate::roads::Road;

    /// The street's parcel (1) from z 100 to 108, its carriageway 5 m wide in its middle; two
    /// parcels south of it (2 from x 100, 3 from x 130 to 160), a garden without a home (4)
    /// behind the first, each home 10 m back.
    fn place() -> Parcels {
        let line = |a: Point, b: Point, sides| Line {
            points: vec![a, b],
            sides,
        };
        let of = |p: Point| {
            if !(100.0..160.0).contains(&p.0) {
                0
            } else if (100.0..108.0).contains(&p.1) {
                1
            } else if (108.0..145.0).contains(&p.1) {
                if p.0 < 130.0 { 2 } else { 3 }
            } else if (145.0..160.0).contains(&p.1) && p.0 < 130.0 {
                4
            } else {
                0
            }
        };
        let lines = vec![
            line((100.0, 100.0), (160.0, 100.0), [0, 1]),
            line((100.0, 108.0), (130.0, 108.0), [1, 2]),
            line((130.0, 108.0), (160.0, 108.0), [1, 3]),
            line((130.0, 108.0), (130.0, 145.0), [2, 3]),
            line((100.0, 145.0), (130.0, 145.0), [2, 4]),
            line((130.0, 145.0), (160.0, 145.0), [0, 3]),
            line((100.0, 108.0), (100.0, 145.0), [0, 2]),
            line((160.0, 108.0), (160.0, 145.0), [0, 3]),
            line((100.0, 160.0), (130.0, 160.0), [0, 4]),
            line((130.0, 145.0), (130.0, 160.0), [0, 4]),
        ];
        Parcels::drawn(5, of, lines, &[1])
    }

    const HOUSES: [[Point; 4]; 2] = [
        [
            (108.0, 118.0),
            (118.0, 118.0),
            (118.0, 128.0),
            (108.0, 128.0),
        ],
        [
            (140.0, 118.0),
            (150.0, 118.0),
            (150.0, 128.0),
            (140.0, 128.0),
        ],
    ];

    /// The photo: a strip of grass beside the road, lawns, the second yard paved up to
    /// x 138 and one stray paved cell in the first's lawn.
    fn photo(p: Point) -> Option<u8> {
        let stray = (112.0..113.0).contains(&p.0) && (111.0..112.0).contains(&p.1);
        let paved = stray || ((130.0..138.0).contains(&p.0) && p.1 > 108.0);
        Some(if paved {
            village::PAVERS
        } else {
            village::LAWN
        })
    }

    fn with(test: impl Fn(&Map, &Arc<Yards>)) {
        with_photo(&photo, test);
    }

    fn with_photo(photo: &dyn Fn(Point) -> Option<u8>, test: impl Fn(&Map, &Arc<Yards>)) {
        let way: Vec<(i64, Point)> = (0..=150)
            .map(|k| (k + 1, (50.0 + k as f64, 104.0)))
            .collect();
        let roads = [Road::new(RoadKind::Asphalt, 5.0, false, &way)];
        let houses: Vec<House> = (HOUSES.iter().zip(1..))
            .map(|(outline, id)| House {
                id,
                age: 0,
                outline,
                kind: 0,
                may: true,
                front: Some((0.0, -1.0)),
            })
            .collect();
        let land = |_: Point| class::RESIDENTIAL;
        let map = Map::new(&houses, &roads, &[false], &[], &[], &land).with_ground(photo);
        let yards = Arc::new(plots::yards(&map, place()).lay(&map, (0.0, 0.0)));
        test(&map.with_yards(Some(yards.clone())), &yards);
    }

    /// A plot is its house's parcel, the garden behind goes with it; fences only on the
    /// property lines, none inside a yard, none along the paved front.
    #[test]
    fn fences_stand_on_the_property_lines() {
        with(|map, yards| {
            assert_eq!(
                yards.at((115.0, 150.0)),
                Some(2),
                "the garden goes with its home"
            );
            assert!(yards.street((115.0, 107.0)) && yards.at((50.0, 50.0)).is_none());
            let made = plots::plots(map);
            assert_eq!(made.plots.len(), 2);
            let first = made.plots.iter().find(|p| p.house == 0).unwrap();
            assert_eq!(first.yard_id(), Some(2));
            assert!(first.holds((102.0, 140.0), 0.5) && first.holds((115.0, 155.0), 0.5));
            assert!(!first.holds((115.0, 107.0), 0.0) && !first.holds((131.0, 120.0), 0.0));
            assert!(made.fences.is_empty());
            assert!(!made.lines.is_empty());
            for (fence, _) in &made.lines {
                for p in &fence.points {
                    let near = |l: &Line| {
                        let (a, b) = (l.points[0], l.points[1]);
                        crate::gardens::to_segment(*p, a, b) < 0.01
                    };
                    assert!(yards.parcels.lines.iter().any(near), "{p:?}");
                    assert!(
                        (p.1 - 145.0).abs() > 0.01 || !(100.1..129.9).contains(&p.0),
                        "inside a yard"
                    );
                    let front = (p.1 - 108.0).abs() < 0.01;
                    assert!(
                        !front || !(131.0..137.0).contains(&p.0),
                        "before paving: {p:?}"
                    );
                }
            }
            let along = |z: f64| {
                made.lines
                    .iter()
                    .any(|(f, _)| f.points.iter().any(|p| (p.1 - z).abs() < 0.01))
            };
            assert!(along(160.0), "no fence behind the garden");
        });
    }

    /// The street space is paved up to the property line whatever strip of grass the photo
    /// shows; in the yards the photo decides, without its stray cells; edgings along the
    /// line where it's green behind it and the carriageway, cut at the chunks' borders.
    #[test]
    fn the_street_space_is_paved_up_to_the_line() {
        with(|map, yards| {
            let ground = yards.ground.as_ref().unwrap();
            for x in [101.25, 115.25, 133.25, 158.25] {
                for z in [100.25, 107.25] {
                    assert_eq!(
                        ground.at((x, z)),
                        Some((village::PAVERS, true)),
                        "({x}, {z})"
                    );
                }
            }
            assert_eq!(ground.at((104.25, 108.75)), Some((village::LAWN, false)));
            assert_eq!(ground.at((112.25, 111.25)), Some((village::LAWN, false)));
            assert_eq!(ground.at((134.25, 112.25)), Some((village::PAVERS, false)));
            assert_eq!(ground.at((50.0, 50.0)), None);
            let (_, edgings) = outlined(map, yards, &[]).unwrap();
            let long = |kind: u8| -> f64 {
                (edgings.iter().filter(|e| e.kind == kind))
                    .map(|e| length(&e.points))
                    .sum()
            };
            // (Two lawns, one paved up to x 138; the far side isn't known.)
            let kerb = long(edging::KERBSTONE);
            assert!((kerb - 52.0).abs() < 4.0, "{kerb}");
            assert!((long(edging::SETTS) - 120.0).abs() < 5.0);
            let cut = by_chunk(&edgings, (0.0, 0.0), 96.0, |p| Some((p.0 / 96.0) as u32));
            let all: f64 = cut.iter().map(|(_, e)| length(&e.points)).sum();
            assert!((all - long(edging::KERBSTONE) - long(edging::SETTS)).abs() < 1e-6);
            for (c, e) in &cut {
                assert!(
                    (e.points.iter()).all(|p| (p.0 / 96.0 - f64::from(*c) - 0.5).abs() < 0.501)
                );
            }
        });
    }

    /// Beside the carriageway a narrow strip of green is paved, further off it stays (the
    /// strip a path runs in, a square's grass).
    #[test]
    fn green_far_from_the_carriageway_stays() {
        let of =
            |p: Point| u16::from((100.0..160.0).contains(&p.0) && (100.0..125.0).contains(&p.1));
        let way: Vec<(i64, Point)> = (0..=150)
            .map(|k| (k + 1, (50.0 + k as f64, 104.0)))
            .collect();
        let roads = [Road::new(RoadKind::Asphalt, 5.0, false, &way)];
        let photo = |p: Point| {
            let strip = |z: f64| (z..z + 1.0).contains(&p.1);
            Some(if strip(108.0) || strip(120.0) {
                village::LAWN
            } else {
                village::PAVERS
            })
        };
        let land = |_: Point| class::RESIDENTIAL;
        let map = Map::new(&[], &roads, &[false], &[], &[], &land).with_ground(&photo);
        let parcels = Parcels::drawn(2, of, Vec::new(), &[1]);
        let yards = plots::yards(&map, parcels).lay(&map, (0.0, 0.0));
        let ground = yards.ground.as_ref().unwrap();
        for x in [110.25, 130.25, 150.25] {
            assert_eq!(ground.at((x, 108.25)), Some((village::PAVERS, true)));
            assert_eq!(ground.at((x, 120.25)), Some((village::LAWN, true)));
            assert_eq!(ground.at((x, 123.25)), Some((village::PAVERS, true)));
        }
    }

    /// The paving before a house goes on under its wall, whatever class is under the house:
    /// no strip of lawn along the wall.
    #[test]
    fn the_ground_before_a_house_goes_on_under_it() {
        let photo = |p: Point| {
            let inside = (140.0..150.0).contains(&p.0) && (118.0..128.0).contains(&p.1);
            Some(if inside {
                village::LAWN
            } else {
                village::PAVERS
            })
        };
        with_photo(&photo, |_, yards| {
            let ground = yards.ground.as_ref().unwrap();
            for p in [(140.25, 123.25), (149.75, 123.25), (145.25, 118.25)] {
                assert_eq!(ground.at(p), Some((village::PAVERS, false)), "{p:?}");
            }
            assert_eq!(ground.at((145.25, 123.25)), Some((village::LAWN, false)));
        });
    }

    /// A bank in the street space is green whatever the photo shows, a step in the ground
    /// (a retaining wall) isn't one.
    #[test]
    fn banks_are_not_paved() {
        let slope = |p: Point| 0.3 * (p.1 - 110.0).clamp(0.0, 10.0);
        assert!(bank((110.0, 115.0), slope));
        assert!(!bank((110.0, 105.0), slope));
        let wall = |p: Point| 1.5 * (p.1 - 114.0).clamp(0.0, 1.0);
        assert!((0..40).all(|k| !bank((110.0, 105.0 + 0.5 * k as f64), wall)));

        let of =
            |p: Point| u16::from((100.0..160.0).contains(&p.0) && (100.0..125.0).contains(&p.1));
        let way: Vec<(i64, Point)> = (0..=150)
            .map(|k| (k + 1, (50.0 + k as f64, 104.0)))
            .collect();
        let roads = [Road::new(RoadKind::Asphalt, 5.0, false, &way)];
        let photo = |_: Point| Some(village::PAVERS);
        let land = |_: Point| class::RESIDENTIAL;
        let banks = |p: Point| bank(p, slope);
        let map = Map::new(&[], &roads, &[false], &[], &[], &land)
            .with_ground(&photo)
            .with_banks(&banks);
        let parcels = Parcels::drawn(2, of, Vec::new(), &[1]);
        let yards = plots::yards(&map, parcels).lay(&map, (0.0, 0.0));
        let ground = yards.ground.as_ref().unwrap();
        for x in [110.25, 130.25, 150.25] {
            assert_eq!(ground.at((x, 108.25)), Some((village::PAVERS, true)));
            assert_eq!(ground.at((x, 115.25)), Some((village::LAWN, true)));
            assert_eq!(ground.at((x, 123.25)), Some((village::PAVERS, true)));
        }
    }
}
