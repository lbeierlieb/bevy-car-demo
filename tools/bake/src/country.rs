//! The trees, bushes and hedges outside the forests, from the survey's surface model
//! (`canopy.rs`): each crown a tree (or a bush in the open country) where it really
//! stands, as tall and its crown as wide as it is; each hedge a hedge (a fence of its
//! own, solid) along its real line, as high and wide as it is. The game grows its own
//! trees in forest and scrub, so nothing is placed there.
//!
//! Everything keeps out of the same places (`Country::why_not`): the map's edge, water,
//! forest and scrub, roads for cars by their edge + `ROAD_EDGE` (`JUNCTION_EDGE` near a
//! junction of roads for cars: AI drivers run wide there), paths, bridges and their ends,
//! houses, the plots' drives and paths, the things and objects, pitches, cemeteries and
//! solar parks (all as houses, `HOUSE`), fences, the race grids and checkpoints of the
//! events' file (`RACE`), and (trees) the plants placed before. A crown whose tree can't
//! stand is dropped (counted by why); a hedge loses the stretches that can't (cut there).
//! The map's barriers win over a real hedge alongside them, a real hedge over the bake's
//! own fences and hedges (`yield_to`).
//!
//! A narrow raised line whose top isn't green in the photo (`wall`, by its
//! `surfaces::LineLook`) is a wall or a panel fence of its measured height (`walls`),
//! placed as a hedge is but off the survey's footprints too (a roof's edge the surface
//! model blurs stands up beside one), and only straight and long; the bake's own fences
//! yield to it the same way.

use std::collections::{BTreeMap, HashMap};

use crate::Point;
use crate::canopy::{Crown, Hedge};
use crate::fences::{Fence, FenceKind};
use crate::format::class::{FARMLAND, FOREST, MEADOW, SCRUB, WATER};
use crate::gardens::{Plant, PlantKind};
use crate::roads::{Road, RoadKind};
use crate::surfaces::LineLook;

/// Land use classes: farmland and meadow.
const FIELDS: std::ops::RangeInclusive<u8> = FARMLAND..=MEADOW;

/// Room kept beside a road for cars, from its edge (m): beyond the verge and the ditch.
pub const ROAD_EDGE: f64 = 2.5;
/// Within `JUNCTION` of a junction of roads for cars, this much (m): sight lines, and AI
/// drivers running wide.
pub const JUNCTION_EDGE: f64 = 6.0;
pub const JUNCTION: f64 = 30.0;
/// Beside a path (m).
const PATH_EDGE: f64 = 1.0;
/// Beside a waterway's water (m), whose edge is as far out as its bed reaches
/// (`water::reach`: a stream's 3.1 m from its middle, a river's 7.2 m).
const WATER_EDGE: f64 = 1.0;
/// Beside a bridge, from its edge, and around its ends (m).
const BRIDGE_EDGE: f64 = 6.0;
const BRIDGE_END: f64 = 15.0;
/// Around a race's grid spot or checkpoint (m): no tree in its run-off.
pub const RACE: f64 = 10.0;
/// Room from a house's walls (and the drives', things' …), and from a fence (m).
const HOUSE: f64 = 2.0;
const FENCE: f64 = 1.5;
/// Trees' trunks keep this far from each other (m).
pub const SPACING: f64 = 1.5;

/// A crown under this high is a bush (m), placed in the open country only (fields,
/// meadows, unclassed land, orchards: the gardens have their own).
pub const BUSH_TALLEST: f32 = 2.5;
/// A tree's crown is this wide at least, for its height: a narrower one is a pole, a mast
/// or a lamp.
const THINNEST: f32 = 0.08;
/// A conifer's top stands this far over its crown round it (m, `Crown::drop`) at least,
/// and its crown is this narrow for its height at most.
const CONIFER_DROP: f32 = 1.0;
const CONIFER_WIDEST: f32 = 0.3;
/// Within this far of a waterway's water (m) a broadleaf is a bank's (alder, willow).
const BANK_NEAR: f64 = 6.0;
/// The heights and crowns' radii the game draws (m).
const TALLEST: f32 = 30.0;
const CROWN: (f32, f32) = (0.3, 15.0);

/// A hedge is sampled this often (m), kept in runs this long at least (m), as high and as
/// wide as these (m).
const HEDGE_STEP: f64 = 2.0;
const HEDGE_SHORTEST: f64 = 4.0;
const HEDGE_HEIGHT: (f32, f32) = (0.8, 5.0);
const HEDGE_WIDTH: (f32, f32) = (0.6, 4.0);
/// The bake's own fences yield where a real hedge runs this near (m, beyond its half
/// width), and keep runs this long at least (m).
const YIELD: f64 = 1.5;
const YIELD_SHORTEST: f64 = 4.0;
/// A narrow raised line of the survey's whose top's NDVI is under this is no hedge but a
/// wall or a panel fence (`wall`): a panel fence where warmer (red less blue) than
/// `PANEL_WARM` and darker (red, green and blue summed) than `PANEL_LIGHT`; as high as
/// these at least and at most (m).
const WALL_NDVI: f32 = 0.12;
/// Under this NDVI (red roof tiles) or this dark (a shadow) a line stays as it was.
const ROOF_NDVI: f32 = -0.1;
const WALL_DARK: f32 = 200.0;
const PANEL_WARM: f32 = 25.0;
const PANEL_LIGHT: f32 = 400.0;
const WALL_HEIGHT: (f64, f64) = (1.0, 3.0);
/// A wall placed is this long at least (m), its ends this share of its length apart.
const WALL_SHORTEST: f64 = 6.0;
const WALL_STRAIGHT: f64 = 0.9;

/// Why a place can't have a tree (for the counts).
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
    Crowded,
    /// A low crown in a garden or a village (the gardens' bushes are their own).
    Garden,
    /// Too narrow for its height: a pole, a mast, a lamp.
    Thin,
}

/// What the rules see of the map.
pub struct Land<'a> {
    pub roads: &'a [Road],
    pub houses: &'a [&'a [Point]],
    /// Kept off as houses are: the plots' drives and paths, the things and objects,
    /// pitches, cemeteries, solar parks.
    pub drives: &'a [&'a [Point]],
    pub fences: &'a [Fence],
    /// The land use class at a point.
    pub class: &'a dyn Fn(Point) -> u8,
    /// Whether a lake (or its ring, where the game draws its water too) is at a point.
    pub lake: &'a dyn Fn(Point) -> bool,
    /// Whether a place is far enough in from the map's edge (`RIM` + 5 m).
    pub inside: &'a dyn Fn(Point) -> bool,
    /// The race grids' spots and checkpoints.
    pub races: &'a [Point],
    /// Plants already placed (the gardens', the cemeteries').
    pub plants: &'a [Plant],
    /// The orchards' outlines (rings filled even-odd).
    pub orchards: &'a [Vec<Vec<Point>>],
}

/// The trees and bushes placed, how many of each kind, and how many crowns each keep-out
/// took.
pub struct Placed {
    pub plants: Vec<Plant>,
    pub kinds: BTreeMap<String, usize>,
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

fn bounds(points: &[Point]) -> (Point, Point) {
    points.iter().fold(
        ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
        |(lo, hi), p| {
            (
                (lo.0.min(p.0), lo.1.min(p.1)),
                (hi.0.max(p.0), hi.1.max(p.1)),
            )
        },
    )
}

fn inside_rings(rings: &[Vec<Point>], p: Point) -> bool {
    rings
        .iter()
        .filter(|r| crate::terrain::inside(r, p))
        .count()
        % 2
        == 1
}

/// The map's keep-outs, and the plants placed so far.
struct Country<'a> {
    land: &'a Land<'a>,
    /// Road segments: (road, segment).
    roads: Index<(usize, usize)>,
    bridge_ends: Vec<Point>,
    houses: Index<usize>,
    fences: Index<(usize, usize)>,
    junctions: Index<Point>,
    races: Index<Point>,
    /// The plants placed (the gardens' first), by cell.
    plants: Index<Point>,
}

impl<'a> Country<'a> {
    fn new(land: &'a Land<'a>) -> Self {
        let mut roads = Index::new();
        let mut bridge_ends = Vec::new();
        // Junctions: nodes of roads for cars with three ways out or more.
        let mut arms: BTreeMap<i64, (Point, usize)> = BTreeMap::new();
        for (r, road) in land.roads.iter().enumerate() {
            let n = road.points.len();
            for i in 0..n - 1 {
                let (lo, hi) = bounds(&road.points[i..=i + 1]);
                let reach = road.widths[i].max(road.widths[i + 1]) / 2.0 + BRIDGE_EDGE;
                roads.add(lo, hi, reach + f64::from(HEDGE_WIDTH.1), (r, i));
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
            races.add(p, p, RACE + f64::from(HEDGE_WIDTH.1), p);
        }
        let mut houses = Index::new();
        for (h, outline) in land.houses.iter().chain(land.drives).enumerate() {
            let (lo, hi) = bounds(outline);
            houses.add(lo, hi, HOUSE + f64::from(HEDGE_WIDTH.1), h);
        }
        let mut fences = Index::new();
        for (f, fence) in land.fences.iter().enumerate() {
            for i in 0..fence.points.len().saturating_sub(1) {
                let (lo, hi) = bounds(&fence.points[i..=i + 1]);
                fences.add(lo, hi, FENCE + f64::from(HEDGE_WIDTH.1), (f, i));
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
            plants: Index::new(),
        };
        for plant in land.plants {
            country.plants.add(plant.at, plant.at, SPACING, plant.at);
        }
        country
    }

    /// Why a trunk (`half` 0) or a hedge `half` wide on each side can't stand at `p`, if
    /// it can't.
    fn why_not(&self, p: Point, half: f64) -> Option<Why> {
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
            _ => {}
        }
        // (The nearest edge of a road for cars, for the junctions' rule.)
        let mut road_edge = f64::MAX;
        for &(r, i) in self.roads.near(p) {
            let road = &land.roads[r];
            let wide = road.widths[i].max(road.widths[i + 1]) / 2.0;
            let d = to_segment(p, road.points[i], road.points[i + 1]) - wide - half;
            let (room, why) = if road.kind == RoadKind::Water {
                (
                    WATER_EDGE + crate::water::reach(2.0 * wide) - wide,
                    Why::Water,
                )
            } else if road.path {
                (PATH_EDGE, Why::Road)
            } else if road.bridge {
                (BRIDGE_EDGE, Why::Bridge)
            } else {
                road_edge = road_edge.min(d);
                (ROAD_EDGE, Why::Road)
            };
            if d < room {
                return Some(why);
            }
        }
        if (self.bridge_ends.iter()).any(|&e| distance(e, p) < BRIDGE_END + half) {
            return Some(Why::Bridge);
        }
        for &h in self.houses.near(p) {
            let o =
                (land.houses.get(h).copied()).unwrap_or_else(|| land.drives[h - land.houses.len()]);
            let n = o.len();
            let near = (0..n).any(|i| to_segment(p, o[i], o[(i + 1) % n]) < HOUSE + half);
            if near || crate::terrain::inside(o, p) {
                return Some(Why::House);
            }
        }
        for &(f, i) in self.fences.near(p) {
            let points = &land.fences[f].points;
            if to_segment(p, points[i], points[i + 1]) < FENCE + half {
                return Some(Why::Fence);
            }
        }
        if road_edge < JUNCTION_EDGE
            && (self.junctions.near(p).iter()).any(|&j| distance(j, p) < JUNCTION)
        {
            return Some(Why::Junction);
        }
        if (self.races.near(p).iter()).any(|&j| distance(j, p) < RACE + half) {
            return Some(Why::Race);
        }
        None
    }

    /// Whether a waterway's water is within `room` of `p`.
    fn by_water(&self, p: Point, room: f64) -> bool {
        self.roads.near(p).iter().any(|&(r, i)| {
            let road = &self.land.roads[r];
            let wide = road.widths[i].max(road.widths[i + 1]);
            road.kind == RoadKind::Water
                && to_segment(p, road.points[i], road.points[i + 1])
                    < crate::water::reach(wide) + room
        })
    }
}

/// The survey's crowns (local metres) as trees and bushes where they may stand.
pub fn trees(land: &Land, crowns: &[Crown]) -> Placed {
    let mut country = Country::new(land);
    let mut placed = Placed {
        plants: Vec::new(),
        kinds: BTreeMap::new(),
        dropped: BTreeMap::new(),
    };
    let orchard = |p: Point| land.orchards.iter().any(|o| inside_rings(o, p));
    for crown in crowns {
        let p = crown.at;
        let height = crown.height.min(TALLEST);
        let bush = height < BUSH_TALLEST;
        let open = || {
            let c = (land.class)(p);
            c == 0 || FIELDS.contains(&c) || orchard(p)
        };
        let why = if !bush && crown.radius < THINNEST * height {
            Some(Why::Thin)
        } else if bush && !open() {
            Some(Why::Garden)
        } else {
            country.why_not(p, 0.0).or_else(|| {
                (country.plants.near(p).iter())
                    .any(|&q| distance(q, p) < SPACING)
                    .then_some(Why::Crowded)
            })
        };
        if let Some(why) = why {
            *placed.dropped.entry(why).or_default() += 1;
            continue;
        }
        let kind = if bush {
            PlantKind::Bush
        } else if crown.drop >= CONIFER_DROP && crown.radius <= CONIFER_WIDEST * height {
            PlantKind::Conifer
        } else if orchard(p) {
            PlantKind::Fruit
        } else if country.by_water(p, BANK_NEAR) {
            PlantKind::Bank
        } else {
            PlantKind::Broadleaf
        };
        country.plants.add(p, p, SPACING, p);
        *placed.kinds.entry(format!("{kind:?}")).or_default() += 1;
        placed.plants.push(Plant {
            at: p,
            kind,
            size: f64::from(height),
            crown: f64::from(crown.radius.clamp(CROWN.0, CROWN.1)),
        });
    }
    placed
}

/// The trees that may still stand where they are (checked again on a later `land`), and
/// how many each keep-out took.
pub fn keep(land: &Land, plants: Vec<Plant>) -> (Vec<Plant>, BTreeMap<Why, usize>) {
    let country = Country::new(land);
    let mut dropped = BTreeMap::new();
    let kept = (plants.into_iter())
        .filter(|p| match country.why_not(p.at, 0.0) {
            Some(why) => {
                *dropped.entry(why).or_default() += 1;
                false
            }
            None => true,
        })
        .collect();
    (kept, dropped)
}

/// The survey's hedges (local metres) as hedges where they may stand, cut where they
/// can't (`land.fences`: the map's barriers, which win); and how many of their points
/// each keep-out took.
pub fn hedges(land: &Land, hedges: &[Hedge]) -> (Vec<Fence>, BTreeMap<Why, usize>) {
    let (each, dropped) = hedges_each(land, hedges);
    (each.into_iter().flatten().collect(), dropped)
}

/// The same as `hedges`, the pieces of each hedge apart.
pub fn hedges_each(land: &Land, hedges: &[Hedge]) -> (Vec<Vec<Fence>>, BTreeMap<Why, usize>) {
    let country = Country::new(land);
    let mut out = Vec::new();
    let mut dropped = BTreeMap::new();
    for hedge in hedges {
        let mut pieces = Vec::new();
        let width = hedge.width.clamp(HEDGE_WIDTH.0, HEDGE_WIDTH.1);
        let half = f64::from(width) / 2.0;
        let mut run: Vec<Point> = Vec::new();
        let mut runs = Vec::new();
        for p in resampled(&hedge.points, HEDGE_STEP) {
            match country.why_not(p, half) {
                None => run.push(p),
                Some(why) => {
                    *dropped.entry(why).or_default() += 1;
                    runs.push(std::mem::take(&mut run));
                }
            }
        }
        runs.push(run);
        for points in runs {
            if length(&points) >= HEDGE_SHORTEST {
                pieces.push(Fence {
                    way: 0,
                    home: None,
                    kind: FenceKind::Hedge,
                    height: f64::from(hedge.height.clamp(HEDGE_HEIGHT.0, HEDGE_HEIGHT.1)),
                    width: f64::from(width),
                    points,
                });
            }
        }
        out.push(pieces);
    }
    (out, dropped)
}

/// What a narrow raised line of the survey's is by how its top looks in the photo
/// (`surfaces::LineLook`): a hedge (`None`: green, its NDVI `WALL_NDVI` or more), else a
/// panel fence if it's brown wood (warmer than `PANEL_WARM`, darker than `PANEL_LIGHT`),
/// else a wall; a line too dark to tell (`WALL_DARK`) or red as roof tiles (`ROOF_NDVI`)
/// stays a hedge, as before.
pub fn wall(look: &LineLook) -> Option<FenceKind> {
    // (Too dark to tell, or red as roof tiles: a roof the map lacks, as before.)
    if look.ndvi >= WALL_NDVI || look.ndvi < ROOF_NDVI || look.light < WALL_DARK {
        return None;
    }
    Some(if look.warm > PANEL_WARM && look.light < PANEL_LIGHT {
        FenceKind::Panel
    } else {
        FenceKind::Wall
    })
}

/// The survey's walls or panel fences, placed as hedges (`hedges`; `WALL_SHORTEST` long and
/// straight, `WALL_STRAIGHT`), as `kind`: as high
/// as measured (within `WALL_HEIGHT`), their kind's thickness (as a width of their own,
/// which tells them from the bake's own fences).
pub fn walls(placed: Vec<Fence>, kind: FenceKind) -> Vec<Fence> {
    (placed.into_iter())
        // (Straight and long enough: a bent short line is a shed's or a roof's edge.)
        .filter(|f| {
            let l = length(&f.points);
            let ends = distance(f.points[0], f.points[f.points.len() - 1]);
            l >= WALL_SHORTEST && ends >= WALL_STRAIGHT * l
        })
        .map(|f| Fence {
            kind,
            height: f.height.clamp(WALL_HEIGHT.0, WALL_HEIGHT.1),
            width: crate::plots::thickness(kind),
            ..f
        })
        .collect()
}

fn length(points: &[Point]) -> f64 {
    points.windows(2).map(|w| distance(w[0], w[1])).sum()
}

/// A line's points about `step` apart (its own points kept).
fn resampled(points: &[Point], step: f64) -> Vec<Point> {
    let mut out: Vec<Point> = points.first().copied().into_iter().collect();
    for w in points.windows(2) {
        let n = (distance(w[0], w[1]) / step).ceil().max(1.0) as usize;
        for k in 1..=n {
            let t = k as f64 / n as f64;
            out.push((
                w[0].0 + (w[1].0 - w[0].0) * t,
                w[0].1 + (w[1].1 - w[0].1) * t,
            ));
        }
    }
    out
}

/// The bake's own fences and hedges, cut where a real hedge runs within its half width +
/// `YIELD` (the real one stands there; what's left under `YIELD_SHORTEST` goes).
pub fn yield_to(fences: Vec<Fence>, real: &[Fence]) -> Vec<Fence> {
    let mut index: Index<(usize, usize)> = Index::new();
    for (f, hedge) in real.iter().enumerate() {
        for i in 0..hedge.points.len().saturating_sub(1) {
            let (lo, hi) = bounds(&hedge.points[i..=i + 1]);
            index.add(lo, hi, hedge.width / 2.0 + YIELD, (f, i));
        }
    }
    let taken = |p: Point| {
        index.near(p).iter().any(|&(f, i)| {
            let h = &real[f];
            to_segment(p, h.points[i], h.points[i + 1]) < h.width / 2.0 + YIELD
        })
    };
    let mut out = Vec::new();
    for fence in fences {
        let points = resampled(&fence.points, 0.5);
        if !points.iter().any(|&p| taken(p)) {
            out.push(fence);
            continue;
        }
        let mut run = Vec::new();
        for p in points.into_iter().map(Some).chain([None]) {
            match p {
                Some(p) if !taken(p) => run.push(p),
                _ => {
                    let run = std::mem::take(&mut run);
                    if length(&run) >= YIELD_SHORTEST {
                        out.push(Fence {
                            points: run,
                            ..fence.clone()
                        });
                    }
                }
            }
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

    fn land<'a>(roads: &'a [Road], houses: &'a [&'a [Point]], races: &'a [Point]) -> Land<'a> {
        Land {
            roads,
            houses,
            drives: &[],
            fences: &[],
            class: &|p: Point| if p.0 > 1000.0 { FOREST } else { MEADOW },
            lake: &|_| false,
            inside: &|p: Point| p.0.abs() <= 2000.0 && p.1.abs() <= 2000.0,
            races,
            plants: &[],
            orchards: &[],
        }
    }

    fn crown(at: Point, height: f32, radius: f32) -> Crown {
        Crown {
            at,
            height,
            radius,
            drop: 0.3,
        }
    }

    /// Crowns by a road with a junction, a stream, a house, a race's checkpoint, in a
    /// forest: the trees stand where they may, each dropped for its reason; a pointed
    /// narrow top is a conifer, a low crown a bush, a narrow tall one a pole.
    #[test]
    fn crowns_become_trees_where_they_may_stand() {
        // A main road along x, a track ending on it at x = 0 (on the node it shares).
        let way = [(1, (-500.0, 0.0)), (100, (0.0, 0.0)), (2, (500.0, 0.0))];
        let mut main = Road::new(RoadKind::Asphalt, 6.0, false, &way);
        main.widths = vec![6.0; main.points.len()];
        let track = road(RoadKind::Gravel, 3.0, &[(0.0, 0.0), (0.0, 300.0)], 100);
        let stream = road(
            RoadKind::Water,
            1.5,
            &[(-500.0, 100.0), (500.0, 100.0)],
            200,
        );
        let roads = [main, track, stream];
        let house: &[Point] = &[(100.0, 20.0), (110.0, 20.0), (110.0, 30.0), (100.0, 30.0)];
        let houses = [house];
        let races = [(-200.0, 8.0)];
        let land = land(&roads, &houses, &races);
        let crowns = [
            crown((-100.0, 7.0), 12.0, 4.0),  // 4 m off the road's edge
            crown((-100.0, 4.5), 12.0, 4.0),  // 1.5 m off it
            crown((10.0, 7.5), 12.0, 4.0),    // 4.5 m off it, by the junction
            crown((15.0, 40.0), 12.0, 4.0),   // well off both roads
            crown((-200.0, 12.0), 12.0, 4.0), // at the checkpoint
            crown((105.0, 25.0), 9.0, 3.0),   // on the house
            crown((105.0, 31.0), 9.0, 3.0),   // 1 m off it
            crown((200.0, 103.0), 9.0, 3.0),  // in the stream's bed
            crown((200.0, 108.0), 9.0, 3.0),  // on its bank
            crown((1200.0, 50.0), 20.0, 4.0), // in the forest
            crown((300.0, 50.0), 1.8, 1.0),   // a bush in the meadow
            crown((300.0, 51.0), 14.0, 0.6),  // a pole
            Crown {
                drop: 1.6,
                ..crown((350.0, 50.0), 18.0, 2.5)
            },
            crown((-100.0, 7.5), 12.0, 4.0), // beside the first
        ];
        let placed = trees(&land, &crowns);
        let at: Vec<Point> = placed.plants.iter().map(|p| p.at).collect();
        assert_eq!(
            at,
            [
                (-100.0, 7.0),
                (15.0, 40.0),
                (200.0, 108.0),
                (300.0, 50.0),
                (350.0, 50.0)
            ]
        );
        let kinds: Vec<PlantKind> = placed.plants.iter().map(|p| p.kind).collect();
        assert_eq!(
            kinds,
            [
                PlantKind::Broadleaf,
                PlantKind::Broadleaf,
                PlantKind::Bank,
                PlantKind::Bush,
                PlantKind::Conifer
            ]
        );
        assert_eq!((placed.plants[0].size, placed.plants[0].crown), (12.0, 4.0));
        let dropped: Vec<(Why, usize)> = placed.dropped.into_iter().collect();
        assert_eq!(
            dropped,
            [
                (Why::Road, 1),
                (Why::Water, 1),
                (Why::House, 2),
                (Why::Junction, 1),
                (Why::Race, 1),
                (Why::Forest, 1),
                (Why::Crowded, 1),
                (Why::Thin, 1)
            ]
        );
    }

    /// A hedge across a road and along a mapped fence: cut at the road (the room off its
    /// edge and the hedge's half width), dropped along the fence (the map's wins); a
    /// plot's border alongside it yields, and keeps what runs away from it.
    #[test]
    fn hedges_keep_off_and_win_over_the_bakes_fences() {
        let roads = [road(
            RoadKind::Asphalt,
            6.0,
            &[(0.0, -500.0), (0.0, 500.0)],
            1,
        )];
        let mapped = [Fence {
            way: 7,
            home: None,
            kind: FenceKind::Rails,
            height: 1.2,
            width: 0.0,
            points: vec![(60.0, 11.0), (100.0, 11.0)],
        }];
        let mut land = land(&roads, &[], &[]);
        land.fences = &mapped;
        let hedge = Hedge {
            points: vec![(-100.0, 10.0), (100.0, 10.0)],
            height: 2.5,
            width: 2.0,
        };
        let (made, dropped) = hedges(&land, &[hedge]);
        assert_eq!(made.len(), 2, "{dropped:?}");
        for f in &made {
            assert_eq!((f.kind, f.height, f.width), (FenceKind::Hedge, 2.5, 2.0));
            for p in &f.points {
                // Half the road, the room off its edge, half the hedge.
                assert!(p.0.abs() >= 3.0 + ROAD_EDGE + 1.0, "{p:?}");
                assert!(p.0 < 60.0 - FENCE, "{p:?}");
            }
        }
        assert!(dropped[&Why::Road] > 0 && dropped[&Why::Fence] > 0);
        // A plot's border along it from x = -50 to -20, then away from it.
        let border = Fence {
            way: 0,
            home: None,
            kind: FenceKind::Panel,
            height: 1.8,
            width: 0.0,
            points: vec![(-50.0, 11.5), (-20.0, 11.5), (-20.0, 40.0)],
        };
        let left = yield_to(vec![border], &made);
        assert_eq!(left.len(), 1);
        assert!(
            left[0]
                .points
                .iter()
                .all(|p| p.1 > 10.0 + 1.0 + YIELD - 1e-6)
        );
        assert!(length(&left[0].points) > 20.0);
    }

    #[test]
    fn race_points_are_read() {
        let points = race_points(
            "race -73 2290 0 Races\nroute loop A\n  grid 1.5 2 90\n  3 4\n# 5 6\n  strip 7 8 350\n",
        );
        assert_eq!(points, vec![(1.5, 2.0), (3.0, 4.0), (7.0, 8.0)]);
    }

    #[test]
    fn a_line_not_green_is_a_wall_or_a_panel_fence_and_only_a_long_straight_one_stands() {
        let look = |ndvi, light, warm| LineLook { ndvi, light, warm };
        assert_eq!(wall(&look(0.3, 300.0, 10.0)), None, "green: a hedge");
        assert_eq!(wall(&look(-0.3, 400.0, 60.0)), None, "red as roof tiles");
        assert_eq!(wall(&look(0.0, 100.0, 0.0)), None, "too dark to tell");
        assert_eq!(wall(&look(0.0, 300.0, 40.0)), Some(FenceKind::Panel));
        assert_eq!(wall(&look(0.0, 500.0, 5.0)), Some(FenceKind::Wall));
        let fence = |points: Vec<Point>| Fence {
            way: 0,
            home: None,
            kind: FenceKind::Hedge,
            height: 5.0,
            width: 1.0,
            points,
        };
        let placed = walls(
            vec![
                fence(vec![(0.0, 0.0), (10.0, 0.0)]),
                fence(vec![(0.0, 0.0), (3.0, 0.0)]),
                fence(vec![(0.0, 0.0), (5.0, 5.0), (10.0, 0.0)]),
            ],
            FenceKind::Wall,
        );
        assert_eq!(placed.len(), 1, "only the long straight one");
        assert_eq!(placed[0].kind, FenceKind::Wall);
        assert_eq!(placed[0].height, WALL_HEIGHT.1);
        assert!(placed[0].width > 0.0);
    }
}
