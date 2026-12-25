//! Plots: every house with a road for cars near gets a plot of land round it, the way
//! German village parcels lie (user's decisions):
//! - A strip at right angles to its street (the nearest road for cars that isn't a
//!   mapped driveway or parking aisle): a rectangle in the road's frame from the road
//!   back to `REAR`..`REAR + REAR_MORE` behind the house and its outbuildings, `SIDE`
//!   beside them, shrunk where it meets fields, meadows, scrub, forest, water, paved
//!   land, other roads and paths, mapped barriers and buildings that are no plot's
//!   (`shrink`).
//! - Then cut with every plot it overlaps along one line both share (`cut`): halfway
//!   between the two houses (with their outbuildings), along the frame's axis where the
//!   two frames are near parallel (so neighbours along a road get their side border
//!   halfway, back-to-back plots their rear border), else along the line between them.
//!   A cut that can't pass between the two houses isn't made (but for houses wall to
//!   wall, `TOUCHING`): no plot cuts a house.
//! - A corner house (a road for cars beside it) gets only `CORNER_REAR` behind it; a
//!   house farther than `DEEPEST` from its road a rectangle `FAR` round it, no drive.
//! - Outbuildings: an untold building under `OUTBUILDING_AREA`, a garage, shed or barn,
//!   within `OUTBUILDING_REACH` of a house, belongs to the nearest one's plot and has
//!   none of its own. Plain buildings (shops, schools, industry), churches and barns
//!   have no plot; a house over `BIG_HOUSE` (a block of flats) has one, but no drive.
//! - Farms (a tagged farm building within `FARM_REACH`, `FARM_BARNS` m² of the survey's
//!   barns, or a farmyard the photo shows, `farmyards`) have a plot for the cuts, but no borders and no drive: their gravel
//!   yard (`gardens.rs`) is their drive.
//!
//! The aerial photo (`Map::ground`: `surfaces::Seen::class`, read before the plots)
//! decides where it shows the ground (user's decisions); where it doesn't (hidden under
//! roofs and crowns, in shadow, no photo outside Bavaria) the rules do. Hard ground is
//! paved or gravel (`hard`): soil isn't told from a lawn dried up in summer.
//! - **Farmyards** (`farmyards`): hard ground grown on a 1 m lattice from beside every
//!   building, a yard of `FARMYARD` m² against `FARMYARD_BUILDINGS` buildings, one of them
//!   a barn or hall (`BARN`), its rim `FARMYARD_ENCLOSED` against buildings (a row of
//!   paved fronts and drives isn't one); in a mapped farmyard (`Map::farmyard`) from
//!   `MAPPED_FARMYARD` m² against `MAPPED_FARMYARD_BUILDINGS`. The plots of its buildings
//!   are farms.
//! - **Borders follow the ground** (`follow_ground`, side and rear borders between plots
//!   and towards open land, after they're one per shared edge): per piece of about
//!   `PIECE` the ground either side; the same hard ground both sides: the piece goes (one
//!   yard); lawn one side, hard the other, their edge near (`MOVE_MOST`) and straight
//!   along `MOVED_PIECES` pieces at least: the border moves onto it (a little crooked,
//!   bending back over `RAMP`); else it stays. Moved points keep the borders' room.
//! - **Drives** where the photo shows a hard strip from the road's edge into the plot
//!   (`seen_drive`), after a garage facing the road and before the rules.
//!
//! Borders (sides, rear; the front is the front garden's, `gardens.rs`): one per shared
//! edge, its kind per pair of plots by hash: a tall hedge, a low hedge, a mesh fence or
//! a wooden panel fence (user's decision: a mix); towards fields a hedge or a wire
//! fence; along a side road the front's kind. In front of the house no higher than
//! `FRONT_HIGHEST`. Points near a road (`OFF_ROAD` off its edge, `OFF_EDGE` off a
//! sidewalk's), a curbed corner, a building, a mapped barrier (they win), a drive or
//! water are left out; what's left shorter than `SHORTEST` too.
//!
//! Where the parcel map is traced (`Map::yards`, `yards.rs`) a plot is the house's own
//! parcel instead (`Plot::yard`): its ring only says how far round the house it's looked at,
//! only plots on one parcel are cut apart, with no border between; outbuildings and barns
//! are those on it, however far; the borders are the property lines (`yards::borders`).
//!
//! Drives: a paved strip (pavers or concrete) from the road's edge to the plot's garage
//! (a mapped one, or a small untagged building next to the house, its side facing the
//! road: it becomes a garage), else to beside the house where there's `BESIDE_ROOM`,
//! else in front of it where the front garden is `FRONT_DRIVE` deep; else none. A plot a
//! mapped driveway reaches into keeps that one. Drives are no roads: their own ground in
//! the game, no traffic.
//!
//! Everything is hashed from the houses' ids, so every bake makes the same plots.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use crate::Point;
use crate::fences::{Fence, FenceKind};
use crate::format::{class, looks, village};
use crate::gardens::{House, Index, add, dot, fit, roll, scale, to_segment};
use crate::roads::{Road, RoadKind};
use crate::yards::Yards;

/// A plot's sides reach this far beside the house and its outbuildings at most (m)...
const SIDE: f64 = 10.0;
/// ...and its rear this far behind them, plus up to `REAR_MORE` by hash (m).
const REAR: f64 = 10.0;
const REAR_MORE: f64 = 10.0;
/// A corner house's plot reaches this far behind it (m).
const CORNER_REAR: f64 = 6.0;
/// A house farther than this from its road's edge (m) has a rectangle `FAR` round it.
pub const DEEPEST: f64 = 15.0;
const FAR: f64 = 4.0;
/// The road a plot faces is within this of the house's middle (m).
const FRONT_REACH: f64 = 40.0;
/// An untagged building this small (m²) is an outbuilding...
const OUTBUILDING_AREA: f64 = 45.0;
/// ...that belongs to the nearest house within this (m, between their outlines' points).
const OUTBUILDING_REACH: f64 = 12.0;
/// A house this big (m²) has a plot but no drive.
const BIG_HOUSE: f64 = 300.0;
/// A farm building this near makes the plot a farm (m).
pub const FARM_REACH: f64 = 25.0;
/// Barns and halls the survey tells of (`houses::OUTLYING`) go to the nearest house's plot
/// within `OUTBUILDING_REACH`, and count to it out to this far (m); this much of them (m²)
/// makes it a farm: a barn behind a home is just that.
const BARN_REACH: f64 = 25.0;
pub const FARM_BARNS: f64 = 200.0;
/// A border stands this far off a road's edge (m): the AI drivers' racing lines keep
/// `KEEP_OFF` (1.8 m) from obstacles, and fences nearer took the room to pass...
pub const OFF_ROAD: f64 = 1.8;
/// ...and this far off a sidewalk's edge.
pub const OFF_EDGE: f64 = 0.5;
/// Room kept from houses, driveways and paths (m).
pub const ROOM: f64 = 0.6;
/// Room kept from a junction's curbed corner (m): racing lines cut across them.
pub const CORNER_ROOM: f64 = 2.5;
/// No generated border this near a mapped barrier (m).
const MAPPED_REACH: f64 = 1.5;
/// Border points this far apart (m).
pub const STEP: f64 = 0.5;
/// A border shorter than this is left out (m).
const SHORTEST: f64 = 4.0;
/// Two houses this far into each other along the line between them at most (m: houses
/// mapped wall to wall, overlapping a little) are still cut apart along it.
const TOUCHING: f64 = -0.5;
/// Two borders running alongside each other nearer than this are one (m, at most 4 m:
/// `one_border`'s cells).
const SAME_BORDER: f64 = 2.8;
/// The same for two of the same kind and height (a plot's front fence and its border
/// along the same street, which follows the plot's edge farther off the road).
const SAME_STYLE: f64 = 3.9;
/// A border crossing one made before it nearer than this (m) gives way there.
const CROSSING: f64 = 1.0;
/// Two borders run alongside each other where their ways' cosine is over this.
const ALONGSIDE: f64 = 0.94;
/// A border's end this near another border, a barrier, a building, a drive or a road
/// (beyond `OFF_ROAD`) meets it (m).
const ATTACHED: f64 = 2.0;
/// The share of old homes whose front garden has a low wall with a fence on it.
const LOW_WALLS: f64 = 0.6;
/// Side borders in front of the house are this high at most (m).
pub const FRONT_HIGHEST: f64 = 1.2;
/// A drive's width (m), the room it keeps off the house's wall and off the plot's side
/// (a parked car on it keeps the parked cars' gap off a hedge there: `traffic/parked.rs`),
/// and so the room beside the house it needs (m).
pub const DRIVE_WIDTH: f64 = 2.8;
const DRIVE_OFF_WALL: f64 = 0.3;
const DRIVE_OFF_SIDE: f64 = 0.6;
const BESIDE_ROOM: f64 = DRIVE_OFF_WALL + DRIVE_WIDTH + DRIVE_OFF_SIDE;
/// A drive beside the house reaches this far past its front at most (m), and at least
/// `BESIDE_LEAST`.
const BESIDE_REACH: f64 = 7.0;
const BESIDE_LEAST: f64 = 1.0;
/// A drive in front of the house needs a front garden this deep (m), and stops this far
/// off the wall.
const FRONT_DRIVE: f64 = 7.5;
const FRONT_DRIVE_OFF: f64 = 0.6;
/// A garage: an untagged building at most this big (m²) and long (m) and at least this
/// wide (m).
const GARAGE_AREA: f64 = 40.0;
const GARAGE_LONGEST: f64 = 9.0;
const GARAGE_NARROWEST: f64 = 2.6;
/// The gate before the door is this wide (m), the path from it to the door this wide
/// (m).
pub const GATE: f64 = 1.2;
const PATH: f64 = 1.1;
/// A front garden this deep at least (m, wall to road edge) has a gate and a path.
pub const SHALLOWEST: f64 = 1.5;
/// Side and rear borders follow the photo (`follow_ground`) in pieces about this long
/// (m), reading the ground across them out to `SIDE_READ` either side (m) every `STEP`.
const PIECE: f64 = 3.0;
const SIDE_READ: f64 = 3.0;
/// A side of a piece is told where this share of its samples is seen, and shows what
/// this share of those does.
const SEEN_LEAST: f64 = 0.5;
const SAME_SHARE: f64 = 0.7;
/// A border moves onto the edge between lawn and hard ground (`hard`: pavers, asphalt,
/// gravel) where that edge is this near at most (m), found on `ROWS_FOUND` of the rows
/// across it (each row's lawn and hard ground split by it on `ROW_FITS` of its samples
/// seen) and `PARALLEL` (m) off a straight line along the stretch moved at most on
/// `ON_LINE` of them.
const MOVE_MOST: f64 = 2.5;
const ROWS_FOUND: f64 = 0.6;
const ROW_FITS: f64 = 0.8;
const PARALLEL: f64 = 0.6;
const ON_LINE: f64 = 0.8;
/// From a moved stretch the border bends back to its line over this far (m).
const RAMP: f64 = 1.5;
/// A stretch moved is this many pieces at least, its line turned off the border's by this
/// slope at most (m per m).
const MOVED_PIECES: usize = 2;
const MOVED_SLOPE: f64 = 0.15;
/// A drive the photo shows (`seen_drive`) is this long at least (m), read this far in at
/// most (m).
const SEEN_DRIVE: f64 = 4.0;
const SEEN_DRIVE_LONGEST: f64 = 25.0;
/// A farmyard (`farmyards`): this much hard ground at least and at most (m²), touching
/// this many buildings at least; it keeps this far off a road's edge (m), crosses this
/// many unseen cells in a row at most, and is looked at this far (cells, m²) at most.
const FARMYARD: f64 = 300.0;
const FARMYARD_MOST: f64 = 4000.0;
const FARMYARD_BUILDINGS: usize = 3;
/// A farmyard's rim lies against buildings this much at least (a share; a row of drives
/// and paved fronts runs along lawns and roads).
const FARMYARD_ENCLOSED: f64 = 0.2;
/// A barn or a hall this big (m²) at least stands by a farmyard not mapped as one; in
/// one mapped (`Map::farmyard`) this much hard ground (m²) touching this many buildings
/// is one.
const BARN: f64 = 200.0;
const MAPPED_FARMYARD: f64 = 150.0;
const MAPPED_FARMYARD_BUILDINGS: usize = 2;
const YARD_OFF_ROAD: f64 = 1.5;
const YARD_UNSEEN: usize = 3;
const YARD_CELLS: usize = 8000;
/// A drive's side, a path's middle and a gate keep this far off what the map has standing
/// there (m), which reaches this far itself at most: as much as `wayside::Placer` asks.
const OFF_STANDING: f64 = 0.8;
const PATH_OFF_STANDING: f64 = 1.6;
const STANDS_MOST: f64 = 4.0;
/// On a traced parcel a plot reaches this far beside its buildings and behind them at most
/// (m).
const PARCEL_SIDE: f64 = 40.0;
const PARCEL_REAR: f64 = 60.0;
/// ...and its drive runs on over a paved yard this far from the road's edge at most (m).
const YARD_REACH: f64 = 12.0;

/// A plot's frame: on its road's centreline at the foot of the house's middle, along
/// the road, and from the road towards the house. `s` is along, `d` inward.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub origin: Point,
    pub along: Point,
    pub inward: Point,
}

impl Frame {
    pub fn at(&self, s: f64, d: f64) -> Point {
        add(
            add(self.origin, scale(self.along, s)),
            scale(self.inward, d),
        )
    }

    pub fn local(&self, p: Point) -> (f64, f64) {
        let v = (p.0 - self.origin.0, p.1 - self.origin.1);
        (dot(v, self.along), dot(v, self.inward))
    }

    /// The span of `points` in the frame: (s low, s high, d low, d high).
    pub fn span<'a>(&self, points: impl Iterator<Item = &'a Point>) -> Span {
        points.fold(
            Span(f64::MAX, f64::MIN, f64::MAX, f64::MIN),
            |Span(s0, s1, d0, d1), &p| {
                let (s, d) = self.local(p);
                Span(s0.min(s), s1.max(s), d0.min(d), d1.max(d))
            },
        )
    }
}

/// Extents in a frame: s low, s high, d low (the front), d high (the rear).
#[derive(Clone, Copy, Debug)]
pub struct Span(pub f64, pub f64, pub f64, pub f64);

/// What lies beyond an edge of a plot (its border's kind follows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// The road it faces: the front garden's fence (`gardens.rs`).
    Front,
    /// Open land, or a building that is no plot's.
    Open,
    /// A field, meadow, scrub, forest or water.
    Field,
    /// Another road or path.
    Road,
    /// A mapped barrier: no border of ours.
    Barrier,
    /// The plot of another house (by its place in `Plots::plots`).
    Cut(usize),
}

pub struct Plot {
    /// The house, by its place in the houses.
    pub house: usize,
    pub frame: Frame,
    /// The road it faces.
    pub road: usize,
    /// Its outline (convex), each corner with the edge from it to the next.
    pub ring: Vec<(Point, Edge)>,
    /// The house's extents in the frame.
    pub house_span: Span,
    pub outbuildings: Vec<usize>,
    pub farm: bool,
    /// Far from its road: no front garden, no drive.
    pub far: bool,
    pub big: bool,
    /// The gate in its front fence before the door (along its road, `s`), if any.
    pub gate: Option<f64>,
    /// Its parcel where the parcel map is traced.
    pub yard: Option<(Arc<Yards>, u32)>,
}

impl Plot {
    pub fn yard_id(&self) -> Option<u32> {
        self.yard.as_ref().map(|y| y.1)
    }

    /// Whether `p` is inside by `margin` at least (negative: outside by at most that): in
    /// its ring, and on its parcel where that's known.
    pub fn holds(&self, p: Point, margin: f64) -> bool {
        let Some((yards, yard)) = &self.yard else {
            return self.in_ring(p, margin);
        };
        let on = |p: Point| yards.at(p) == Some(*yard);
        let round = |d: f64| {
            let s = d * std::f64::consts::FRAC_1_SQRT_2;
            [
                (d, 0.0),
                (-d, 0.0),
                (0.0, d),
                (0.0, -d),
                (s, s),
                (s, -s),
                (-s, s),
                (-s, -s),
            ]
            .map(|o| add(p, o))
        };
        self.in_ring(p, margin)
            && if margin <= 0.0 {
                on(p) || (margin < 0.0 && round(-margin).into_iter().any(on))
            } else {
                on(p) && round(margin).into_iter().all(on)
            }
    }

    /// Whether a drive of its may lie at `p`: inside, or on the street before it.
    pub fn reached(&self, p: Point) -> bool {
        self.holds(p, 0.0)
            || (self.yard.as_ref())
                .is_some_and(|(yards, _)| yards.street(p) && self.in_ring(p, 0.0))
    }

    #[cfg(test)]
    pub fn points(&self) -> Vec<Point> {
        self.ring.iter().map(|&(p, _)| p).collect()
    }

    /// Whether `p` is inside its ring by `margin` at least.
    pub fn in_ring(&self, p: Point, margin: f64) -> bool {
        let n = self.ring.len();
        // Convex: inside every edge's half-plane (either way round).
        let area: f64 = (0..n)
            .map(|i| {
                let (a, b) = (self.ring[i].0, self.ring[(i + 1) % n].0);
                a.0 * b.1 - b.0 * a.1
            })
            .sum();
        let sign = area.signum();
        (0..n).all(|i| {
            let (a, b) = (self.ring[i].0, self.ring[(i + 1) % n].0);
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            if len < 1e-9 {
                return true;
            }
            let cross = ((b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)) / len;
            cross * sign >= margin
        })
    }
}

/// What a drive is paved with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    Pavers = 0,
    Concrete = 1,
    /// The footpath from the gate to the door (slabs).
    Path = 2,
    /// Over a paved yard: no paving of its own (`yards::over_paving`).
    Yard = 3,
}

/// A paved drive (or the path to a door): from its mouth at the road (or the gate) to
/// its end, this wide.
#[derive(Clone, Copy, Debug)]
pub struct Drive {
    pub house: usize,
    pub kind: DriveKind,
    pub mouth: Point,
    pub end: Point,
    pub width: f64,
}

impl Drive {
    /// Its outline: four corners.
    pub fn corners(&self) -> Vec<Point> {
        let (dx, dz) = (self.end.0 - self.mouth.0, self.end.1 - self.mouth.1);
        let len = dx.hypot(dz).max(1e-9);
        let side = (-dz / len * self.width / 2.0, dx / len * self.width / 2.0);
        vec![
            add(self.mouth, side),
            add(self.end, side),
            add(self.end, scale(side, -1.0)),
            add(self.mouth, scale(side, -1.0)),
        ]
    }

    pub fn length(&self) -> f64 {
        (self.end.0 - self.mouth.0).hypot(self.end.1 - self.mouth.1)
    }

    /// How far `p` is outside the drive's rectangle (0 inside).
    pub fn distance(&self, p: Point) -> f64 {
        let (dx, dz) = (self.end.0 - self.mouth.0, self.end.1 - self.mouth.1);
        let len = dx.hypot(dz).max(1e-9);
        let (ax, az) = (dx / len, dz / len);
        let v = (p.0 - self.mouth.0, p.1 - self.mouth.1);
        let along = v.0 * ax + v.1 * az;
        let across = (v.1 * ax - v.0 * az).abs();
        let a = (-along).max(along - len).max(0.0);
        let c = (across - self.width / 2.0).max(0.0);
        a.hypot(c)
    }
}

pub struct Plots {
    pub plots: Vec<Plot>,
    /// The side and rear borders.
    pub fences: Vec<Fence>,
    /// The fences on the traced parcels' property lines, each with whether it's a side or
    /// rear border (else a front's, or a wall of the survey's).
    pub lines: Vec<(Fence, bool)>,
    /// What the photo did to them.
    pub followed: Followed,
    pub drives: Vec<Drive>,
    /// The paths from the gates to the doors, and the gates (where each path meets the
    /// front fence).
    pub paths: Vec<Drive>,
    pub gates: Vec<Point>,
    /// Houses (small untagged buildings) a drive leads to: garages from now on.
    pub garages: Vec<usize>,
    /// Farmyards the photo shows (`farmyards`), and the plots they made farms.
    pub farmyards: usize,
    pub yard_farms: usize,
    /// The farmyards' cells (1 m, for the pictures).
    pub yard_cells: Vec<Point>,
    /// Drives where the photo shows them (`seen_drive`).
    pub photo_drives: usize,
    /// Plots a mapped driveway serves.
    pub mapped_drives: usize,
}

/// The map round the plots: roads, curbed corners, buildings, mapped barriers and the
/// land use, with indices to find what's near.
pub struct Map<'a> {
    pub houses: &'a [House<'a>],
    pub roads: &'a [Road],
    /// Per road, whether it's a mapped driveway.
    pub driveways: &'a [bool],
    pub corners: &'a [Vec<Point>],
    pub barriers: &'a [Fence],
    /// The land use class at a point.
    pub land: &'a dyn Fn(Point) -> u8,
    /// The class (`format::village`) the aerial photo shows at a point, if it shows one.
    pub ground: &'a dyn Fn(Point) -> Option<u8>,
    /// Whether a point is in a mapped farmyard (`landuse=farmyard`).
    pub farmyard: &'a dyn Fn(Point) -> bool,
    /// Whether a point is on a bank (`yards::bank`).
    pub banks: &'a dyn Fn(Point) -> bool,
    /// The parcels, where they're traced.
    pub yards: Option<Arc<Yards>>,
    /// What the map has standing there (crosses, fountains, benches ...; its middle and how
    /// far it reaches): the drives and paths by rule keep off it, not it off them.
    standing: Vec<(Point, f64)>,
    road_index: Index,
    water_index: Index,
    corner_index: Index,
    house_index: Index,
    barrier_index: Index,
}

impl<'a> Map<'a> {
    pub fn new(
        houses: &'a [House<'a>],
        roads: &'a [Road],
        driveways: &'a [bool],
        corners: &'a [Vec<Point>],
        barriers: &'a [Fence],
        land: &'a dyn Fn(Point) -> u8,
    ) -> Self {
        Self {
            road_index: Index::new(
                (roads.iter().enumerate())
                    .filter(|(_, r)| r.kind != RoadKind::Water && !r.bridge)
                    .map(|(k, r)| (k, r.points.as_slice(), false)),
            ),
            water_index: Index::new(
                (roads.iter().enumerate())
                    .filter(|(_, r)| r.kind == RoadKind::Water && !r.bridge)
                    .map(|(k, r)| (k, r.points.as_slice(), false)),
            ),
            corner_index: Index::new(
                (corners.iter().enumerate()).map(|(k, c)| (k, c.as_slice(), true)),
            ),
            house_index: Index::new(houses.iter().enumerate().map(|(k, h)| (k, h.outline, true))),
            barrier_index: Index::new(
                (barriers.iter().enumerate()).map(|(k, f)| (k, f.points.as_slice(), false)),
            ),
            houses,
            roads,
            driveways,
            corners,
            barriers,
            land,
            ground: &|_| None,
            farmyard: &|_| false,
            banks: &|_| false,
            yards: None,
            standing: Vec::new(),
        }
    }

    /// The map, with the things mapped by the way and in the villages (`places::standing`).
    pub fn with_standing(self, standing: Vec<(Point, f64)>) -> Self {
        Self { standing, ..self }
    }

    /// Whether something mapped stands within `room` of `p`.
    pub fn stands(&self, p: Point, room: f64) -> bool {
        // (By z: the list is sorted, `places::standing`.)
        let from = (self.standing).partition_point(|(q, _)| q.1 < p.1 - room - STANDS_MOST);
        (self.standing[from..].iter())
            .take_while(|(q, _)| q.1 <= p.1 + room + STANDS_MOST)
            .any(|&(q, reach)| (q.0 - p.0).hypot(q.1 - p.1) < reach + room)
    }

    /// The map, with what the aerial photo shows (`surfaces::Seen::class`).
    pub fn with_ground(self, ground: &'a dyn Fn(Point) -> Option<u8>) -> Self {
        Self { ground, ..self }
    }

    /// The map, with the mapped farmyards.
    pub fn with_farmyards(self, farmyard: &'a dyn Fn(Point) -> bool) -> Self {
        Self { farmyard, ..self }
    }

    /// The map, with the banks of its relief.
    pub fn with_banks(self, banks: &'a dyn Fn(Point) -> bool) -> Self {
        Self { banks, ..self }
    }

    /// The map, with the traced parcels.
    pub fn with_yards(self, yards: Option<Arc<Yards>>) -> Self {
        Self { yards, ..self }
    }

    /// The road (index) covering `p` or within `room` of it, but `except`.
    pub fn road_at(&self, p: Point, room: f64, except: usize) -> Option<usize> {
        self.road_index.near(p).iter().find_map(|&(r, i)| {
            let road = &self.roads[r];
            let half = road.widths[i].max(road.widths[i + 1]) / 2.0;
            let near = to_segment(p, road.points[i], road.points[i + 1]) < half + room;
            (r != except && near).then_some(r)
        })
    }

    /// The road (index) covering `p` or within the room `room` gives it (by the road).
    pub fn road_within(&self, p: Point, room: impl Fn(&Road) -> f64) -> Option<usize> {
        self.road_index.near(p).iter().find_map(|&(r, i)| {
            let road = &self.roads[r];
            let half = road.widths[i].max(road.widths[i + 1]) / 2.0;
            (to_segment(p, road.points[i], road.points[i + 1]) < half + room(road)).then_some(r)
        })
    }

    /// Whether `p` is within `room` of a waterway's bed (its reach, as the game's
    /// `road_clearance` has it).
    pub fn near_water(&self, p: Point, room: f64) -> bool {
        self.water_index.near(p).iter().any(|&(r, i)| {
            let road = &self.roads[r];
            let width = road.widths[i].max(road.widths[i + 1]);
            to_segment(p, road.points[i], road.points[i + 1]) < crate::water::reach(width) + room
        })
    }

    /// Whether a street (a road for cars of class primary to living street, not a
    /// sidewalk, path or waterway) other than `except` and those it runs on into (the same
    /// street's next way) is within `room` of `p`'s edge: a junction.
    pub fn junction_near(&self, p: Point, room: f64, except: usize) -> bool {
        let runs_on = |a: usize, b: usize| {
            self.roads[a]
                .runs_into
                .iter()
                .flatten()
                .any(|&(o, _)| o == b)
        };
        self.road_index.near(p).iter().any(|&(r, i)| {
            let road = &self.roads[r];
            let half = road.widths[i].max(road.widths[i + 1]) / 2.0;
            r != except
                && !road.path
                && !road.raised
                && (2..=7).contains(&road.facts.class)
                && !runs_on(r, except)
                && !runs_on(except, r)
                && to_segment(p, road.points[i], road.points[i + 1]) < half + room
        })
    }

    /// How far a border stands off the edge of road `r` (a sidewalk or a road).
    pub fn off(&self, r: usize) -> f64 {
        if self.roads[r].raised {
            OFF_EDGE
        } else {
            OFF_ROAD
        }
    }

    /// Whether a border at `p` this thick is too near a road.
    pub fn near_road(&self, p: Point, thickness: f64) -> bool {
        self.road_index.near(p).iter().any(|&(r, i)| {
            let road = &self.roads[r];
            let half = road.widths[i].max(road.widths[i + 1]) / 2.0;
            to_segment(p, road.points[i], road.points[i + 1]) < half + self.off(r) + thickness / 2.0
        })
    }

    /// Whether `p` is on a curbed corner or within `room` of one.
    pub fn on_corner(&self, p: Point, room: f64) -> bool {
        self.corner_index.near(p).iter().any(|&(c, i)| {
            let o = &self.corners[c];
            crate::terrain::inside(o, p) || to_segment(p, o[i], o[(i + 1) % o.len()]) < room
        })
    }

    /// The building `p` is in or within `room` of, but those `except` says.
    pub fn house_at(&self, p: Point, room: f64, except: impl Fn(usize) -> bool) -> Option<usize> {
        self.house_index.near(p).iter().find_map(|&(h, i)| {
            if except(h) {
                return None;
            }
            let o = self.houses[h].outline;
            (crate::terrain::inside(o, p) || to_segment(p, o[i], o[(i + 1) % o.len()]) < room)
                .then_some(h)
        })
    }

    /// The buildings with an outline segment near `p` (within the index's 8 m).
    pub fn houses_near(&self, p: Point) -> BTreeSet<usize> {
        self.house_index.near(p).iter().map(|&(h, _)| h).collect()
    }

    /// Whether a mapped barrier is within `reach` of `p`.
    pub fn mapped(&self, p: Point, reach: f64) -> bool {
        self.barrier_index.near(p).iter().any(|&(f, i)| {
            let points = &self.barriers[f].points;
            to_segment(p, points[i], points[i + 1]) < reach
        })
    }

    /// From (s, `from`) in `frame` towards the road (falling d), the first road or
    /// sidewalk within `reach`: its edge's d and the road.
    pub fn edge(&self, frame: &Frame, s: f64, from: f64, reach: f64) -> Option<(f64, usize)> {
        let mut d = from;
        while d >= from - reach {
            if let Some(r) = self.road_at(frame.at(s, d), 0.0, usize::MAX) {
                return Some((d, r));
            }
            d -= 0.25;
        }
        None
    }
}

fn area(outline: &[Point]) -> f64 {
    let n = outline.len();
    ((0..n)
        .map(|i| {
            let (a, b) = (outline[i], outline[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f64>()
        / 2.0)
        .abs()
}

/// The middle of an outline's points.
fn middle(outline: &[Point]) -> Point {
    let n = outline.len().max(1) as f64;
    let (x, z) = outline
        .iter()
        .fold((0.0, 0.0), |s, p| (s.0 + p.0, s.1 + p.1));
    (x / n, z / n)
}

/// The front garden's border along the road for a house: kind and height (`gardens.rs`
/// draws it; a corner plot's side along its side road is the same).
pub fn front_style(id: u64, age: u8) -> (FenceKind, f64) {
    if matches!(age, looks::OLD | looks::TIMBERED) && roll(id, 9) < LOW_WALLS {
        return (FenceKind::LowWall, 1.05 + 0.15 * roll(id, 2));
    }
    let kind_roll = roll(id, 1);
    if kind_roll < 0.3 {
        (FenceKind::Hedge, 1.0 + 0.4 * roll(id, 2))
    } else if kind_roll < 0.6 {
        (FenceKind::Rails, 0.9)
    } else if kind_roll < 0.8 {
        (FenceKind::Metal, 1.0)
    } else {
        (FenceKind::Wall, 0.6 + 0.3 * roll(id, 2))
    }
}

/// How thick the game draws a kind (`fences.rs`).
pub fn thickness(kind: FenceKind) -> f64 {
    match kind {
        FenceKind::Hedge => 0.9,
        FenceKind::Wall | FenceKind::LowWall => 0.3,
        FenceKind::YardWall => 0.35,
        FenceKind::Post => 0.5,
        _ => 0.12,
    }
}

/// A side or rear border's kind and height, from a hash: a tall hedge, a low hedge, a
/// mesh fence or a wooden panel fence.
pub fn border_style(hash: u64) -> (FenceKind, f64) {
    let r = roll(hash, 5);
    if r < 0.3 {
        (FenceKind::Hedge, 1.7 + 0.3 * roll(hash, 6))
    } else if r < 0.55 {
        (FenceKind::Hedge, 0.9 + 0.3 * roll(hash, 6))
    } else if r < 0.8 {
        (FenceKind::Metal, 1.2)
    } else {
        (FenceKind::Panel, 1.8)
    }
}

/// A rear border towards fields: a hedge or a wire fence.
pub fn field_style(hash: u64) -> (FenceKind, f64) {
    if roll(hash, 7) < 0.5 {
        (FenceKind::Hedge, 1.4 + 0.5 * roll(hash, 8))
    } else {
        (FenceKind::Metal, 1.1)
    }
}

/// What `farmyards` found: the buildings round each yard, and the yards' areas (m²).
pub struct Farmyards {
    pub buildings: BTreeSet<usize>,
    pub yards: Vec<f64>,
    /// Their cells' middles (for the pictures).
    pub cells: Vec<Point>,
}

/// The farmyards the photo shows: hard ground (`hard`) on a 1 m lattice, grown from
/// beside every building over hard cells (and unseen ones, `YARD_UNSEEN` in a row at
/// most: the ground under a roof's lean), not onto roads (`YARD_OFF_ROAD`), lawn,
/// buildings or other land than the village's; a yard `FARMYARD` m² hard at least (and
/// `FARMYARD_MOST` at most: a works' yard) touching `FARMYARD_BUILDINGS` buildings is a
/// farmyard.
pub fn farmyards(map: &Map) -> Farmyards {
    let mut out = Farmyards {
        buildings: BTreeSet::new(),
        yards: Vec::new(),
        cells: Vec::new(),
    };
    let mut visited: std::collections::HashSet<(i64, i64)> = std::collections::HashSet::new();
    let at = |c: (i64, i64)| (c.0 as f64 + 0.5, c.1 as f64 + 0.5);
    // What a cell is: a building's (which), hard, unseen, or closed.
    enum Cell {
        Building(usize),
        Hard,
        Unseen,
        Closed,
    }
    let cell = |c: (i64, i64)| {
        let p = at(c);
        if let Some(b) = map.house_at(p, 0.0, |_| false) {
            return Cell::Building(b);
        }
        if !matches!((map.land)(p), class::RESIDENTIAL | 0)
            || map.road_at(p, YARD_OFF_ROAD, usize::MAX).is_some()
        {
            return Cell::Closed;
        }
        match (map.ground)(p) {
            Some(c) if hard(c) => Cell::Hard,
            Some(_) => Cell::Closed,
            None => Cell::Unseen,
        }
    };
    for (h, house) in map.houses.iter().enumerate() {
        let (lo, hi) = house.outline.iter().fold(
            ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
            |(lo, hi), p| {
                (
                    (lo.0.min(p.0), lo.1.min(p.1)),
                    (hi.0.max(p.0), hi.1.max(p.1)),
                )
            },
        );
        let o = house.outline;
        for j in (lo.1 - 1.5).floor() as i64..=(hi.1 + 1.5).floor() as i64 {
            for i in (lo.0 - 1.5).floor() as i64..=(hi.0 + 1.5).floor() as i64 {
                let start = (i, j);
                let p = at(start);
                let beside = (0..o.len()).any(|k| to_segment(p, o[k], o[(k + 1) % o.len()]) < 1.5);
                if !beside || visited.contains(&start) || !matches!(cell(start), Cell::Hard) {
                    continue;
                }
                // The yard from here.
                let mut touched = BTreeSet::from([h]);
                let (mut hard_cells, mut cells) = (0usize, 0usize);
                // (The yard's rim: against buildings, and against the rest.)
                let (mut walls, mut rim) = (0usize, 0usize);
                let mut yard: Vec<(i64, i64)> = Vec::new();
                let mut queue = VecDeque::from([(start, 0usize)]);
                visited.insert(start);
                while let Some((c, unseen)) = queue.pop_front() {
                    hard_cells += usize::from(unseen == 0);
                    yard.push(c);
                    cells += 1;
                    if cells > YARD_CELLS {
                        break;
                    }
                    for n in [
                        (c.0 + 1, c.1),
                        (c.0 - 1, c.1),
                        (c.0, c.1 + 1),
                        (c.0, c.1 - 1),
                    ] {
                        if visited.contains(&n) {
                            continue;
                        }
                        let next = match cell(n) {
                            Cell::Building(b) => {
                                touched.insert(b);
                                walls += 1;
                                continue;
                            }
                            Cell::Hard => 0,
                            Cell::Unseen if unseen < YARD_UNSEEN => unseen + 1,
                            _ => {
                                rim += 1;
                                continue;
                            }
                        };
                        visited.insert(n);
                        queue.push_back((n, next));
                    }
                }
                let area = hard_cells as f64;
                // In a mapped farmyard more readily; elsewhere a big yard against a barn
                // or a hall.
                let mapped =
                    2 * yard.iter().filter(|&&c| (map.farmyard)(at(c))).count() >= yard.len();
                let enclosed = walls as f64 / (walls + rim).max(1) as f64;
                let barn = (touched.iter()).any(|&b| self::area(map.houses[b].outline) >= BARN);
                let farmyard = if mapped {
                    area >= MAPPED_FARMYARD && touched.len() >= MAPPED_FARMYARD_BUILDINGS
                } else {
                    area >= FARMYARD
                        && touched.len() >= FARMYARD_BUILDINGS
                        && enclosed >= FARMYARD_ENCLOSED
                        && barn
                };
                if farmyard && area <= FARMYARD_MOST && cells <= YARD_CELLS {
                    out.buildings.extend(touched);
                    out.yards.push(area);
                    out.cells.extend(yard.iter().map(|&c| at(c)));
                }
            }
        }
    }
    out
}

/// Whether a building is a home that may have a plot.
fn is_home(house: &House) -> bool {
    house.kind == 0 && house.may && area(house.outline) >= OUTBUILDING_AREA
}

/// The yards of the traced `parcels` round `map`'s homes.
pub fn yards(map: &Map, parcels: crate::parcels::Parcels) -> Yards {
    let homes = (map.houses.iter())
        .filter(|h| is_home(h))
        .filter_map(|h| {
            crate::yards::most(h.outline, |p| {
                (parcels.at(p)).filter(|&k| !parcels.street[k as usize])
            })
        })
        .collect();
    Yards::new(parcels, &homes, &|p| {
        matches!((map.land)(p), 0 | class::RESIDENTIAL)
    })
}

/// The plots of `map`'s houses.
pub fn plots(map: &Map) -> Plots {
    let houses = map.houses;
    let roads = map.roads;
    let areas: Vec<f64> = houses.iter().map(|h| area(h.outline)).collect();
    let centres: Vec<Point> = houses.iter().map(|h| middle(h.outline)).collect();
    let yard_of: Vec<Option<u32>> = (houses.iter())
        .map(|h| map.yards.as_ref()?.under(h.outline))
        .collect();
    let farm_near = |c: Point, yard: Option<u32>| -> bool {
        map.houses_near(c).into_iter().any(|h| {
            crate::houses::farm(houses[h].kind) && yard_of[h] == yard && {
                let (hc, ..) = fit(houses[h].outline);
                (hc.0 - c.0).hypot(hc.1 - c.1) < FARM_REACH
            }
        })
    };
    // Houses that may have a plot, and the roads they face.
    let may = |h: usize| is_home(&houses[h]);
    let street =
        |r: &Road, k: usize| r.drivable() && !r.path && !r.bridge && !r.aisle && !map.driveways[k];
    let street_index = Index::new(
        (roads.iter().enumerate())
            .filter(|&(k, r)| street(r, k))
            .map(|(k, r)| (k, r.points.as_slice(), false)),
    );
    // The nearest street to a point within `FRONT_REACH`: (road, segment, foot).
    let nearest_street = |c: Point| -> Option<(usize, usize, Point)> {
        let mut best: Option<(f64, usize, usize, Point)> = None;
        let span = (FRONT_REACH / 8.0).ceil() as i64;
        let mut seen = BTreeSet::new();
        for dx in -span..=span {
            for dz in -span..=span {
                let p = (c.0 + dx as f64 * 8.0, c.1 + dz as f64 * 8.0);
                for &(r, i) in street_index.near(p) {
                    if !seen.insert((r, i)) {
                        continue;
                    }
                    let (a, b) = (roads[r].points[i], roads[r].points[i + 1]);
                    let (vx, vz) = (b.0 - a.0, b.1 - a.1);
                    let len2 = (vx * vx + vz * vz).max(1e-12);
                    let t = (((c.0 - a.0) * vx + (c.1 - a.1) * vz) / len2).clamp(0.0, 1.0);
                    let foot = (a.0 + vx * t, a.1 + vz * t);
                    let d = (foot.0 - c.0).hypot(foot.1 - c.1);
                    if d <= FRONT_REACH && best.is_none_or(|(e, ..)| d < e) {
                        best = Some((d, r, i, foot));
                    }
                }
            }
        }
        best.map(|(_, r, i, foot)| (r, i, foot))
    };

    // The houses with plots and their frames.
    struct Seed {
        house: usize,
        frame: Frame,
        road: usize,
    }
    let mut seeds: Vec<Seed> = Vec::new();
    for h in (0..houses.len()).filter(|&h| may(h)) {
        let c = centres[h];
        let Some((r, i, foot)) = nearest_street(c) else {
            continue;
        };
        let (a, b) = (roads[r].points[i], roads[r].points[i + 1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
        let along = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        let mut inward = (-along.1, along.0);
        if dot(inward, (c.0 - foot.0, c.1 - foot.1)) < 0.0 {
            inward = scale(inward, -1.0);
        }
        seeds.push(Seed {
            house: h,
            frame: Frame {
                origin: foot,
                along,
                inward,
            },
            road: r,
        });
    }
    let seed_of: HashMap<usize, usize> = seeds
        .iter()
        .enumerate()
        .map(|(k, s)| (s.house, k))
        .collect();

    // Outbuildings: to the nearest house with a plot within reach.
    let mut outbuildings: Vec<Vec<usize>> = vec![Vec::new(); seeds.len()];
    let mut owner: HashMap<usize, usize> = HashMap::new();
    let mut barns = vec![0.0; seeds.len()];
    for o in 0..houses.len() {
        let barn = houses[o].kind == crate::houses::OUTLYING;
        let small = barn
            || matches!(houses[o].kind, 1 | 3)
            || (houses[o].kind == 0 && areas[o] < OUTBUILDING_AREA);
        if !small || seed_of.contains_key(&o) {
            continue;
        }
        let gap_to = |h: usize| {
            (houses[o].outline.iter())
                .flat_map(|&p| {
                    let o = houses[h].outline;
                    (0..o.len()).map(move |i| to_segment(p, o[i], o[(i + 1) % o.len()]))
                })
                .fold(f64::MAX, f64::min)
        };
        // On a traced parcel: to the nearest home on it, if there's one.
        if let Some(yard) = yard_of[o] {
            let best = (seeds.iter().enumerate())
                .filter(|(_, s)| yard_of[s.house] == Some(yard))
                .map(|(k, s)| (gap_to(s.house), k))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, k)) = best {
                if barn {
                    barns[k] += areas[o];
                }
                outbuildings[k].push(o);
                owner.insert(o, k);
            }
            continue;
        }
        let mut best: Option<(f64, usize)> = None;
        // (Houses are found by their outlines within 8 m of the points looked at.)
        let reach = if barn { BARN_REACH } else { OUTBUILDING_REACH };
        let span = if barn { 5 } else { 2 };
        for dx in -span..=span {
            for dz in -span..=span {
                let p = (
                    centres[o].0 + dx as f64 * 8.0,
                    centres[o].1 + dz as f64 * 8.0,
                );
                for h in map.houses_near(p) {
                    let Some(&k) = seed_of.get(&h) else { continue };
                    if yard_of[h].is_some() {
                        continue;
                    }
                    let gap = gap_to(h);
                    if gap <= reach && best.is_none_or(|(g, b)| (gap, k) < (g, b)) {
                        best = Some((gap, k));
                    }
                }
            }
        }
        if let Some((gap, k)) = best {
            if barn {
                barns[k] += areas[o];
            }
            if gap > OUTBUILDING_REACH {
                continue;
            }
            outbuildings[k].push(o);
            owner.insert(o, k);
        }
    }
    // Every building in a plot's unit (its house and outbuildings), by plot.
    let unit_of = |b: usize| -> Option<usize> { seed_of.get(&b).or(owner.get(&b)).copied() };

    // The farmyards the photo shows: their buildings' plots are farms.
    let yards = farmyards(map);
    let mut yard_farms = 0;
    let rims = map.yards.as_ref().map(|y| y.rims()).unwrap_or_default();
    // The rectangles, shrunk.
    let mut plots: Vec<Plot> = Vec::with_capacity(seeds.len());
    for (k, seed) in seeds.iter().enumerate() {
        let h = seed.house;
        let frame = seed.frame;
        let id = houses[h].id;
        let house_span = frame.span(houses[h].outline.iter());
        let unit_points: Vec<Point> = (std::iter::once(h).chain(outbuildings[k].iter().copied()))
            .flat_map(|b| houses[b].outline.iter().copied())
            .collect();
        let unit_span = frame.span(unit_points.iter());
        let Span(us0, us1, _, ud1) = unit_span;
        let edge = map.edge(
            &frame,
            (house_span.0 + house_span.1) / 2.0,
            house_span.2,
            60.0,
        );
        let depth = edge.map_or(f64::MAX, |(e, _)| house_span.2 - e);
        let far = depth > DEEPEST;
        let near_farm = farm_near(centres[h], yard_of[h]) || barns[k] >= FARM_BARNS;
        let farm = near_farm || yards.buildings.contains(&h);
        yard_farms += usize::from(farm && !near_farm);
        let big = areas[h] > BIG_HOUSE;
        let (mut sl, mut sr, mut dr) = if far {
            (us0 - FAR, us1 + FAR, ud1 + FAR)
        } else {
            (
                us0 - SIDE,
                us1 + SIDE,
                ud1 + REAR + REAR_MORE * roll(id, 50),
            )
        };
        let df = if far { house_span.2 - FAR } else { 0.0 };
        let mut why = [Edge::Open; 3];
        // What blocks a point, and how far off it the plot ends.
        let blocked = |p: Point| -> Option<(Edge, f64, bool)> {
            if let Some(r) = map.road_at(p, OFF_ROAD + 0.5, seed.road) {
                return Some((Edge::Road, 0.5, !roads[r].path));
            }
            if map.mapped(p, 0.5) {
                return Some((Edge::Barrier, 0.5, false));
            }
            let land = (map.land)(p);
            if matches!(
                land,
                class::FARMLAND..=class::FOREST | class::WATER | class::PAVED | class::CEMETERY
            ) {
                return Some((Edge::Field, 0.3, false));
            }
            map.house_at(p, ROOM + 0.5, |b| unit_of(b).is_some())
                .map(|_| (Edge::Open, 0.5, false))
        };
        let mut samples: Vec<(f64, f64, f64)> = Vec::new();
        let mut d = house_span.2.max(df);
        while d <= dr {
            let mut s = sl;
            while s <= sr {
                let beyond_s = (us0 - s).max(s - us1).max(0.0);
                let beyond_d = (d - ud1).max(0.0);
                if beyond_s > 0.0 || beyond_d > 0.0 {
                    samples.push((beyond_s.hypot(beyond_d), s, d));
                }
                s += 1.0;
            }
            d += 1.0;
        }
        let yard = yard_of[h].zip(map.yards.clone()).map(|(k, y)| (y, k));
        if let Some(rim) = yard.as_ref().and_then(|(_, k)| rims.get(k)) {
            // Round its parcel: nothing takes from it.
            samples.clear();
            let Span(s0, s1, _, d1) = frame.span(rim.iter());
            sl = s0.max(us0 - PARCEL_SIDE) - 0.5;
            sr = s1.min(us1 + PARCEL_SIDE) + 0.5;
            dr = d1.min(ud1 + PARCEL_REAR) + 0.5;
        }
        samples.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut corner = false;
        for &(_, s, d) in &samples {
            if s < sl || s > sr || d > dr {
                continue;
            }
            let Some((reason, margin, for_cars)) = blocked(frame.at(s, d)) else {
                continue;
            };
            let behind = (us0..=us1).contains(&s);
            let beside = d <= ud1;
            let new_rear = (d - margin).max(ud1 + 0.5);
            let rear_loss = (dr - new_rear) * (sr - sl);
            let (new_side, side_loss) = if s > us1 {
                let n = (s - margin).max(us1 + 0.5);
                (n, (sr - n) * (dr - df))
            } else {
                let n = (s + margin).min(us0 - 0.5);
                (n, (n - sl) * (dr - df))
            };
            if behind || (!beside && rear_loss <= side_loss) {
                dr = new_rear;
                why[2] = reason;
            } else if s > us1 {
                sr = new_side;
                why[1] = reason;
                corner |= reason == Edge::Road && for_cars && !far;
            } else {
                sl = new_side;
                why[0] = reason;
                corner |= reason == Edge::Road && for_cars && !far;
            }
        }
        if corner {
            dr = dr.min(ud1 + CORNER_REAR);
        }
        let front = if far { Edge::Open } else { Edge::Front };
        let ring = vec![
            (frame.at(sl, df), front),
            (frame.at(sr, df), why[1]),
            (frame.at(sr, dr), why[2]),
            (frame.at(sl, dr), why[0]),
        ];
        plots.push(Plot {
            house: h,
            frame,
            road: seed.road,
            ring,
            house_span,
            outbuildings: outbuildings[k].clone(),
            farm,
            far,
            big,
            gate: None,
            yard,
        });
    }

    // The cuts between overlapping plots.
    let units: Vec<Vec<Point>> = plots
        .iter()
        .map(|p| {
            (std::iter::once(p.house).chain(p.outbuildings.iter().copied()))
                .flat_map(|b| houses[b].outline.iter().copied())
                .collect()
        })
        .collect();
    let bounds: Vec<(Point, Point)> = plots
        .iter()
        .map(|p| {
            p.ring.iter().fold(
                ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
                |(lo, hi), &(q, _)| {
                    (
                        (lo.0.min(q.0), lo.1.min(q.1)),
                        (hi.0.max(q.0), hi.1.max(q.1)),
                    )
                },
            )
        })
        .collect();
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let cell = |v: f64| (v / 32.0).floor() as i64;
    for (k, (lo, hi)) in bounds.iter().enumerate() {
        for cx in cell(lo.0)..=cell(hi.0) {
            for cz in cell(lo.1)..=cell(hi.1) {
                grid.entry((cx, cz)).or_default().push(k);
            }
        }
    }
    let mut pairs: BTreeSet<(usize, usize)> = BTreeSet::new();
    for list in grid.values() {
        for (x, &i) in list.iter().enumerate() {
            for &j in &list[x + 1..] {
                let (a, b) = (bounds[i], bounds[j]);
                if a.0.0 <= b.1.0 && b.0.0 <= a.1.0 && a.0.1 <= b.1.1 && b.0.1 <= a.1.1 {
                    pairs.insert((i.min(j), i.max(j)));
                }
            }
        }
    }
    for (i, j) in pairs {
        // (Two parcels lie beside each other.)
        if let (Some(a), Some(b)) = (plots[i].yard_id(), plots[j].yard_id())
            && a != b
        {
            continue;
        }
        let Some((axis, mid)) = cut(&plots[i].frame, &plots[j].frame, &units[i], &units[j]) else {
            continue;
        };
        clip(&mut plots[i].ring, axis, mid, Edge::Cut(j));
        clip(&mut plots[j].ring, scale(axis, -1.0), -mid, Edge::Cut(i));
    }

    // Drives.
    let mut drives: Vec<Drive> = Vec::new();
    let mut garages: Vec<usize> = Vec::new();
    let mut mapped_drives = 0;
    let mut photo_drives = 0;
    for plot in &plots {
        if plot.farm || plot.far || plot.big {
            continue;
        }
        // A mapped driveway reaching into the plot is its drive.
        let served = (roads.iter().enumerate())
            .filter(|&(k, _)| map.driveways[k])
            .any(|(_, r)| {
                r.points.iter().any(|&p| {
                    let (s, d) = plot.frame.local(p);
                    s.abs() < 60.0 && d.abs() < 60.0 && plot.holds(p, 0.0)
                })
            });
        if served {
            mapped_drives += 1;
            continue;
        }
        if let Some((drive, garage, seen)) = drive(map, plot, &unit_of) {
            photo_drives += usize::from(seen);
            drives.push(drive);
            garages.extend(garage);
        }
    }

    // The gates before the doors, and the paths from them to the doors.
    let (mut paths, mut gates) = (Vec::new(), Vec::new());
    let drive_index = DriveIndex::new(&drives);
    for plot in &mut plots {
        if let Some((s, path)) = door_path(map, plot, &drives, &drive_index) {
            plot.gate = Some(s);
            gates.push(path.mouth);
            paths.extend((path.length() > 0.0).then_some(path));
        }
    }
    drives.extend(paths.iter().copied());
    let drive_index = DriveIndex::new(&drives);

    // The borders: per plot, along each edge but its front and those on a mapped
    // barrier, runs of points where nothing's in the way; then one per shared edge.
    let mut fences: Vec<(Fence, bool)> = Vec::new();
    let on_drive = |p: Point, room: f64| drive_index.near(&drives, p, room);
    let clear = |p: Point, thick: f64| {
        !map.near_road(p, thick)
            && !map.on_corner(p, CORNER_ROOM)
            && map.house_at(p, ROOM + thick / 2.0, |_| false).is_none()
            && !map.mapped(p, MAPPED_REACH)
            && !on_drive(p, ROOM + thick / 2.0)
            && (map.land)(p) != class::WATER
    };
    for plot in &plots {
        // (On a traced parcel the property lines are: below.)
        if plot.farm || plot.yard.is_some() {
            continue;
        }
        let id = houses[plot.house].id;
        let n = plot.ring.len();
        for e in 0..n {
            let (a, label) = plot.ring[e];
            let b = plot.ring[(e + 1) % n].0;
            let (kind, height) = match label {
                Edge::Front | Edge::Barrier => continue,
                Edge::Cut(o) if !plots[o].farm => {
                    let other = houses[plots[o].house].id;
                    border_style(id.min(other) ^ id.max(other).rotate_left(23))
                }
                Edge::Cut(_) | Edge::Open => border_style(id ^ 0x5bd1_e995),
                Edge::Field => field_style(id),
                Edge::Road => front_style(id, houses[plot.house].age),
            };
            // (Between plots and towards open land the border follows what the photo
            // shows: `follow_ground`.)
            let follows = matches!(label, Edge::Cut(_) | Edge::Open);
            let thick = thickness(kind);
            let len = (b.0 - a.0).hypot(b.1 - a.1);
            let steps = (len / STEP).ceil().max(1.0) as usize;
            // A stretch where nothing's in the way, in runs of one height each (lower in
            // front of the house): kept if the whole stretch is `SHORTEST` long.
            let mut run: Vec<Point> = Vec::new();
            let mut run_height = height;
            let mut stretch: Vec<Fence> = Vec::new();
            let close = |run: Vec<Point>, h: f64, stretch: &mut Vec<Fence>| {
                if run.len() >= 2 {
                    stretch.push(Fence {
                        way: 0,
                        home: None,
                        kind,
                        height: h,
                        width: 0.0,
                        points: run,
                    });
                }
            };
            let finish = |stretch: &mut Vec<Fence>, fences: &mut Vec<(Fence, bool)>| {
                let length: f64 = (stretch.iter().flat_map(|f| f.points.windows(2)))
                    .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
                    .sum();
                if length >= SHORTEST {
                    fences.extend(stretch.drain(..).map(|f| (f, follows)));
                }
                stretch.clear();
            };
            for t in 0..=steps {
                let p = add(a, scale((b.0 - a.0, b.1 - a.1), t as f64 / steps as f64));

                let (_, d) = plot.frame.local(p);
                let h = if !plot.far && d < plot.house_span.2 {
                    height.min(FRONT_HIGHEST)
                } else {
                    height
                };
                let clear = clear(p, thick);
                if clear && h != run_height && !run.is_empty() {
                    // (The new height's run starts where the last ends: no gap.)
                    let last = *run.last().unwrap();
                    close(std::mem::take(&mut run), run_height, &mut stretch);
                    run.push(last);
                }
                if !clear {
                    close(std::mem::take(&mut run), run_height, &mut stretch);
                    finish(&mut stretch, &mut fences);
                } else {
                    run_height = h;
                    run.push(p);
                }
            }
            close(run, run_height, &mut stretch);
            finish(&mut stretch, &mut fences);
        }
    }
    // One per shared edge, then along what the photo shows.
    let mut followed = Followed::default();
    let fences: Vec<Fence> = (one_border(fences).into_iter())
        .flat_map(|(f, follows)| {
            if follows {
                follow_ground(map, f, &clear, &mut followed)
            } else {
                vec![f]
            }
        })
        .collect();
    let lines = (map.yards.as_ref())
        .map(|y| {
            let mut lines = crate::yards::borders(map, y, &plots, &gates, &clear);
            let walls = crate::yards::walls(y, &clear);
            lines.splice(0..0, walls.into_iter().map(|w| (w, false)));
            lines
        })
        .unwrap_or_default();
    drives.truncate(drives.len() - paths.len());
    Plots {
        plots,
        fences,
        lines,
        followed,
        drives,
        paths,
        gates,
        garages,
        mapped_drives,
        photo_drives,
        farmyards: yards.yards.len(),
        yard_cells: yards.cells,
        yard_farms,
    }
}

/// What the photo shows, grouped (`format::village`): paved (asphalt and pavers, alike
/// from above), gravel, soil, lawn.
fn group(class: u8) -> usize {
    match class {
        village::ASPHALT | village::PAVERS => 0,
        village::GRAVEL => 1,
        village::SOIL => SOIL,
        _ => LAWN,
    }
}
const SOIL: usize = 2;
const LAWN: usize = 3;
/// A side showing no one group (`group`) mostly.
const MIXED: usize = 4;

/// Whether the photo shows hard ground there: paved or gravel (soil isn't told from a
/// lawn dried up in summer, nor a yard from a bed).
pub fn hard(class: u8) -> bool {
    group(class) < SOIL
}

/// What `follow_ground` did to the borders, in pieces of about `PIECE`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Followed {
    /// The same hard ground both sides: one yard, no border.
    pub dropped: usize,
    /// Moved onto the edge between lawn and hard ground.
    pub moved: usize,
    /// Kept: lawn both sides, mixed, or the edge not clear.
    pub kept: usize,
    /// Kept: a side unseen.
    pub unseen: usize,
}

/// A piece of a border as the photo shows it.
enum Verdict {
    Keep,
    Drop,
    /// Onto the edge: per row across it where along the border it is and the edge's
    /// offset (towards its normal, m).
    Move(Vec<(f64, f64)>),
}

/// A side or rear border along what the photo shows (see `PIECE`): pieces with the same
/// hard ground both sides go, pieces with lawn one side and hard ground the other move
/// onto the edge between where it's near and straight; the rest stays. Moved points
/// keep the borders' room (`clear`), and what's left under `SHORTEST` goes.
fn follow_ground(
    map: &Map,
    fence: Fence,
    clear: &dyn Fn(Point, f64) -> bool,
    counts: &mut Followed,
) -> Vec<Fence> {
    let points = &fence.points;
    let n = points.len();
    if n < 2 {
        return vec![fence];
    }
    let distance = |a: Point, b: Point| (b.0 - a.0).hypot(b.1 - a.1);
    let mut t = vec![0.0; n];
    for i in 1..n {
        t[i] = t[i - 1] + distance(points[i - 1], points[i]);
    }
    let length = t[n - 1].max(1e-9);
    let normal = |i: usize| {
        let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(n - 1)]);
        let l = distance(a, b).max(1e-9);
        (-(b.1 - a.1) / l, (b.0 - a.0) / l)
    };
    let count = ((length / PIECE).round() as usize).max(1);
    let piece_of = |i: usize| ((t[i] / length * count as f64) as usize).min(count - 1);
    let reach = (SIDE_READ / STEP).round() as i64;
    let offsets: Vec<f64> = (-reach..=reach).map(|k| k as f64 * STEP).collect();
    let verdicts: Vec<Verdict> = (0..count)
        .map(|k| {
            let rows: Vec<usize> = (0..n).filter(|&i| piece_of(i) == k).collect();
            let seen: Vec<Vec<Option<usize>>> = (rows.iter())
                .map(|&i| {
                    let across = normal(i);
                    (offsets.iter())
                        .map(|&o| (map.ground)(add(points[i], scale(across, o))).map(group))
                        .collect()
                })
                .collect();
            // What a side shows mostly (`None`: unseen).
            let side = |sign: f64| -> Option<usize> {
                let mut votes = [0usize; 4];
                let mut all = 0;
                for row in &seen {
                    for (g, &o) in row.iter().zip(&offsets) {
                        if o * sign >= STEP {
                            all += 1;
                            if let Some(g) = g {
                                votes[*g] += 1;
                            }
                        }
                    }
                }
                let told: usize = votes.iter().sum();
                if (told as f64) < SEEN_LEAST * all as f64 || told == 0 {
                    return None;
                }
                let best = (0..4).max_by_key(|&g| (votes[g], g)).unwrap();
                Some(if votes[best] as f64 >= SAME_SHARE * told as f64 {
                    best
                } else {
                    MIXED
                })
            };
            match (side(-1.0), side(1.0)) {
                (Some(a), Some(b)) if a == b && a < SOIL => Verdict::Drop,
                (Some(a), Some(b)) if (a == LAWN && b < SOIL) || (b == LAWN && a < SOIL) => {
                    // Per row the split between lawn (on its side) and hard ground.
                    let lawn_low = a == LAWN;
                    let mut found = Vec::new();
                    for (row, &i) in seen.iter().zip(&rows) {
                        let told = row.iter().flatten().count();
                        if told < 6 {
                            continue;
                        }
                        let fits = |g: &Option<usize>, low: bool| {
                            g.is_some_and(|g| if low == lawn_low { g == LAWN } else { g < SOIL })
                        };
                        let best = (1..offsets.len())
                            .map(|s| {
                                let score = (row[..s].iter().filter(|g| fits(g, true)).count())
                                    + (row[s..].iter().filter(|g| fits(g, false)).count());
                                (score, s)
                            })
                            .max_by_key(|&(score, s)| (score, std::cmp::Reverse(s)))
                            .unwrap();
                        if best.0 as f64 >= ROW_FITS * told as f64 {
                            let s = best.1;
                            found.push((t[i], (offsets[s - 1] + offsets[s]) / 2.0));
                        }
                    }
                    if found.len() as f64 >= ROWS_FOUND * rows.len() as f64 {
                        Verdict::Move(found)
                    } else {
                        Verdict::Keep
                    }
                }
                (None, _) | (_, None) => {
                    counts.unseen += 1;
                    Verdict::Keep
                }
                _ => Verdict::Keep,
            }
        })
        .collect();

    // The moved stretches (pieces in a row to move): a straight line through their
    // edges, if it's near and they lie on it; else piece by piece.
    let line = |rows: &[(f64, f64)]| -> Option<(f64, f64)> {
        let m = rows.len() as f64;
        let (st, so) = rows.iter().fold((0.0, 0.0), |s, r| (s.0 + r.0, s.1 + r.1));
        let (mt, mo) = (st / m, so / m);
        let (stt, sto) = rows.iter().fold((0.0, 0.0), |s, r| {
            (s.0 + (r.0 - mt) * (r.0 - mt), s.1 + (r.0 - mt) * (r.1 - mo))
        });
        let slope = if stt > 1e-9 { sto / stt } else { 0.0 };
        let at = |x: f64| mo + slope * (x - mt);
        let on = rows
            .iter()
            .filter(|r| (r.1 - at(r.0)).abs() <= PARALLEL)
            .count();
        let (t0, t1) = (rows[0].0, rows[rows.len() - 1].0);
        let near = at(t0).abs().max(at(t1).abs()) <= MOVE_MOST;
        let straight = slope.abs() <= MOVED_SLOPE;
        (near && straight && on as f64 >= ON_LINE * m).then_some((mo - slope * mt, slope))
    };
    let mut offset: Vec<Option<f64>> = vec![None; n];
    let mut dropped = vec![false; n];
    let mut k = 0;
    while k < count {
        match &verdicts[k] {
            Verdict::Drop => {
                counts.dropped += 1;
                for i in (0..n).filter(|&i| piece_of(i) == k) {
                    dropped[i] = true;
                }
                k += 1;
            }
            Verdict::Keep => {
                counts.kept += 1;
                k += 1;
            }
            Verdict::Move(_) => {
                let mut end = k;
                while end < count && matches!(verdicts[end], Verdict::Move(_)) {
                    end += 1;
                }
                let rows_of = |a: usize, b: usize| -> Vec<(f64, f64)> {
                    (a..b)
                        .flat_map(|p| match &verdicts[p] {
                            Verdict::Move(r) => r.clone(),
                            _ => Vec::new(),
                        })
                        .collect()
                };
                let mut place = |a: usize, b: usize, (c0, c1): (f64, f64)| {
                    for i in (0..n).filter(|&i| (a..b).contains(&piece_of(i))) {
                        offset[i] = Some(c0 + c1 * t[i]);
                    }
                };
                let fit = (end - k >= MOVED_PIECES)
                    .then(|| line(&rows_of(k, end)))
                    .flatten();
                if let Some(fit) = fit {
                    place(k, end, fit);
                    counts.moved += end - k;
                } else {
                    counts.kept += end - k;
                }
                k = end;
            }
        }
    }
    if !offset.iter().any(Option::is_some) && !dropped.contains(&true) {
        return vec![fence];
    }
    // Bending back from a moved stretch.
    let mut bent: Vec<f64> = offset.iter().map(|o| o.unwrap_or(0.0)).collect();
    for i in (0..n).filter(|&i| offset[i].is_none() && !dropped[i]) {
        let nearest = (0..n)
            .filter_map(|j| offset[j].map(|o| ((t[i] - t[j]).abs(), o)))
            .filter(|&(d, _)| d < RAMP)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((d, o)) = nearest {
            bent[i] = o * (1.0 - d / RAMP);
        }
    }
    let thick = thickness(fence.kind);
    let mut out = Vec::new();
    let mut run: Vec<Point> = Vec::new();
    for i in 0..n {
        let q = add(points[i], scale(normal(i), bent[i]));
        if dropped[i] || (bent[i] != 0.0 && !clear(q, thick)) {
            out.extend(border_run(
                std::mem::take(&mut run),
                fence.kind,
                fence.height,
                fence.width,
            ));
        } else {
            run.push(q);
        }
    }
    out.extend(border_run(run, fence.kind, fence.height, fence.width));
    out
}

/// A border's run of points, if it's `SHORTEST` long.
fn border_run(points: Vec<Point>, kind: FenceKind, height: f64, width: f64) -> Option<Fence> {
    let length: f64 = (points.windows(2))
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum();
    (points.len() >= 2 && length >= SHORTEST).then_some(Fence {
        way: 0,
        home: None,
        kind,
        height,
        width,
        points,
    })
}

/// Drops the points of a border that run alongside one made before it within
/// `SAME_BORDER` (two plots' borders on the edge they share, a plot's front fence and its
/// border along the same street where it runs on as another way, two plots' fronts
/// overlapping), splitting it there, and what's left of it shorter than `SHORTEST`: one
/// border per shared edge. Borders meeting at an angle both stay.
pub fn one_border<T: Copy>(fences: Vec<(Fence, T)>) -> Vec<(Fence, T)> {
    // A point of a border made, with its kind and height (as bits) and which way the
    // border runs there.
    type Made = (Point, bool, Point, (FenceKind, u64));
    let cell = |p: Point| ((p.0 / 4.0).floor() as i64, (p.1 / 4.0).floor() as i64);
    let mut seen: HashMap<(i64, i64), Vec<Made>> = HashMap::new();
    let mut out = Vec::new();
    for (fence, tag) in fences {
        let style = (fence.kind, fence.height.to_bits());
        let n = fence.points.len();
        // Which way it runs at its point `i` (over a few points: a front fence steps).
        let way = |i: usize| {
            let (a, b) = (
                fence.points[i.saturating_sub(3)],
                fence.points[(i + 3).min(n - 1)],
            );
            let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
            ((b.0 - a.0) / l, (b.1 - a.1) / l)
        };
        let end = |i: usize| i == 0 || i == n - 1;
        // Alongside one before it, or crossing it (but where either ends: a corner).
        let taken = |p: Point, dir: Point, at_end: bool| {
            let c = cell(p);
            (-1..=1).any(|dx| {
                (-1..=1).any(|dz| {
                    (seen.get(&(c.0 + dx, c.1 + dz))).is_some_and(|v| {
                        v.iter().any(|&(q, q_end, other, other_style)| {
                            let apart = (q.0 - p.0).hypot(q.1 - p.1);
                            let reach = if other_style == style {
                                SAME_STYLE
                            } else {
                                SAME_BORDER
                            };
                            (dot(dir, other).abs() > ALONGSIDE && apart < reach)
                                || (!at_end && !q_end && apart < CROSSING)
                        })
                    })
                })
            })
        };
        let taken_at: Vec<bool> = (0..n)
            .map(|i| taken(fence.points[i], way(i), end(i)))
            .collect();
        if !taken_at.contains(&true) {
            // (Untouched: as it is, short or not.)
            for (i, p) in fence.points.iter().enumerate() {
                seen.entry(cell(*p))
                    .or_default()
                    .push((*p, end(i), way(i), style));
            }
            out.push((fence, tag));
            continue;
        }
        let mut run: Vec<Point> = Vec::new();
        let mut made = Vec::new();
        for (i, &p) in fence.points.iter().enumerate() {
            if taken_at[i] {
                made.extend(border_run(
                    std::mem::take(&mut run),
                    fence.kind,
                    fence.height,
                    fence.width,
                ));
            } else {
                run.push(p);
            }
        }
        made.extend(border_run(run, fence.kind, fence.height, fence.width));
        // Remembered once the fence is done, so its own points don't stop it.
        for (i, p) in fence.points.iter().enumerate() {
            seen.entry(cell(*p))
                .or_default()
                .push((*p, end(i), way(i), style));
        }
        out.extend(made.into_iter().map(|f| (f, tag)));
    }
    out
}

/// Drops the side and rear borders that stand alone: neither end meets another border,
/// a mapped barrier, a building, a drive or a road (`ATTACHED`), again until none is
/// left (a border dropped may leave another alone). A border runs along a plot's edge
/// from something to something; one left over from clipping sticks out.
pub fn attached(
    borders: Vec<Fence>,
    others: &[Fence],
    map: &Map,
    drives: &DriveIndex,
    all: &[Drive],
) -> Vec<Fence> {
    let index_of = |fences: &[Fence]| {
        Index::new((fences.iter().enumerate()).map(|(k, f)| (k, f.points.as_slice(), false)))
    };
    let other_index = index_of(others);
    let mut borders = borders;
    loop {
        let own = index_of(&borders);
        let near_fence = |p: Point, me: usize| {
            (own.near(p).iter()).any(|&(k, i)| {
                k != me && to_segment(p, borders[k].points[i], borders[k].points[i + 1]) < ATTACHED
            }) || (other_index.near(p).iter()).any(|&(k, i)| {
                to_segment(p, others[k].points[i], others[k].points[i + 1]) < ATTACHED
            })
        };
        let held = |p: Point, me: usize| {
            near_fence(p, me)
                || map.house_at(p, ATTACHED, |_| false).is_some()
                || drives.near(all, p, ATTACHED + ROOM)
                || map.road_at(p, OFF_ROAD + ATTACHED, usize::MAX).is_some()
        };
        let keep: Vec<bool> = (borders.iter().enumerate())
            .map(|(k, f)| held(f.points[0], k) || held(*f.points.last().unwrap(), k))
            .collect();
        if keep.iter().all(|&k| k) {
            return borders;
        }
        borders = (borders.into_iter().zip(keep))
            .filter_map(|(f, k)| k.then_some(f))
            .collect();
    }
}

/// The line between two plots' units: the axis (unit, from the first towards the
/// second) and where along it (the first keeps `p · axis <= mid`); none if no line
/// passes between them.
fn cut(a: &Frame, b: &Frame, unit_a: &[Point], unit_b: &[Point]) -> Option<(Point, f64)> {
    let (ca, cb) = (middle(unit_a), middle(unit_b));
    let towards = (cb.0 - ca.0, cb.1 - ca.1);
    let len = towards.0.hypot(towards.1);
    if len < 1e-6 {
        return None;
    }
    let mut axes = Vec::new();
    // Near parallel frames (either way round): their mean axes.
    let cos = dot(a.along, b.along);
    if cos.abs() > 20f64.to_radians().cos() {
        let other = if cos < 0.0 {
            scale(b.along, -1.0)
        } else {
            b.along
        };
        let mean = add(a.along, other);
        let l = mean.0.hypot(mean.1);
        let along = (mean.0 / l, mean.1 / l);
        axes.push(along);
        axes.push((-along.1, along.0));
    } else {
        axes.push((towards.0 / len, towards.1 / len));
    }
    axes.into_iter()
        .map(|axis| {
            if dot(axis, towards) < 0.0 {
                scale(axis, -1.0)
            } else {
                axis
            }
        })
        .filter_map(|axis| {
            let high_a = unit_a
                .iter()
                .map(|&p| dot(p, axis))
                .fold(f64::MIN, f64::max);
            let low_b = unit_b
                .iter()
                .map(|&p| dot(p, axis))
                .fold(f64::MAX, f64::min);
            let gap = low_b - high_a;
            (gap > TOUCHING).then_some((gap, axis, (high_a + low_b) / 2.0))
        })
        .max_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, axis, mid)| (axis, mid))
}

/// Clips a convex ring to `p · axis <= mid`; the new edge is `label`.
fn clip(ring: &mut Vec<(Point, Edge)>, axis: Point, mid: f64, label: Edge) {
    let n = ring.len();
    if n == 0 {
        return;
    }
    let f = |p: Point| dot(p, axis) - mid;
    let mut out = Vec::with_capacity(n + 2);
    for i in 0..n {
        let (p, edge) = ring[i];
        let q = ring[(i + 1) % n].0;
        let (fp, fq) = (f(p), f(q));
        let cross = || {
            let t = fp / (fp - fq);
            add(p, scale((q.0 - p.0, q.1 - p.1), t))
        };
        match (fp <= 0.0, fq <= 0.0) {
            (true, true) => out.push((p, edge)),
            (true, false) => {
                out.push((p, edge));
                out.push((cross(), label));
            }
            (false, true) => out.push((cross(), edge)),
            (false, false) => {}
        }
    }
    // (Corners the cut makes on the line itself, nearer than a centimetre: one.)
    out.dedup_by(|b, a| (a.0.0 - b.0.0).hypot(a.0.1 - b.0.1) < 0.01);
    *ring = out;
}

/// Drives (and paths) in cells, to find those near a point.
pub struct DriveIndex(Index);

impl DriveIndex {
    pub fn new(drives: &[Drive]) -> Self {
        let ends: Vec<[Point; 2]> = drives.iter().map(|d| [d.mouth, d.end]).collect();
        Self(Index::new(
            (ends.iter().enumerate()).map(|(k, ends)| (k, ends.as_slice(), false)),
        ))
    }

    /// Whether one of `drives` (those it was made of) is within `room` of `p` (at most
    /// 8 m).
    pub fn near(&self, drives: &[Drive], p: Point, room: f64) -> bool {
        (self.0.near(p).iter()).any(|&(k, _)| drives[k].distance(p) < room)
    }
}

/// The door of a plot's house, if it faces the plot's road and has a front garden
/// before it: the gate in the front fence there (along the road, `s`) and the path from
/// it to the door (of no length where the way is blocked: a drive, a mapped barrier, a
/// house).
fn door_path(map: &Map, plot: &Plot, drives: &[Drive], index: &DriveIndex) -> Option<(f64, Drive)> {
    if plot.farm || plot.far || !map.houses[plot.house].may {
        return None;
    }
    let h = plot.house;
    let house = &map.houses[h];
    let frame = &plot.frame;
    let Span(_, _, hd0, _) = plot.house_span;
    let dir = house.front?;
    let (centre, axis, hl, hw) = fit(house.outline);
    let perp = (-axis.1, axis.0);
    let sides = [
        (axis, hl),
        (scale(axis, -1.0), hl),
        (perp, hw),
        (scale(perp, -1.0), hw),
    ];
    let &(out, wall) = sides
        .iter()
        .max_by(|a, b| dot(a.0, dir).total_cmp(&dot(b.0, dir)))
        .unwrap();
    if dot(out, frame.inward) > -0.7 {
        return None;
    }
    let (gs, gd) = frame.local(add(centre, scale(out, wall)));
    let thick = thickness(front_style(house.id, house.age).0);
    let (e, r) = map.edge(frame, gs, hd0, DEEPEST + 2.0)?;
    if !(r == plot.road || map.roads[r].raised) || hd0 - e < SHALLOWEST {
        return None;
    }
    let mut fd = e + map.off(r) + thick / 2.0;
    if plot.yard.is_some() {
        // From the property line.
        fd = gd - 0.25;
        while fd > e && plot.holds(frame.at(gs, fd), 0.0) {
            fd -= 0.25;
        }
        fd += thick / 2.0;
    }
    if gd - fd < 1.0 {
        return None;
    }
    let mut path = Drive {
        house: h,
        kind: DriveKind::Path,
        mouth: frame.at(gs, fd - thick / 2.0),
        end: frame.at(gs, gd - 0.05),
        width: PATH,
    };
    if map.stands(path.mouth, PATH_OFF_STANDING) {
        return None;
    }
    let steps = ((gd - fd) / STEP).ceil() as usize;
    let mut along = (0..=steps).map(|i| frame.at(gs, fd + (gd - fd) * i as f64 / steps as f64));
    let clear = along.all(|p| {
        !index.near(drives, p, PATH)
            && !map.mapped(p, PATH)
            && !map.stands(p, PATH_OFF_STANDING)
            && map.house_at(p, 0.0, |b| b == h).is_none()
    });
    // (Over a paved yard there's no path.)
    let paved = plot.yard.is_some()
        && (0..=steps)
            .filter_map(|i| {
                let p = frame.at(gs, fd + (gd - fd) * i as f64 / steps as f64);
                plot.yard.as_ref()?.0.class(p)
            })
            .fold(0i32, |v, c| v + if hard(c) { 1 } else { -1 })
            > 0;
    let clear = clear && !paved;
    if !clear {
        path.end = path.mouth;
    }
    Some((gs, path))
}

/// Where the photo shows a drive into the plot: a strip `DRIVE_WIDTH` wide seen hard
/// (`hard`) from the road's edge (`edge`) inwards, `SEEN_DRIVE` long at least: the
/// longest (the middle of the widest stretch of those nearly as long: a front paved
/// throughout). Its place along the road, its mouth's and its reach from it, and
/// whether it's mostly asphalt (concrete).
fn seen_drive(
    map: &Map,
    plot: &Plot,
    edge: &dyn Fn(f64, f64) -> Option<f64>,
) -> Option<(f64, f64, f64, bool)> {
    let frame = &plot.frame;
    let Span(hs0, hs1, hd0, _) = plot.house_span;
    let (s_lo, s_hi) = (plot.ring.iter())
        .map(|&(p, _)| frame.local(p).0)
        .fold((f64::MAX, f64::MIN), |(a, b), s| (a.min(s), b.max(s)));
    let side = DRIVE_WIDTH / 2.0 + DRIVE_OFF_SIDE;
    let mut found: Vec<(f64, f64, f64, usize, usize)> = Vec::new();
    let mut s = (s_lo + side).ceil();
    while s <= s_hi - side {
        let from = if (hs0..=hs1).contains(&s) {
            hd0 - 0.3
        } else {
            hd0 + 1.0
        };
        if let Some(e) = edge(s, from) {
            // Rows across the strip, inwards from the edge.
            let (mut reach, mut gap, mut d) = (0.0, 0, e + 0.5);
            let (mut asphalt, mut paved) = (0, 0);
            while d <= e + SEEN_DRIVE_LONGEST {
                let (mut told, mut hard_seen) = (0, 0);
                for k in [-1.0, -0.5, 0.0, 0.5, 1.0] {
                    if let Some(c) = (map.ground)(frame.at(s + k * DRIVE_WIDTH / 2.5, d)) {
                        told += 1;
                        if hard(c) {
                            hard_seen += 1;
                            asphalt += usize::from(c == village::ASPHALT);
                            paved += 1;
                        }
                    }
                }
                if told >= 3 && hard_seen as f64 >= 0.8 * told as f64 {
                    reach = d - e;
                    gap = 0;
                } else if told < 3 && gap < 2 {
                    gap += 1;
                } else {
                    break;
                }
                d += 0.5;
            }
            // (Seen hard from the mouth on.)
            if reach >= SEEN_DRIVE {
                found.push((s, e, reach, asphalt, paved));
            }
        }
        s += 0.5;
    }
    let longest = found.iter().map(|f| f.2).fold(0.0, f64::max);
    // The widest stretch of strips (in steps of 0.5 m) nearly as long as the longest.
    let mut best: Option<(usize, usize)> = None;
    let mut k = 0;
    while k < found.len() {
        if found[k].2 < 0.8 * longest {
            k += 1;
            continue;
        }
        let mut end = k + 1;
        while end < found.len()
            && found[end].2 >= 0.8 * longest
            && (found[end].0 - found[end - 1].0 - 0.5).abs() < 1e-6
        {
            end += 1;
        }
        if best.is_none_or(|(a, b)| end - k > b - a) {
            best = Some((k, end));
        }
        k = end;
    }
    let (a, b) = best?;
    let (s, e, reach, asphalt, paved) = found[(a + b - 1) / 2];
    Some((s, e, reach, asphalt * 2 > paved))
}

/// The plot's drive (and the garage it leads to, if a small untagged building), if it
/// has room for one: to the garage, beside the house, or in front of it.
fn drive(
    map: &Map,
    plot: &Plot,
    unit_of: &dyn Fn(usize) -> Option<usize>,
) -> Option<(Drive, Option<usize>, bool)> {
    let houses = map.houses;
    let frame = &plot.frame;
    let id = houses[plot.house].id;
    let kind = if roll(id, 60) < 0.6 {
        DriveKind::Pavers
    } else {
        DriveKind::Concrete
    };
    let Span(hs0, hs1, hd0, _) = plot.house_span;
    // The road's edge before (s, from) on the plot's road or its sidewalk.
    let edge = |s: f64, from: f64| -> Option<f64> {
        map.edge(frame, s, from, DEEPEST + 2.0)
            .filter(|&(_, r)| r == plot.road || map.roads[r].raised)
            .map(|(e, _)| e)
    };
    // How far from `start` a drive along `s` this wide is clear (up to `to`): nothing
    // built on it but `target`, no road or path, no mapped barrier, inside the plot with
    // room for a hedge beside.
    let clear_to = |s: f64, width: f64, start: f64, to: f64, target: Option<usize>| -> f64 {
        // (A mapped barrier across its mouth too.)
        let across =
            |d: f64| (-4..=4).any(|k| map.mapped(frame.at(s + k as f64 * (width / 8.0), d), 0.3));
        if across(start + 0.25) || across(start) {
            return start;
        }
        let mut reached = start;
        while reached < to {
            let d = (reached + 0.5).min(to);
            let row = [-1.0, -0.5, 0.0, 0.5, 1.0].iter().all(|&k| {
                let p = frame.at(s + k * (width / 2.0 + DRIVE_OFF_WALL), d);
                map.house_at(p, 0.0, |b| Some(b) == target).is_none()
                    && map.road_at(p, 0.0, usize::MAX).is_none()
                    && !map.mapped(p, 0.5)
                    && !map.stands(p, OFF_STANDING)
                    && plot.reached(frame.at(s + k * (width / 2.0 + DRIVE_OFF_SIDE), d))
            });
            if !row {
                break;
            }
            reached = d;
        }
        reached
    };
    // On a traced parcel it runs on over a paved yard, for a car to stand clear of the road.
    let run_on = |s: f64, e: f64, end: f64| -> f64 {
        let Some((yards, _)) = &plot.yard else {
            return end;
        };
        let paved = |d: f64| yards.class(frame.at(s, d)).is_some_and(hard);
        let mut to = end;
        while to < e + YARD_REACH && paved(to + 0.5) {
            to += 0.5;
        }
        clear_to(s, DRIVE_WIDTH, end, to, None)
    };
    let make = |s: f64, e: f64, end: f64, width: f64| Drive {
        house: plot.house,
        kind,
        mouth: frame.at(s, e - 0.3),
        end: frame.at(s, end),
        width,
    };
    // To a garage of the unit whose door faces the road.
    let garage = (plot.outbuildings.iter().copied())
        .filter(|&g| {
            let o = houses[g].outline;
            let (_, _, hl, hw) = fit(o);
            let untagged = houses[g].kind == 0
                && area(o) <= GARAGE_AREA
                && hl * 2.0 <= GARAGE_LONGEST
                && hw * 2.0 >= GARAGE_NARROWEST;
            let faces = houses[g]
                .front
                .is_some_and(|f| dot(f, plot.frame.inward) < -0.7);
            (houses[g].kind == 1 || untagged) && faces && unit_of(g).is_some()
        })
        .find_map(|g| {
            let Span(gs0, gs1, gd0, _) = frame.span(houses[g].outline.iter());
            let width = (gs1 - gs0 - 0.2).min(DRIVE_WIDTH);
            if width < 2.4 {
                return None;
            }
            let s = (gs0 + gs1) / 2.0;
            let e = edge(s, gd0 - 0.3)?;
            let end = gd0 - 0.3;
            if end - e < 3.0 || clear_to(s, width, e, end, Some(g)) < end - 0.01 {
                return None;
            }
            Some((
                make(s, e, end, width),
                (houses[g].kind == 0).then_some(g),
                false,
            ))
        });
    if garage.is_some() {
        return garage;
    }
    // Where the photo shows a hard strip from the road's edge into the plot: there.
    if let Some((s, e, reach, concrete)) = seen_drive(map, plot, &edge) {
        let end = clear_to(s, DRIVE_WIDTH, e, e + reach, None);
        if end - e >= SEEN_DRIVE {
            let kind = if concrete {
                DriveKind::Concrete
            } else {
                DriveKind::Pavers
            };
            return Some((
                Drive {
                    kind,
                    ..make(s, e, run_on(s, e, end), DRIVE_WIDTH)
                },
                None,
                true,
            ));
        }
    }
    // Beside the house, on the side with room first (by hash between equals).
    let s_of = |right: bool| {
        if right {
            hs1 + DRIVE_OFF_WALL + DRIVE_WIDTH / 2.0
        } else {
            hs0 - DRIVE_OFF_WALL - DRIVE_WIDTH / 2.0
        }
    };
    let room = |right: bool| {
        // From the house's wall to the plot's side, at its front line.
        let mut r = 0.0;
        while r < BESIDE_ROOM + 2.0 {
            let s = if right { hs1 + r } else { hs0 - r };
            if !plot.holds(frame.at(s, hd0 + 0.5), 0.0) {
                break;
            }
            r += 0.25;
        }
        r
    };
    let first = roll(id, 61) < 0.5;
    for right in [first, !first] {
        if room(right) < BESIDE_ROOM {
            continue;
        }
        let s = s_of(right);
        let Some(e) = edge(s, hd0 + 1.0) else {
            continue;
        };
        let end = clear_to(s, DRIVE_WIDTH, e, hd0 + BESIDE_REACH, None);
        if end >= hd0 + BESIDE_LEAST {
            return Some((make(s, e, run_on(s, e, end), DRIVE_WIDTH), None, false));
        }
    }
    // In front of the house, beside the way to the door.
    let mid = (hs0 + hs1) / 2.0;
    let e = edge(mid, hd0)?;
    if hd0 - e < FRONT_DRIVE || hs1 - hs0 < DRIVE_WIDTH + GATE + 2.0 {
        return None;
    }
    let offset = GATE / 2.0 + 0.6 + DRIVE_WIDTH / 2.0;
    for s in [mid + offset, mid - offset] {
        let Some(e) = edge(s, hd0) else { continue };
        let end = hd0 - FRONT_DRIVE_OFF;
        if clear_to(s, DRIVE_WIDTH, e, end, None) >= end - 0.01 {
            return Some((make(s, e, end, DRIVE_WIDTH), None, false));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight road along x (6 m wide) and houses `outlines` north of it.
    fn street(houses: &[House]) -> (Vec<Road>, Plots) {
        let way: Vec<(i64, Point)> = (0..=100)
            .map(|i| (i as i64 + 1, (i as f64 - 20.0, 0.0)))
            .collect();
        let mut road = Road::new(RoadKind::Asphalt, 6.0, false, &way);
        road.widths = vec![6.0; road.points.len()];
        let roads = vec![road];
        let land = |_: Point| class::RESIDENTIAL;
        let plots = {
            let map = Map::new(houses, &roads, &[false], &[], &[], &land);
            let plots = plots(&map);
            // None of a row's borders stands alone.
            let index = DriveIndex::new(&plots.drives);
            let kept = attached(plots.fences.clone(), &[], &map, &index, &plots.drives);
            assert_eq!(kept.len(), plots.fences.len());
            plots
        };
        (roads, plots)
    }

    fn house<'a>(id: u64, outline: &'a [Point]) -> House<'a> {
        House {
            id,
            age: 0,
            outline,
            kind: 0,
            may: true,
            front: Some((0.0, -1.0)),
        }
    }

    fn rect(x0: f64, z0: f64, x1: f64, z1: f64) -> [Point; 4] {
        [(x0, z0), (x1, z0), (x1, z1), (x0, z1)]
    }

    /// A row of houses along a road: strips that border the road, side by side without
    /// overlapping, each side border halfway between two houses, one border per shared
    /// edge.
    #[test]
    fn a_row_of_houses_gets_strips() {
        let outlines: Vec<[Point; 4]> = (0..4)
            .map(|k| {
                let x = k as f64 * 18.0;
                rect(x, 8.0, x + 10.0, 17.0)
            })
            .collect();
        let houses: Vec<House> = (outlines.iter().enumerate())
            .map(|(k, o)| house(100 + k as u64, o))
            .collect();
        let (_, made) = street(&houses);
        assert_eq!(made.plots.len(), 4);
        for (k, plot) in made.plots.iter().enumerate() {
            let points = plot.points();
            // Borders the road: its front on the centreline.
            assert!(points.iter().any(|p| p.1.abs() < 0.01), "{points:?}");
            // Its own house in it, no other.
            for (j, o) in outlines.iter().enumerate() {
                let inside = o.iter().all(|&p| plot.holds(p, -0.01));
                assert_eq!(inside, j == k, "plot {k} and house {j}");
            }
            // Side borders halfway to the neighbours (4 m off each house).
            let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| {
                (lo.min(p.0), hi.max(p.0))
            });
            let x = k as f64 * 18.0;
            if k > 0 {
                assert!((lo - (x - 4.0)).abs() < 0.01, "plot {k} from {lo}");
            }
            if k < 3 {
                assert!((hi - (x + 14.0)).abs() < 0.01, "plot {k} to {hi}");
            }
            // Rectangles at right angles to the road.
            for p in &points {
                assert!(p.0.fract().abs() < 1e-6 || (p.0 - p.0.round()).abs() < 0.01);
            }
        }
        // Don't overlap: no plot holds another's middle point well inside.
        for (i, a) in made.plots.iter().enumerate() {
            for (j, b) in made.plots.iter().enumerate() {
                if i != j {
                    let m = middle(&b.points());
                    assert!(!a.holds(m, 0.1), "plots {i} and {j} overlap");
                }
            }
        }
        // One border per shared edge: along each line between two houses, the points of
        // all borders are never two side by side.
        for k in 1..4 {
            let x = k as f64 * 18.0 - 4.0;
            // (In front of the rear borders, which are 27 m back at least.)
            let on: Vec<Point> = (made.fences.iter().flat_map(|f| f.points.iter()))
                .copied()
                .filter(|p| (p.0 - x).abs() < 1.5 && p.1 < 26.0)
                .collect();
            assert!(!on.is_empty(), "no border at x {x}");
            for p in &on {
                assert!((p.0 - x).abs() < 0.01, "a second border at {p:?}");
            }
            let mut zs: Vec<f64> = on.iter().map(|p| p.1).collect();
            zs.sort_by(f64::total_cmp);
            assert!(
                zs.windows(2).all(|w| w[1] - w[0] > 0.1),
                "two borders at x {x}"
            );
        }
        // The same every time.
        let (_, again) = street(&houses);
        assert_eq!(again.fences.len(), made.fences.len());
    }

    /// A house with a garage beside it: a drive from the road's edge to the garage's
    /// door, the garage a garage now; a house with room beside it: a drive there.
    #[test]
    fn a_drive_leads_from_the_road_to_the_garage_or_beside_the_house() {
        let home = rect(0.0, 8.0, 10.0, 17.0);
        let garage = rect(13.0, 12.0, 16.0, 18.0);
        let other = rect(40.0, 8.0, 50.0, 17.0);
        let mut houses = vec![house(7, &home), house(8, &garage), house(9, &other)];
        houses[1].front = Some((0.0, -1.0));
        let (roads, made) = street(&houses);
        assert_eq!(made.plots.len(), 2);
        assert_eq!(made.garages, vec![1]);
        let to_garage = made.drives.iter().find(|d| d.house == 0).expect("a drive");
        assert!((to_garage.mouth.0 - 14.5).abs() < 0.01 && (to_garage.end.0 - 14.5).abs() < 0.01);
        assert!((to_garage.end.1 - 11.7).abs() < 0.01, "{to_garage:?}");
        // From the road's edge.
        assert!((2.6..3.1).contains(&to_garage.mouth.1), "{to_garage:?}");
        let beside = made.drives.iter().find(|d| d.house == 2).expect("a drive");
        let x = beside.end.0;
        assert!(x < 40.0 - 1.5 || x > 50.0 + 1.5, "{beside:?}");
        assert!(beside.end.1 > 8.0, "{beside:?}");
        // Nothing of the borders on the drives.
        for f in &made.fences {
            for &p in &f.points {
                for d in &made.drives {
                    assert!(d.distance(p) > ROOM, "a border on a drive at {p:?}");
                }
                assert!(
                    roads[0]
                        .points
                        .iter()
                        .all(|&q| (q.0 - p.0).hypot(q.1 - p.1) > 3.0 + OFF_ROAD)
                );
            }
        }
    }

    /// A path behind the houses and a mapped fence beside one: the plots stop at them, and
    /// no border crosses either.
    #[test]
    fn borders_keep_off_paths_and_mapped_barriers() {
        let outlines: Vec<[Point; 4]> = (0..3)
            .map(|k| {
                let x = k as f64 * 18.0;
                rect(x, 8.0, x + 10.0, 17.0)
            })
            .collect();
        let houses: Vec<House> = (outlines.iter().enumerate())
            .map(|(k, o)| house(200 + k as u64, o))
            .collect();
        let way: Vec<(i64, Point)> = (0..=100)
            .map(|i| (i as i64 + 1, (i as f64 - 20.0, 0.0)))
            .collect();
        let mut road = Road::new(RoadKind::Asphalt, 6.0, false, &way);
        road.widths = vec![6.0; road.points.len()];
        let path_way: Vec<(i64, Point)> = (0..=100)
            .map(|i| (i as i64 + 500, (i as f64 - 20.0, 30.0)))
            .collect();
        let mut path = Road::new(RoadKind::Gravel, 2.0, false, &path_way);
        path.widths = vec![2.0; path.points.len()];
        path.path = true;
        let roads = vec![road, path];
        let barriers = vec![Fence {
            way: 1,
            home: None,
            kind: FenceKind::Wall,
            height: 1.5,
            width: 0.0,
            points: vec![(-6.0, 5.0), (-6.0, 40.0)],
        }];
        let land = |_: Point| class::RESIDENTIAL;
        let map = Map::new(&houses, &roads, &[false, false], &[], &barriers, &land);
        let made = plots(&map);
        assert_eq!(made.plots.len(), 3);
        for plot in &made.plots {
            for p in plot.points() {
                assert!(p.1 < 30.0 - 1.0 - OFF_ROAD + 0.01, "a plot to {p:?}");
            }
        }
        assert!(made.plots[0].points().iter().all(|p| p.0 > -6.0));
        assert!(!made.fences.is_empty());
        for f in &made.fences {
            for w in f.points.windows(2) {
                for p in [w[0], w[1]] {
                    assert!(
                        map.road_at(p, OFF_EDGE, usize::MAX).is_none(),
                        "on a road at {p:?}"
                    );
                    assert!(!map.mapped(p, 1.0), "on the wall at {p:?}");
                }
                // No segment crosses the path's line or the wall's.
                assert!((w[0].1 < 30.0) == (w[1].1 < 30.0));
                assert!((w[0].0 < -6.0) == (w[1].0 < -6.0));
            }
        }
    }

    /// Two houses on a street, the ground between them as `ground` says: the side border
    /// between their plots (along x = 14) as `plots` leaves it.
    fn side_border(ground: &dyn Fn(Point) -> Option<u8>) -> (Vec<Fence>, Followed) {
        let outlines = [rect(0.0, 8.0, 10.0, 17.0), rect(18.0, 8.0, 28.0, 17.0)];
        let houses = [house(100, &outlines[0]), house(101, &outlines[1])];
        let way: Vec<(i64, Point)> = (0..=100)
            .map(|i| (i as i64 + 1, (i as f64 - 20.0, 0.0)))
            .collect();
        let mut road = Road::new(RoadKind::Asphalt, 6.0, false, &way);
        road.widths = vec![6.0; road.points.len()];
        let roads = vec![road];
        let land = |_: Point| class::RESIDENTIAL;
        let map = Map::new(&houses, &roads, &[false], &[], &[], &land).with_ground(ground);
        let made = plots(&map);
        let side = (made.fences.into_iter())
            .filter(|f| {
                f.points
                    .iter()
                    .all(|p| (10.5..17.5).contains(&p.0) && p.1 > 4.0)
            })
            .collect();
        (side, made.followed)
    }

    /// The photo decides a border where it shows the ground: a yard paved across both
    /// plots has none; lawn one side and paving the other moves it onto their edge;
    /// unseen ground keeps the rule's.
    #[test]
    fn side_borders_follow_the_ground_the_photo_shows() {
        let (rule, _) = side_border(&|_| None);
        assert!(!rule.is_empty(), "the rule's border");
        assert!((rule.iter().flat_map(|f| &f.points)).all(|p| (p.0 - 14.0).abs() < 0.01));

        let (paved, followed) = side_border(&|_| Some(village::PAVERS));
        let pts: Vec<_> = paved.iter().map(|f| &f.points).collect();
        assert!(paved.is_empty(), "{pts:?}");
        assert!(followed.dropped > 0);

        let edge = 14.8;
        let (moved, followed) = side_border(&|p: Point| {
            Some(if p.0 < edge {
                village::LAWN
            } else {
                village::PAVERS
            })
        });
        assert!(followed.moved > 0, "{followed:?}");
        let on_edge = (moved.iter().flat_map(|f| &f.points))
            .filter(|p| (p.0 - edge).abs() < 0.3)
            .count();
        let pts: Vec<_> = moved.iter().map(|f| &f.points).collect();
        assert!(on_edge > 0, "{pts:?}");
    }
}
