//! Front gardens: between a house's side facing the road and the road (or its sidewalk),
//! when that's 1.5–15 m deep, a lawn with a bush or two (sometimes a small tree), edged
//! along the road by a low fence, wall or hedge 0.5 m off a sidewalk's edge or 1.8 m off a
//! road's (a verge; gaps for
//! driveways and paths, a gate in front of the door); hedges or fences between
//! neighbours closer than 8 m, from the front back to the houses' rear line. Farms (a
//! barn or farm building near) get a gravel yard and no fence instead. None for a
//! building tagged `garden=no`, and no fence where the map has a barrier already.
//! Everything is hashed from the houses' ids, so every bake makes the same gardens.

use std::collections::HashMap;

use crate::Point;
use crate::fences::{Fence, FenceKind};
use crate::roads::{Road, RoadKind};

/// A garden this deep at least and at most (m), wall to road edge.
const SHALLOWEST: f64 = 1.5;
const DEEPEST: f64 = 15.0;
/// The fence's side stands this far off a sidewalk's edge, as map fences do off roads
/// (m)...
const OFF_EDGE: f64 = 0.5;
/// ...and this far off a road's, leaving a verge: the AI drivers' racing lines keep
/// `KEEP_OFF` (1.8 m) from obstacles, and fences nearer took the room to pass (m).
const OFF_ROAD: f64 = 1.8;
/// The fence runs on this far past the house's front corners (m).
const BEYOND: f64 = 1.5;
/// Fence points this far apart (m).
const STEP: f64 = 0.5;
/// A gate this wide in front of the door (m).
const GATE: f64 = 1.2;
/// Room kept from other roads (driveways, paths) and houses (m).
const ROOM: f64 = 0.6;
/// Room kept from a junction's curbed corner (m): racing lines cut across them.
const CORNER_ROOM: f64 = 2.5;
/// Neighbours closer than this get a hedge or fence between them (m).
const NEIGHBOURS: f64 = 8.0;
/// A farm building this near makes the plot a farm (m).
const FARM_REACH: f64 = 25.0;
/// No fence where a mapped barrier is this near (m).
const MAPPED_REACH: f64 = 3.0;
const CELL: f64 = 8.0;

/// A bush or tree the bake places (in a garden, or in the open country: `country.rs`).
pub struct Plant {
    pub at: Point,
    pub kind: PlantKind,
    /// Its height (m).
    pub size: f64,
}

/// What a plant is (the game's `PlantKind`; its byte in the map file).
#[allow(dead_code)] // Broadleaf and fruit trees come with `country.rs`'s next rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlantKind {
    Bush = 0,
    /// A small tree in a front garden.
    GardenTree = 1,
    /// A broadleaf in the open country.
    Broadleaf = 2,
    Fruit = 3,
    /// A slim tree on a stream's bank.
    Bank = 4,
}

/// What a house is for the gardens.
pub struct House<'a> {
    pub id: u64,
    pub outline: &'a [Point],
    pub kind: u8,
    /// Not a piece of a split outline, nor tagged `garden=no`.
    pub may: bool,
    /// The way to the road (unit), if one is near.
    pub front: Option<Point>,
}

/// The gardens: fences and hedges, plants, and the ground: (cell centre, lawn or yard).
pub struct Gardens {
    pub fences: Vec<Fence>,
    pub plants: Vec<Plant>,
    pub lawn: Vec<Point>,
    pub yard: Vec<Point>,
    pub count: usize,
}

fn hash(n: u64) -> f64 {
    let mut h = n.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^= h >> 31;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 29;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

pub fn roll(id: u64, salt: u64) -> f64 {
    hash(id ^ salt.wrapping_mul(0x632b_e59b_d9b4_e019))
}

fn add(a: Point, b: Point) -> Point {
    (a.0 + b.0, a.1 + b.1)
}

fn scale(a: Point, s: f64) -> Point {
    (a.0 * s, a.1 * s)
}

fn dot(a: Point, b: Point) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dz * dz).max(1e-12);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dz) / len2).clamp(0.0, 1.0);
    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dz * t)
}

/// A rectangle fitted to an outline as the game does (`buildings::Footprint`): centre,
/// axis along its length, half length and half width.
fn fit(outline: &[Point]) -> (Point, Point, f64, f64) {
    let n = outline.len();
    let longest = (0..n)
        .map(|i| {
            (
                outline[(i + 1) % n].0 - outline[i].0,
                outline[(i + 1) % n].1 - outline[i].1,
            )
        })
        .max_by(|a, b| dot(*a, *a).total_cmp(&dot(*b, *b)))
        .unwrap_or((1.0, 0.0));
    let len = dot(longest, longest).sqrt().max(1e-9);
    let mut axis = (longest.0 / len, longest.1 / len);
    let extent = |dir: Point| {
        outline
            .iter()
            .map(|p| dot(*p, dir))
            .fold((f64::MAX, f64::MIN), |(lo, hi), d| (lo.min(d), hi.max(d)))
    };
    let perp = |a: Point| (-a.1, a.0);
    let ((a0, a1), (p0, p1)) = (extent(axis), extent(perp(axis)));
    let centre = add(
        scale(axis, (a0 + a1) / 2.0),
        scale(perp(axis), (p0 + p1) / 2.0),
    );
    let (mut hl, mut hw) = ((a1 - a0) / 2.0, (p1 - p0) / 2.0);
    if hw > hl {
        (hl, hw, axis) = (hw, hl, perp(axis));
    }
    (centre, axis, hl, hw)
}

/// Segments of lines in an 8 m grid.
struct Index(HashMap<(i64, i64), Vec<(usize, usize)>>);

impl Index {
    fn new<'a>(lines: impl Iterator<Item = (usize, &'a [Point], bool)>) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<(usize, usize)>> = HashMap::new();
        for (k, p, closed) in lines {
            let n = p.len();
            let segments = if closed { n } else { n.saturating_sub(1) };
            for i in 0..segments {
                let (a, b) = (p[i], p[(i + 1) % n]);
                for cx in cell(a.0.min(b.0) - 8.0)..=cell(a.0.max(b.0) + 8.0) {
                    for cz in cell(a.1.min(b.1) - 8.0)..=cell(a.1.max(b.1) + 8.0) {
                        cells.entry((cx, cz)).or_default().push((k, i));
                    }
                }
            }
        }
        Self(cells)
    }

    fn near(&self, p: Point) -> &[(usize, usize)] {
        self.0
            .get(&(cell(p.0), cell(p.1)))
            .map_or(&[], Vec::as_slice)
    }
}

fn cell(v: f64) -> i64 {
    (v / CELL).floor() as i64
}

/// The gardens of all `houses` along `roads` (sidewalks included), keeping off the
/// mapped `barriers`.
pub fn gardens(
    houses: &[House],
    roads: &[Road],
    corners: &[Vec<Point>],
    barriers: &[Fence],
) -> Gardens {
    let corner_index = Index::new(
        corners
            .iter()
            .enumerate()
            .map(|(k, c)| (k, c.as_slice(), true)),
    );
    let road_index = Index::new(
        roads
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind != RoadKind::Water && !r.bridge)
            .map(|(k, r)| (k, r.points.as_slice(), false)),
    );
    let house_index = Index::new(houses.iter().enumerate().map(|(k, h)| (k, h.outline, true)));
    let barrier_index = Index::new(
        barriers
            .iter()
            .enumerate()
            .map(|(k, f)| (k, f.points.as_slice(), false)),
    );
    // The road (index) covering `p`, if any, with `room` more around it (but `except`).
    let road_at = |p: Point, room: f64, except: usize| -> Option<usize> {
        road_index.near(p).iter().find_map(|&(r, i)| {
            let road = &roads[r];
            let half = road.widths[i].max(road.widths[i + 1]) / 2.0;
            let near = to_segment(p, road.points[i], road.points[i + 1]) < half + room;
            (r != except && near).then_some(r)
        })
    };
    // How far a fence stands off the edge of road `r` (a sidewalk or a road).
    let off = |r: usize| if roads[r].raised { OFF_EDGE } else { OFF_ROAD };
    // Whether `p` is on a curbed corner or within `room` of one.
    let on_corner = |p: Point, room: f64| -> bool {
        corner_index.near(p).iter().any(|&(c, i)| {
            let o = &corners[c];
            crate::terrain::inside(o, p) || to_segment(p, o[i], o[(i + 1) % o.len()]) < room
        })
    };
    let near_house = |p: Point, room: f64, except: usize| -> bool {
        house_index.near(p).iter().any(|&(h, i)| {
            if h == except {
                return false;
            }
            let o = houses[h].outline;
            crate::terrain::inside(o, p) || to_segment(p, o[i], o[(i + 1) % o.len()]) < room
        })
    };
    let farm_near = |c: Point| -> bool {
        house_index.near(c).iter().any(|&(h, _)| {
            crate::houses::farm(houses[h].kind) && {
                let (hc, ..) = fit(houses[h].outline);
                (hc.0 - c.0).hypot(hc.1 - c.1) < FARM_REACH
            }
        })
    };

    let mut made = Gardens {
        fences: Vec::new(),
        plants: Vec::new(),
        lawn: Vec::new(),
        yard: Vec::new(),
        count: 0,
    };
    // Per garden house: its frame (centre, along its front, towards the road), the front
    // wall's distance from the centre, the fence's depth at its ends, its half length,
    // fence kind and height.
    struct Front {
        house: usize,
        centre: Point,
        along: Point,
        out: Point,
        wall: f64,
        half: f64,
        depth: (f64, f64),
        kind: FenceKind,
        height: f64,
        farm: bool,
    }
    let mut fronts: Vec<Front> = Vec::new();
    for (h, house) in houses.iter().enumerate() {
        let Some(dir) = house.front else { continue };
        if house.kind != 0 || !house.may {
            continue;
        }
        let (centre, axis, hl, hw) = fit(house.outline);
        let perp = (-axis.1, axis.0);
        // The side most facing the road.
        let sides = [
            (axis, hl, hw),
            (scale(axis, -1.0), hl, hw),
            (perp, hw, hl),
            (scale(perp, -1.0), hw, hl),
        ];
        let &(out, wall, half) = sides
            .iter()
            .max_by(|a, b| dot(a.0, dir).total_cmp(&dot(b.0, dir)))
            .unwrap();
        let along = (-out.1, out.0);
        // From the wall along `out`, how far to the first road or sidewalk.
        let depth_at = |u: f64| -> Option<(f64, usize)> {
            let base = add(add(centre, scale(out, wall)), scale(along, u));
            let mut t = 0.25;
            while t <= DEEPEST + OFF_EDGE {
                if let Some(r) = road_at(add(base, scale(out, t)), 0.0, usize::MAX) {
                    return Some((t, r));
                }
                t += 0.25;
            }
            None
        };
        let Some((depth, _)) = depth_at(0.0) else {
            continue;
        };
        if !(SHALLOWEST..=DEEPEST).contains(&depth) {
            continue;
        }
        made.count += 1;
        let id = house.id;
        let farm = farm_near(centre);
        let kind_roll = roll(id, 1);
        let (kind, height) = if kind_roll < 0.3 {
            (FenceKind::Hedge, 1.0 + 0.4 * roll(id, 2))
        } else if kind_roll < 0.6 {
            (FenceKind::Rails, 0.9)
        } else if kind_roll < 0.8 {
            (FenceKind::Metal, 1.0)
        } else {
            (FenceKind::Wall, 0.6 + 0.3 * roll(id, 2))
        };
        // The fence along the road's edge, OFF_EDGE off it (its side, as the game draws
        // it this thick: `fences.rs`).
        let thickness = match kind {
            FenceKind::Hedge => 0.9,
            FenceKind::Wall => 0.3,
            _ => 0.12,
        };
        let mapped = |p: Point| {
            barrier_index.near(p).iter().any(|&(f, i)| {
                to_segment(p, barriers[f].points[i], barriers[f].points[i + 1]) < MAPPED_REACH
            })
        };
        let mut run: Vec<Point> = Vec::new();
        let mut runs: Vec<Vec<Point>> = Vec::new();
        let (mut first_depth, mut last_depth) = (depth, depth);
        let mut u = -half - BEYOND;
        let mut ground: Vec<(f64, f64)> = Vec::new();
        while u <= half + BEYOND + 1e-9 {
            let keep = depth_at(u)
                .filter(|(d, _)| (SHALLOWEST..=DEEPEST).contains(d))
                .and_then(|(d, edge)| {
                    let at = add(
                        add(add(centre, scale(out, wall)), scale(along, u)),
                        scale(out, d - off(edge) - thickness / 2.0),
                    );
                    // A gate before the door, and no fence squeezed against the wall.
                    let gate = u.abs() < GATE / 2.0 || d - off(edge) - thickness < 1.0;
                    let clear = road_at(at, ROOM, edge).is_none()
                        && !on_corner(at, CORNER_ROOM)
                        && !near_house(at, ROOM, h);
                    if u.abs() <= half {
                        ground.push((u, d));
                    }
                    (clear && !gate && !farm && !mapped(at)).then_some((at, d))
                });
            match keep {
                Some((at, d)) => {
                    if run.is_empty() && runs.is_empty() {
                        first_depth = d;
                    }
                    last_depth = d;
                    run.push(at);
                }
                None if run.len() >= 2 => runs.push(std::mem::take(&mut run)),
                None => run.clear(),
            }
            u += STEP;
        }
        if run.len() >= 2 {
            runs.push(run);
        }
        for points in runs {
            made.fences.push(Fence {
                way: 0,
                kind,
                height,
                points,
            });
        }
        // The ground: lawn (or a farm's yard) on a 2 m lattice, inside the strip.
        for &(u, d) in &ground {
            if (u * 2.0).round() % 4.0 != 0.0 {
                continue;
            }
            let mut t = 1.0;
            while t < d - OFF_EDGE {
                let p = add(
                    add(add(centre, scale(out, wall)), scale(along, u)),
                    scale(out, t),
                );
                if farm {
                    made.yard.push(p)
                } else {
                    made.lawn.push(p)
                }
                t += 2.0;
            }
        }
        // A bush or two, sometimes a small tree, off the way to the door.
        if !farm {
            let count = 1 + (roll(id, 3) * 2.0) as usize;
            for k in 0..count {
                let side = if k % 2 == 0 { -1.0 } else { 1.0 };
                let u = side * (1.5 + roll(id, 10 + k as u64) * (half - 1.5).max(0.0));
                let t = 0.8 + roll(id, 20 + k as u64) * (depth - OFF_ROAD - 1.6).max(0.0);
                let at = add(
                    add(add(centre, scale(out, wall)), scale(along, u)),
                    scale(out, t),
                );
                let tree = depth > 5.0 && roll(id, 30 + k as u64) < 0.25;
                if road_at(at, 0.8, usize::MAX).is_none() && !near_house(at, 0.8, usize::MAX) {
                    made.plants.push(Plant {
                        at,
                        kind: if tree {
                            PlantKind::GardenTree
                        } else {
                            PlantKind::Bush
                        },
                        size: if tree {
                            3.5 + 2.0 * roll(id, 40)
                        } else {
                            0.7 + 0.6 * roll(id, 41)
                        },
                    });
                }
            }
        }
        fronts.push(Front {
            house: h,
            centre,
            along,
            out,
            wall,
            half,
            depth: (first_depth, last_depth),
            kind,
            height,
            farm,
        });
    }

    // Between neighbours: along the gap's middle, from the front fence back to the rear
    // of the two houses.
    let front_index: HashMap<usize, usize> = fronts
        .iter()
        .enumerate()
        .map(|(k, f)| (f.house, k))
        .collect();
    for f in &fronts {
        if f.farm {
            continue;
        }
        let project = |p: Point| {
            let d = (p.0 - f.centre.0, p.1 - f.centre.1);
            (dot(d, f.along), dot(d, f.out))
        };
        let near: std::collections::BTreeSet<usize> =
            house_index.near(f.centre).iter().map(|&(o, _)| o).collect();
        for o in near {
            // Each pair once, from the house on the left.
            if o == f.house || !front_index.contains_key(&o) {
                continue;
            }
            let other = &fronts[front_index[&o]];
            if other.farm || dot(other.out, f.out) < 0.7 {
                continue;
            }
            let corners = houses[o].outline.iter().map(|&p| project(p));
            let (u_lo, v_lo, v_hi) = corners
                .fold((f64::MAX, f64::MAX, f64::MIN), |(u, lo, hi), (pu, pv)| {
                    (u.min(pu), lo.min(pv), hi.max(pv))
                });
            let gap = u_lo - f.half;
            if !(1.5..NEIGHBOURS).contains(&gap) || v_hi < -f.wall || v_lo > f.wall {
                continue;
            }
            let u = f.half + gap / 2.0;
            let front = f.wall + f.depth.1.min(other.depth.0) - OFF_ROAD;
            let rear = (-f.wall).max(v_lo);
            let mut points = Vec::new();
            let mut v = front - STEP;
            while v >= rear {
                let at = add(add(f.centre, scale(f.along, u)), scale(f.out, v));
                let blocked = road_at(at, ROOM, usize::MAX).is_some() || on_corner(at, CORNER_ROOM);
                if blocked || near_house(at, 0.4, usize::MAX) {
                    break;
                }
                points.push(at);
                v -= STEP;
            }
            if points.len() >= 3 {
                let (kind, height) = if roll(houses[f.house].id, 4) < 0.5 {
                    (FenceKind::Hedge, 1.6)
                } else {
                    (f.kind, f.height.max(1.0))
                };
                made.fences.push(Fence {
                    way: 0,
                    kind,
                    height,
                    points,
                });
            }
        }
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A road along x, a house 6 m off its edge with its front to it, a driveway beside:
    /// a fence 1.8 m off the road's edge with a gate at the door and a gap at the
    /// driveway, a lawn and plants.
    #[test]
    fn a_house_by_the_road_gets_a_front_garden() {
        let way: Vec<(i64, Point)> = (0..=60).map(|i| (i as i64 + 1, (i as f64, 0.0))).collect();
        let mut road = Road::new(RoadKind::Asphalt, 6.0, false, &way);
        road.widths = vec![6.0; road.points.len()];
        let mut drive = Road::new(
            RoadKind::Asphalt,
            3.0,
            false,
            &[(100, (36.0, 0.0)), (101, (36.0, 15.0))],
        );
        drive.widths = vec![3.0; drive.points.len()];
        let outline = [(20.0, 9.0), (32.0, 9.0), (32.0, 18.0), (20.0, 18.0)];
        let houses = [House {
            id: 5,
            outline: &outline,
            kind: 0,
            may: true,
            front: Some((0.0, -1.0)),
        }];
        let g = gardens(&houses, &[road, drive], &[], &[]);
        assert_eq!(g.count, 1);
        assert!(!g.fences.is_empty());
        for f in &g.fences {
            for p in &f.points {
                assert!((4.7..5.5).contains(&p.1), "fence at {p:?}");
                assert!((p.0 - 26.0).abs() > GATE / 2.0 - 0.3, "no gate at {p:?}");
                assert!(
                    (p.0 - 36.0).abs() > 1.5 + ROOM - 0.3,
                    "on the driveway at {p:?}"
                );
            }
        }
        assert!(!g.lawn.is_empty() && !g.plants.is_empty());
        // The same every time.
        let again = gardens(&houses, &[], &[], &[]);
        assert_eq!(again.count, 0);
    }
}
