//! Things in the gardens (user's decisions: all solid,
//! a pure function of the map): per plot (`plots.rs`), hashed from its house's id,
//! - behind the house 2–4 by the back garden's size (`picks`): a patio with a table and a
//!   parasol by the house's rear, a shed in a rear corner, a trampoline or a swing set,
//!   a raised vegetable bed, a rotary washing line, a firewood stack by the house, a
//!   fruit tree (a plant: its trunk is solid as every tree's), bushes along the rear
//!   border;
//! - in front: bins beside the drive behind the front fence, a letterbox by the gate;
//! - on a farm's plot: two or three of hay bales, a trailer and a manure heap.
//!
//! Every thing stays inside its plot, `CLEAR` off drives and paths (a parked car and the
//! way to it stay free; bins and the letterbox stand beside theirs, `BESIDE`), off the
//! borders, the houses, the roads (`OFF_ROAD`, for the AI drivers' lines), water and
//! other things and plants. The game draws them (`src/things.rs`) and puts a box per
//! thing (`format::thing::BOX`) into the obstacles.

use std::collections::HashMap;

use crate::Point;
use crate::fences::Fence;
use crate::format::{class, thing};
use crate::gardens::{Index, Plant, PlantKind, add, roll, scale, to_segment};
use crate::plots::{Drive, DriveIndex, Map, OFF_ROAD, Plots, Span, thickness};

/// A placed thing (in a garden here, by the way in `wayside.rs`): its kind and look
/// (`format::thing`), its middle, which way its length runs (radians from +x towards +z)
/// and its height (m).
#[derive(Clone, Copy, Debug)]
pub struct Thing {
    pub kind: u8,
    pub variant: u8,
    pub at: Point,
    pub angle: f64,
    pub height: f64,
}

impl Thing {
    /// A thing of `kind` in its first look and its box's height.
    pub fn new(kind: u8, at: Point, angle: f64) -> Self {
        Self {
            kind,
            variant: 0,
            at,
            angle,
            height: thing::BOX[kind as usize][2],
        }
    }

    fn axis(&self) -> Point {
        (self.angle.cos(), self.angle.sin())
    }

    /// Its solid box's corners.
    pub fn corners(&self) -> Vec<Point> {
        let [l, w, _] = thing::half(self.kind, self.variant);
        let (a, s) = (self.axis(), (-self.axis().1, self.axis().0));
        [(1.0, 1.0), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)]
            .iter()
            .map(|&(i, j)| add(add(self.at, scale(a, i * l)), scale(s, j * w)))
            .collect()
    }

    /// Points over its box grown by `margin`: corners, sides' middles, its middle.
    pub fn samples(&self, margin: f64) -> Vec<Point> {
        let [l, w, _] = thing::half(self.kind, self.variant);
        let (l, w) = (l + margin, w + margin);
        let (a, s) = (self.axis(), (-self.axis().1, self.axis().0));
        let mut out = Vec::new();
        for i in [-1.0, 0.0, 1.0] {
            for j in [-1.0, 0.0, 1.0] {
                out.push(add(add(self.at, scale(a, i * l)), scale(s, j * w)));
            }
        }
        out
    }
}

/// Drives and paths: a thing keeps this far off them (m), but bins and the letterbox,
/// which stand beside theirs, this far.
const CLEAR: f64 = 1.0;
const BESIDE: f64 = 0.3;
/// A thing keeps this far off a border's side (m), off a house (but a patio, by its
/// house's rear), and between its reach and another's.
const OFF_BORDER: f64 = 0.4;
const OFF_HOUSE: f64 = 0.6;
const APART: f64 = 0.3;
/// A plant keeps this far from a thing's reach: a tree, a bush (m).
const TREE_ROOM: f64 = 1.5;
const BUSH_ROOM: f64 = 0.5;
/// Back gardens this big (m²) get 2, 3 or 4 things; smaller ones none.
const PICKS: [f64; 3] = [40.0, 150.0, 400.0];
/// Nothing stands this near a lake's outline (m).
const LAKE_ROOM: f64 = 8.0;
/// The share of play picks that are a trampoline (the rest swing sets), and no trampoline
/// this near another (m: never in two gardens side by side).
const TRAMPOLINE_SHARE: f64 = 0.3;
const TRAMPOLINES_APART: f64 = 40.0;
/// Random places tried per thing.
const TRIES: u64 = 12;

/// What may stand in a back garden, one pick each (a play thing: a trampoline or a swing
/// set; bushes: two or three along the rear border; a fruit tree).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pick {
    Patio,
    Shed,
    Play,
    Bed,
    WashingLine,
    Firewood,
    FruitTree,
    Bushes,
}

const BACK: [Pick; 8] = [
    Pick::Patio,
    Pick::Shed,
    Pick::Play,
    Pick::Bed,
    Pick::WashingLine,
    Pick::Firewood,
    Pick::FruitTree,
    Pick::Bushes,
];

/// How many things a back garden of `area` (m²) gets.
fn picks(area: f64) -> usize {
    PICKS.iter().filter(|&&a| area >= a).count() + usize::from(area >= PICKS[0])
}

pub struct Things {
    pub things: Vec<Thing>,
    /// The fruit trees.
    pub plants: Vec<Plant>,
}

/// The things in `plots`' gardens, with `fences` (the map's and the bake's), `plants`
/// (the gardens') and `objects` (`wayside.rs`) on the map.
pub fn things(
    map: &Map,
    plots: &Plots,
    fences: &[Fence],
    plants: &[Plant],
    objects: &[Thing],
) -> Things {
    let all: Vec<Drive> = plots.drives.iter().chain(&plots.paths).copied().collect();
    let drives = DriveIndex::new(&all);
    let fence_index =
        Index::new((fences.iter().enumerate()).map(|(k, f)| (k, f.points.as_slice(), false)));
    let mut placed = Placed {
        things: Vec::new(),
        plants: Vec::new(),
        cells: HashMap::new(),
        trampolines: Vec::new(),
    };
    for p in plants {
        placed.remember(p.at, plant_room(p.kind));
    }
    for t in objects {
        placed.remember(t.at, thing::REACH[t.kind as usize]);
    }
    let mut drives_of: HashMap<usize, Vec<&Drive>> = HashMap::new();
    for d in &all {
        drives_of.entry(d.house).or_default().push(d);
    }
    for plot in &plots.plots {
        let h = plot.house;
        let id = map.houses[h].id;
        let frame = &plot.frame;
        let Span(hs0, hs1, _, hd1) = plot.house_span;
        let local: Vec<(f64, f64)> = plot.ring.iter().map(|&(p, _)| frame.local(p)).collect();
        let (s_lo, s_hi, _, d_hi) = local.iter().fold(
            (f64::MAX, f64::MIN, f64::MAX, f64::MIN),
            |(a, b, c, d), &(s, t)| (a.min(s), b.max(s), c.min(t), d.max(t)),
        );
        // Whether `thing` may stand there (keeping `clear` off drives and paths).
        let fits = |thing: &Thing, clear: f64, placed: &Placed| -> bool {
            let reach = thing::REACH[thing.kind as usize];
            let own_house = thing.kind == thing::PATIO;
            placed.free(thing.at, reach)
                && thing.samples(0.0).iter().all(|&p| {
                    plot.holds(p, 0.2)
                        && map.road_at(p, OFF_ROAD, usize::MAX).is_none()
                        && !wet(map, p, 1.0)
                        && !drives.near(&all, p, clear)
                        && !matches!(
                            (map.land)(p),
                            class::WATER | class::FOREST | class::FARMLAND..=class::SCRUB
                        )
                })
                && thing
                    .samples(if own_house { 0.2 } else { OFF_HOUSE })
                    .iter()
                    .all(|&p| map.house_at(p, 0.0, |_| false).is_none())
                && thing.samples(0.0).iter().all(|&p| {
                    (fence_index.near(p).iter()).all(|&(f, i)| {
                        let fence = &fences[f];
                        to_segment(p, fence.points[i], fence.points[i + 1])
                            > thickness(fence.kind) / 2.0 + OFF_BORDER
                    })
                })
        };
        let along = frame.along;
        let inward = frame.inward;
        let angle_of = |axis: Point| axis.1.atan2(axis.0);
        let try_place = |placed: &mut Placed,
                         kind: u8,
                         spots: &[(f64, f64)],
                         axes: &[Point],
                         clear: f64|
         -> bool {
            for &(s, d) in spots {
                for &axis in axes {
                    let thing = Thing::new(kind, frame.at(s, d), angle_of(axis));
                    if fits(&thing, clear, placed) {
                        placed.add(thing);
                        return true;
                    }
                }
            }
            false
        };
        // Random spots in the back garden, `margin` in.
        let random = |salt: u64, margin: f64| -> Vec<(f64, f64)> {
            (0..TRIES)
                .map(|t| {
                    let s = s_lo + margin + roll(id, salt + 2 * t) * (s_hi - s_lo - 2.0 * margin);
                    let d = hd1
                        + margin
                        + roll(id, salt + 2 * t + 1) * (d_hi - hd1 - 2.0 * margin).max(0.0);
                    (s, d)
                })
                .collect()
        };

        if plot.farm {
            // In the farm's yard and behind: hay, a trailer, a manure heap.
            let mut kinds = [thing::HAY, thing::HAY, thing::TRAILER, thing::MANURE];
            sort_by_roll(&mut kinds, id, 70);
            let count = 2 + usize::from(roll(id, 71) < 0.5);
            // (From the road's verge in.)
            let e_lo = 4.0;
            let mut done = 0;
            for (k, &kind) in kinds.iter().enumerate() {
                if done == count {
                    break;
                }
                let spots: Vec<(f64, f64)> = (0..TRIES)
                    .map(|t| {
                        let s = s_lo + 2.5 + roll(id, 100 * k as u64 + 2 * t) * (s_hi - s_lo - 5.0);
                        let d = e_lo + roll(id, 100 * k as u64 + 2 * t + 1) * (d_hi - 2.5 - e_lo);
                        (s, d)
                    })
                    .collect();
                done += usize::from(try_place(
                    &mut placed,
                    kind,
                    &spots,
                    &[along, inward],
                    CLEAR,
                ));
            }
            continue;
        }

        // In front: bins beside the drive behind the fence, a letterbox by the gate.
        for drive in drives_of.get(&h).into_iter().flatten() {
            let (dx, dz) = (drive.end.0 - drive.mouth.0, drive.end.1 - drive.mouth.1);
            let len = dx.hypot(dz).max(1e-9);
            let (a, side) = ((dx / len, dz / len), (-dz / len, dx / len));
            let (salt, kind) = match drive.kind {
                crate::plots::DriveKind::Path => (80, thing::LETTERBOX),
                _ => (81, thing::BINS),
            };
            if roll(id, salt) > 0.8 {
                continue;
            }
            let [l, w, _] = thing::BOX[kind as usize];
            let out = drive.width / 2.0 + BESIDE + l + 0.1;
            for back in [2.6, 3.4, 4.2] {
                let first = if roll(id, salt + 10) < 0.5 { 1.0 } else { -1.0 };
                let mut done = false;
                for sign in [first, -first] {
                    let at = add(
                        add(drive.mouth, scale(a, back + w)),
                        scale(side, sign * out),
                    );
                    let thing = Thing::new(kind, at, side.1.atan2(side.0));
                    if fits(&thing, BESIDE, &placed) {
                        placed.add(thing);
                        done = true;
                        break;
                    }
                }
                if done {
                    break;
                }
            }
        }

        // Behind the house.
        let area = (s_hi - s_lo) * (d_hi - hd1);
        let mut order = BACK;
        sort_by_roll(&mut order, id, 200);
        let count = picks(area);
        let mut done = 0;
        let mid = (hs0 + hs1) / 2.0;
        for pick in order {
            if done == count {
                break;
            }
            let ok = match pick {
                Pick::Patio => {
                    let [_, w, _] = thing::BOX[thing::PATIO as usize];
                    let spots: Vec<(f64, f64)> = [0.0, -2.0, 2.0]
                        .iter()
                        .map(|&o| (mid + o + (roll(id, 210) - 0.5), hd1 + 0.3 + w))
                        .collect();
                    try_place(&mut placed, thing::PATIO, &spots, &[along], CLEAR)
                }
                Pick::Shed => {
                    let [l, w, _] = thing::BOX[thing::SHED as usize];
                    let mut spots = vec![
                        (s_lo + l + 1.0, d_hi - w - 1.0),
                        (s_hi - l - 1.0, d_hi - w - 1.0),
                    ];
                    if roll(id, 220) < 0.5 {
                        spots.reverse();
                    }
                    spots.extend(random(230, 2.0));
                    try_place(&mut placed, thing::SHED, &spots, &[along, inward], CLEAR)
                }
                Pick::Play => {
                    // A trampoline in few gardens and never in two side by side.
                    let here = frame.at((s_lo + s_hi) / 2.0, hd1);
                    let kind = if roll(id, 240) < TRAMPOLINE_SHARE
                        && (placed.trampolines.iter())
                            .all(|t| (t.0 - here.0).hypot(t.1 - here.1) > TRAMPOLINES_APART)
                    {
                        thing::TRAMPOLINE
                    } else {
                        thing::SWING
                    };
                    try_place(
                        &mut placed,
                        kind,
                        &random(250, 2.0),
                        &[along, inward],
                        CLEAR,
                    )
                }
                Pick::Bed => try_place(
                    &mut placed,
                    thing::BED,
                    &random(270, 1.5),
                    &[along, inward],
                    CLEAR,
                ),
                Pick::WashingLine => try_place(
                    &mut placed,
                    thing::WASHING_LINE,
                    &random(290, 1.6),
                    &[along],
                    CLEAR,
                ),
                Pick::Firewood => {
                    let [l, w, _] = thing::BOX[thing::FIREWOOD as usize];
                    let mut spots = vec![
                        (hs0 + l + 0.3, hd1 + 0.7 + w),
                        (hs1 - l - 0.3, hd1 + 0.7 + w),
                    ];
                    spots.extend(random(310, 1.5));
                    try_place(
                        &mut placed,
                        thing::FIREWOOD,
                        &spots,
                        &[along, inward],
                        CLEAR,
                    )
                }
                Pick::FruitTree => {
                    let room = plant_room(PlantKind::Fruit);
                    let spot = random(330, 3.0)
                        .into_iter()
                        .map(|(s, d)| frame.at(s, d))
                        .find(|&p| {
                            placed.free(p, room)
                                && !wet(map, p, room + 2.0)
                                && plot.holds(p, room)
                                && map.house_at(p, room + 1.0, |_| false).is_none()
                                && !drives.near(&all, p, room + CLEAR)
                                && map.road_at(p, OFF_ROAD + room, usize::MAX).is_none()
                                && (fence_index.near(p).iter()).all(|&(f, i)| {
                                    to_segment(p, fences[f].points[i], fences[f].points[i + 1])
                                        > room
                                })
                        });
                    if let Some(at) = spot {
                        placed.remember(at, room);
                        placed.plants.push(Plant {
                            at,
                            kind: PlantKind::Fruit,
                            size: 4.0 + 1.5 * roll(id, 340),
                        });
                    }
                    spot.is_some()
                }
                Pick::Bushes => {
                    // Along the rear border, a metre in.
                    let [_, w, _] = thing::BOX[thing::BUSH as usize];
                    let d = d_hi - w - OFF_BORDER - 0.5;
                    let mut any = false;
                    for (k, t) in [0.2, 0.45, 0.7].iter().enumerate() {
                        let s = s_lo + (s_hi - s_lo) * (t + 0.1 * (roll(id, 350 + k as u64) - 0.5));
                        any |= try_place(&mut placed, thing::BUSH, &[(s, d)], &[along], CLEAR);
                    }
                    any
                }
            };
            done += usize::from(ok);
        }
    }
    Things {
        things: placed.things,
        plants: placed.plants,
    }
}

/// Whether `p` is within `room` of a waterway's bed, or within `LAKE_ROOM` of a lake (by
/// its land use: the game draws a lake's water some way past its outline).
fn wet(map: &Map, p: Point, room: f64) -> bool {
    map.near_water(p, room)
        || (0..=16).any(|k| {
            let r = if k == 0 {
                0.0
            } else if k <= 8 {
                LAKE_ROOM / 2.0
            } else {
                LAKE_ROOM
            };
            let a = k as f64 * std::f64::consts::FRAC_PI_4;
            (map.land)((p.0 + r * a.cos(), p.1 + r * a.sin())) == class::WATER
        })
}

/// The room a plant keeps from a thing's reach.
fn plant_room(kind: PlantKind) -> f64 {
    match kind {
        PlantKind::Bush => BUSH_ROOM,
        _ => TREE_ROOM,
    }
}

/// Sorts `items` by a roll each from `id` (a shuffle that every bake makes alike).
fn sort_by_roll<T>(items: &mut [T], id: u64, salt: u64) {
    let mut keyed: Vec<(f64, usize)> = (0..items.len())
        .map(|k| (roll(id, salt + k as u64), k))
        .collect();
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Apply the order as a permutation, by swaps.
    let mut order: Vec<usize> = keyed.into_iter().map(|(_, k)| k).collect();
    for i in 0..order.len() {
        while order[i] != i {
            let j = order[i];
            items.swap(i, j);
            order.swap(i, j);
        }
    }
}

/// What's placed so far: things and fruit trees, and every place taken with its reach.
struct Placed {
    things: Vec<Thing>,
    plants: Vec<Plant>,
    cells: HashMap<(i64, i64), Vec<(Point, f64)>>,
    /// The trampolines so far.
    trampolines: Vec<Point>,
}

impl Placed {
    const CELL: f64 = 8.0;

    fn cell(p: Point) -> (i64, i64) {
        (
            (p.0 / Self::CELL).floor() as i64,
            (p.1 / Self::CELL).floor() as i64,
        )
    }

    fn remember(&mut self, at: Point, reach: f64) {
        self.cells
            .entry(Self::cell(at))
            .or_default()
            .push((at, reach));
    }

    fn add(&mut self, thing: Thing) {
        self.remember(thing.at, thing::REACH[thing.kind as usize]);
        if thing.kind == thing::TRAMPOLINE {
            self.trampolines.push(thing.at);
        }
        self.things.push(thing);
    }

    /// Whether a thing reaching this far may stand at `at`.
    fn free(&self, at: Point, reach: f64) -> bool {
        let (cx, cz) = Self::cell(at);
        (cx - 1..=cx + 1).all(|x| {
            (cz - 1..=cz + 1).all(|z| {
                (self.cells.get(&(x, z)).into_iter().flatten())
                    .all(|&(p, r)| (p.0 - at.0).hypot(p.1 - at.1) >= r + reach + APART)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gardens::House;
    use crate::plots::{Map, plots};
    use crate::roads::{Road, RoadKind};

    /// A row of houses with deep back gardens and hedges: every plot gets things, none
    /// on a drive, a path, a road or a border, none overlapping another, all inside their
    /// plots; the same every time.
    #[test]
    fn things_stand_in_the_gardens_clear_of_drives_and_borders() {
        let outlines: Vec<[Point; 4]> = (0..4)
            .map(|k| {
                let x = k as f64 * 22.0;
                [(x, 8.0), (x + 10.0, 8.0), (x + 10.0, 17.0), (x, 17.0)]
            })
            .collect();
        let houses: Vec<House> = (outlines.iter().enumerate())
            .map(|(k, o)| House {
                id: 300 + k as u64,
                outline: o,
                kind: 0,
                may: true,
                front: Some((0.0, -1.0)),
            })
            .collect();
        let way: Vec<(i64, Point)> = (0..=120)
            .map(|i| (i as i64 + 1, (i as f64 - 20.0, 0.0)))
            .collect();
        let mut road = Road::new(RoadKind::Asphalt, 6.0, false, &way);
        road.widths = vec![6.0; road.points.len()];
        let roads = [road];
        let land = |_: Point| class::RESIDENTIAL;
        let map = Map::new(&houses, &roads, &[false], &[], &[], &land);
        let plots = plots(&map);
        let made = things(&map, &plots, &plots.fences, &[], &[]);
        assert!(made.things.len() >= 8, "{} things", made.things.len());
        let drives: Vec<Drive> = plots.drives.iter().chain(&plots.paths).copied().collect();
        for (i, t) in made.things.iter().enumerate() {
            assert!(
                plots
                    .plots
                    .iter()
                    .any(|p| t.corners().iter().all(|&c| p.holds(c, 0.0))),
                "{t:?} outside every plot"
            );
            for c in t.samples(0.0) {
                assert!(
                    map.road_at(c, OFF_ROAD, usize::MAX).is_none(),
                    "{t:?} by the road"
                );
                for d in &drives {
                    assert!(d.distance(c) > BESIDE - 1e-6, "{t:?} on a drive or path");
                }
                for f in &plots.fences {
                    for w in f.points.windows(2) {
                        assert!(
                            to_segment(c, w[0], w[1]) > thickness(f.kind) / 2.0,
                            "{t:?} on a border"
                        );
                    }
                }
            }
            for u in &made.things[i + 1..] {
                let apart = (u.at.0 - t.at.0).hypot(u.at.1 - t.at.1);
                let reach = thing::REACH[t.kind as usize] + thing::REACH[u.kind as usize];
                assert!(apart >= reach, "{t:?} and {u:?} overlap");
            }
        }
        let again = things(&map, &plots, &plots.fences, &[], &[]);
        assert_eq!(again.things.len(), made.things.len());
    }
}
