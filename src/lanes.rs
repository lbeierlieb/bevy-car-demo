//! The lane layout of every road: for any point along a road, its lanes in order across
//! it (each one's direction, turns and width) and the lines between them (each one's
//! offset from the centreline, what it is and whether it's solid). Shared by the road
//! markings and traffic (`traffic/network.rs`); worked out in the game from what the map has
//! (`Road::forward`/`backward`, `lanes`, `oneway`, `runs_into`, `width_at`), so the rules
//! change without a re-bake.
//!
//! - **Lanes**: a road's own lanes each way come from its lane tags (`Lanes`); a two-way
//!   road tagged one way only gets `lanes` minus those (at least one) the other way.
//!   Untagged roads keep the old rules: one way: `lanes` (untagged: one, motorways two);
//!   two-way: one lane each way, `lanes ≥ 3` split half and half (the odd one along the
//!   points), a single lane both ways (`Way::Both`) on roads tagged `lanes=1` or too narrow
//!   for traffic (`lane_offset`).
//! - **Widths**: the lanes share the road's width (`Road::width_at`) equally (on the
//!   motorway in proportion to their widths, `LaneSpec::width`), but a lane that opens or
//!   closes along the road counts only as far as it's open (0 to 1, a smoothstep), so it
//!   opens from nothing between its neighbours' lines. The edges are always at the road's
//!   edges.
//! - **The motorway** (`Road::shoulder`: its carriageways): the left lane is `STRIP` +
//!   `FIRST_LANE` wide (the strip left of the edge line in it), the others `LANE`, and a
//!   hard shoulder (`Kind::Shoulder`, `SHOULDER`) right of them as driven, a lane nobody
//!   drives along (not in `driving`). Merge and exit lanes are the rightmost (`extras`)
//!   and take the shoulder's place (`Kind::Swap`): the shoulder is open where the swap
//!   lane isn't (one smoothstep for both), so where a carriageway widens into a merge or
//!   exit lane (the bake's `SWAP`, 30 m) the shoulder turns into it and the lanes fill the
//!   width exactly. Where a carriageway ends at a ramp's node and the next one starts
//!   there (`goes_on`), it borrows the next one's lanes as at a joint; one borrowed at
//!   both ends is one lane. The line between a lane and the shoulder is the edge
//!   (`LineKind::Edge`), and there's none beyond an open shoulder.
//! - **Where lanes open** (extra lanes: a direction with more lanes than what's beyond the
//!   end; the turn-only ones first, then from the left, so a left-turn pocket's turn lane
//!   opens by the centre line and a right-turn lane by the edge):
//!   - At a tapered end (the narrow road widening into a pocket, `Road::ends`), the road
//!     borrows the extra lanes of the road it runs into: they open over the taper exactly
//!     as the road widens, so the lines either side stay at the edges, the centre line
//!     shifts and the turn lane opens between them. The wide road then has them from its
//!     end on.
//!   - At a joint with no taper (`runs_into`: behind a bridge, between two pockets), the
//!     road with more lanes opens them over `OPEN`, or over `SWING` where both roads have
//!     extras (back-to-back pockets, the turn lane switching direction): the centre line
//!     swings across over twice that.
//!   - At an end with no road running on (a junction), a two-way road's turn-only lanes
//!     open over `OPEN` from the end its traffic enters at ("Verziehungsstrecke"; the
//!     width itself steps out there); at the end it drives towards, they stay open. Where
//!     the road straight on across that node (`straight_on`, within 45°) already has the
//!     lane (a pocket split at a path's node), nothing opens.
//!   - Where a two-way road splits into one-way ones (OSM splits them where the island
//!     begins, or before: at (2445, 4334) some 25 m), the one-way road leaving it straight
//!     on (`straight_on`) with more lanes than the two-way one had its way opens the extra
//!     ones over `OPEN` from there, turn-only first: before, its two turn lanes began at
//!     the split and its left one ran head on into the other way's lane.
//!   - A ramp longer than its road goes on into the road beyond (`runs_into`, as many
//!     lanes that way); else it's cut to the road (half of it where the lane opens at
//!     both ends).
//! - **Lines** (`LineAt`): the edges, the centre line between the directions and the
//!   lines between lanes one way. Where a lane is closed its two lines lie on each other:
//!   only one of them is reported (the edge where it's at an edge, else the left one),
//!   with what it is and its style from the open lanes either side. Solid where either
//!   lane may not cross it (`LaneChange`, as seen driving each lane; beside a borrowed
//!   lane only its own tags count); untagged: dashed.
//! - **Closed lanes**: a lane that opens has width 0 (`open` 0) before it; paint and
//!   traffic treat it as not there. A borrowed lane (`LaneSpec::borrowed`) is the same
//!   lane as the pocket's beyond the taper, so drivers move into a turn lane where it's
//!   open: on the taper road for pockets with a taper.
//!
//! How Gerach's pockets lie (OSM tags every one: `lanes:forward|backward`,
//! `turn:lanes:*`, `change:lanes:*`; see "Road markings" for how the bake reads them): the
//! pocket way is full width (`lanes=3`: 9.5 m) along its whole length, one end at the
//! junction's node. At its other end, about half have the 2-lane road before it widening
//! into it over that road's last 24 m (shorter on short roads), so the widening lies
//! entirely on the neighbour; the others have no taper: another road or a path ends at
//! the node too (no neighbour, the width steps out), a bridge, or another 3-lane way
//! (chained pockets, one pocket split in two ways; back-to-back pockets between two
//! junctions, the turn lane switching direction in the middle, e.g. at (3076, 3643)).
//! Pockets are on either side, mostly left-turn (`left|through`, `left|through;right`),
//! some right-turn (`through|right`). The data has no pocket start inside the way and no
//! hatched islands. Tests check lines continuous across `runs_into` joints only, not
//! across node joints (`straight_on`).

use crate::terrain::format::motorway;
use crate::terrain::{Lane, LaneChange, Road, RoadClass, Terrain, turn};
use crate::traffic::network::lane_offset;

/// A turn lane with nothing before it opens over this far (m): German practice's
/// "Verziehungsstrecke" is 20–30 m on main roads.
pub const OPEN: f32 = 25.0;
/// Where two roads with extra lanes the opposite ways meet (back-to-back pockets), each
/// opens its own over this far from the joint, so the centre line swings across over
/// twice this (m).
pub const SWING: f32 = 15.0;
/// The motorway's cross-section (`Road::shoulder`; the bake's too, `terrain/format.rs`: its
/// `motorway.rs` sets the carriageways' widths by it): the left edge strip, the left lane, the others,
/// the hard shoulder (m).
pub const STRIP: f32 = motorway::STRIP as f32;
pub const FIRST_LANE: f32 = motorway::FIRST_LANE as f32;
pub const LANE: f32 = motorway::LANE as f32;
pub const SHOULDER: f32 = motorway::SHOULDER as f32;
/// How many roads beyond an end `Layout::beyond` follows at most.
const CHAIN: usize = 32;

/// Which way a lane's traffic drives: along the road's points, against them, or both (a
/// single-lane road).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    Forward,
    Backward,
    Both,
}

/// How a lane opens or closes at one end of a road.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ramp {
    /// Open all the way.
    None,
    /// Closed `from` metres before the end (on the roads before, 0: at the end), open
    /// `length` from there.
    Opens { length: f32, from: f32 },
    /// Open at the end, closed from this far from it on (borrowed over a taper).
    Fades(f32),
}

impl Ramp {
    /// How open (0 to 1) `from_end` metres from its end.
    fn open(self, from_end: f32) -> f32 {
        let s = |t: f32| {
            let t = t.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        match self {
            Ramp::None => 1.0,
            Ramp::Opens { length, from } => s((from_end + from) / length),
            Ramp::Fades(length) => s(1.0 - from_end / length),
        }
    }

    /// How far from its end it ends.
    fn reach(self) -> Option<f32> {
        match self {
            Ramp::None => None,
            Ramp::Opens { length, from } => Some(length - from),
            Ramp::Fades(length) => Some(length),
        }
    }
}

/// One lane of a road's layout.
#[derive(Clone, Copy, Debug)]
pub struct LaneSpec {
    pub way: Way,
    /// Its turns and lane change (untagged on untagged roads).
    pub lane: Lane,
    /// Borrowed from the road a tapered end runs into (it's there only over the taper).
    pub borrowed: bool,
    /// What it is: a lane for traffic, the motorway's hard shoulder, or a merge or exit
    /// lane in the shoulder's place.
    pub kind: Kind,
    /// Its width where the road is as wide as its open lanes' (m; 1 on roads whose lanes
    /// share the width equally): the lanes share the road's width in proportion.
    pub width: f32,
    /// How it opens at the road's first and last point.
    ramps: [Ramp; 2],
}

/// What a lane is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Traffic,
    /// A merge or exit lane in the hard shoulder's place: where it's open, the shoulder
    /// isn't.
    Swap,
    /// The motorway's hard shoulder, open where the swap lanes aren't (their ramps,
    /// copied: one at each end at most).
    Shoulder([Option<[Ramp; 2]>; 2]),
}

impl LaneSpec {
    /// A lane for traffic sharing the width equally, open all the way.
    fn traffic(way: Way, lane: Lane) -> Self {
        LaneSpec {
            way,
            lane,
            borrowed: false,
            kind: Kind::Traffic,
            width: 1.0,
            ramps: [Ramp::None; 2],
        }
    }

    /// How open (0 to 1) `along` metres along a road `length` long.
    pub fn open(&self, along: f32, length: f32) -> f32 {
        let open = |ramps: &[Ramp; 2]| ramps[0].open(along) * ramps[1].open(length - along);
        match &self.kind {
            Kind::Shoulder(swaps) => swaps.iter().flatten().map(|s| 1.0 - open(s)).product(),
            _ => open(&self.ramps),
        }
    }

    /// Its ramp at end `e` (an opening) cut to open within a road `length` long (half of
    /// it where it opens at both ends).
    fn within(&self, length: f32, e: usize) -> Ramp {
        let Ramp::Opens { length: ramp, from } = self.ramps[e] else {
            return self.ramps[e];
        };
        let room = if self.ramps[1 - e] == Ramp::None {
            length
        } else {
            length / 2.0
        };
        Ramp::Opens {
            length: ramp.min(from + room),
            from,
        }
    }

    /// The hard shoulder, not a lane anyone drives along.
    pub fn shoulder(&self) -> bool {
        matches!(self.kind, Kind::Shoulder(_))
    }

    /// Whether its traffic may not cross its line on the road's left (as seen along the
    /// points) or its right.
    fn keeps(&self, right: bool) -> bool {
        let (left_side, right_side) = match self.lane.change {
            LaneChange::No => (true, true),
            LaneChange::NotLeft => (true, false),
            LaneChange::NotRight => (false, true),
            LaneChange::Yes | LaneChange::Untagged => (false, false),
        };
        // Driving against the points, its own left is the road's right.
        match (self.way, right) {
            (Way::Both, _) => false,
            (Way::Forward, false) | (Way::Backward, true) => left_side,
            (Way::Forward, true) | (Way::Backward, false) => right_side,
        }
    }
}

/// What a line between lanes is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineKind {
    Edge,
    /// Between the two directions.
    Centre,
    /// Between two lanes the same way.
    Between,
}

/// A line across a road at one point.
#[derive(Clone, Copy, Debug)]
pub struct LineAt {
    /// Right of the centreline (m).
    pub offset: f32,
    /// What it is; none where it lies on another line (a closed lane's).
    pub kind: Option<LineKind>,
    /// Not to be crossed (edges: always).
    pub solid: bool,
}

/// A lane across a road at one point.
#[derive(Clone, Copy, Debug)]
pub struct LaneAt {
    /// Its width (m): 0 where it's closed.
    pub width: f32,
    /// How open it is (0 to 1).
    pub open: f32,
    /// Its middle, right of the centreline (m).
    pub middle: f32,
}

/// A road across at one point: its lanes from the left edge to the right as seen along its
/// points, and the lines (one more), the first and last the edges.
#[derive(Clone, Debug)]
pub struct Section {
    pub lanes: Vec<LaneAt>,
    pub lines: Vec<LineAt>,
}

/// One road's lanes.
#[derive(Clone, Debug)]
pub struct Layout {
    /// From the left edge to the right as seen along the points: those against them
    /// (the last first), then those along them.
    pub lanes: Vec<LaneSpec>,
    /// The road's length (m).
    pub length: f32,
    /// Per end (first point, last point): how far the roads running on from it reach
    /// (`runs_into`, followed till a junction or a dead end; m). A lane's distance to the
    /// junction it drives towards is its distance to the road's end plus this.
    pub beyond: [f32; 2],
}

/// Every road's lanes (by road index).
pub struct Layouts {
    roads: Vec<Layout>,
}

impl Layouts {
    pub fn new(terrain: &Terrain) -> Self {
        let roads = &terrain.roads;
        let own: Vec<Own> = roads.iter().map(Own::of).collect();
        let mut layouts: Vec<Layout> = (0..roads.len())
            .map(|r| Layout::of(roads, &|o| own[o].clone(), straight_on(roads, r), r))
            .collect();
        // Lanes opening over more than their road's length go on opening on the road
        // beyond, where it runs on with as many lanes that way; else they open within it
        // (half of it where they open at both ends).
        let mut todo: Vec<usize> = (0..roads.len()).collect();
        while let Some(r) = todo.pop() {
            for k in 0..layouts[r].lanes.len() {
                for e in 0..2 {
                    let (length, spec) = (layouts[r].length, layouts[r].lanes[k]);
                    let Ramp::Opens { length: ramp, from } = spec.ramps[e] else {
                        continue;
                    };
                    if from + length < ramp
                        && let Some(o) = carry(roads, &mut layouts, r, k, e)
                    {
                        todo.push(o);
                        continue;
                    }
                    layouts[r].lanes[k].ramps[e] = spec.within(length, e);
                }
            }
        }
        for (road, layout) in roads.iter().zip(&mut layouts) {
            if road.shoulder {
                layout.shoulder();
            }
        }
        Self { roads: layouts }
    }

    pub fn get(&self, r: usize) -> &Layout {
        &self.roads[r]
    }

    /// Road `r`'s lanes as `new` has them, cheaply (that road and its neighbours only),
    /// but for lanes opening over more than a road's length: they open within this road
    /// (never on into the road beyond, nor on in from the road before). Good on the
    /// motorway's carriageways, where lanes open over tapers (as
    /// `one_layout_is_as_all_on_the_motorway` checks).
    pub fn one(terrain: &Terrain, r: usize) -> Layout {
        let roads = &terrain.roads;
        let own = |o: usize| Own::of(&roads[o]);
        let mut layout = Layout::of(roads, &own, straight_on(roads, r), r);
        for k in 0..layout.lanes.len() {
            for e in 0..2 {
                let spec = layout.lanes[k];
                if let Ramp::Opens { .. } = spec.ramps[e] {
                    layout.lanes[k].ramps[e] = spec.within(layout.length, e);
                }
            }
        }
        if roads[r].shoulder {
            layout.shoulder();
        }
        layout
    }
}

/// A road's own lanes each way, as seen driving that way from left to right.
#[derive(Clone)]
struct Own {
    /// Along the points, against them.
    ways: [Vec<Lane>; 2],
    /// A single lane both ways.
    single: bool,
}

impl Own {
    fn of(road: &Road) -> Self {
        let tagged = |lanes: &crate::terrain::Lanes| lanes.lanes().to_vec();
        let untagged = |n: usize| vec![Lane::default(); n];
        let (f, b) = (road.forward.count, road.backward.count);
        let lanes = usize::from(road.lanes);
        let ways = if f > 0 || b > 0 {
            match road.oneway {
                1 => [tagged(&road.forward), Vec::new()],
                -1 => [Vec::new(), tagged(&road.backward)],
                _ => {
                    let rest = |n: u8| untagged(lanes.saturating_sub(usize::from(n)).max(1));
                    [
                        if f > 0 {
                            tagged(&road.forward)
                        } else {
                            rest(b)
                        },
                        if b > 0 {
                            tagged(&road.backward)
                        } else {
                            rest(f)
                        },
                    ]
                }
            }
        } else if road.oneway != 0 {
            let n = if lanes > 0 {
                lanes
            } else if road.class == RoadClass::Motorway {
                2
            } else {
                1
            };
            match road.oneway {
                1 => [untagged(n), Vec::new()],
                _ => [Vec::new(), untagged(n)],
            }
        } else if lanes == 1 || lane_offset(road.width).is_none() {
            return Self {
                ways: [untagged(1), untagged(1)],
                single: true,
            };
        } else if lanes >= 3 {
            [untagged(lanes - lanes / 2), untagged(lanes / 2)]
        } else {
            [untagged(1), untagged(1)]
        };
        Self {
            ways,
            single: false,
        }
    }

    fn count(&self, d: usize) -> usize {
        self.ways[d].len()
    }
}

/// A lane only for turning (tagged, not through).
pub fn turn_only(lane: &Lane) -> bool {
    lane.turns != 0 && lane.turns & (turn::THROUGH | turn::NONE) == 0
}

/// On a one-way road `width` wide, the middle of the legal way's through lane (its own
/// rightmost lane not only for turning, as traffic's `RoadLanes`; the middle with one
/// lane), right of the centreline as seen driving the legal way, the lanes sharing the
/// width equally (lanes opening or borrowed over a taper not counted): where R sets a car
/// down on one-way roads but the motorway's carriageways (`Terrain::drive_spot_along`;
/// there it's the shoulder's place, `Layout::shoulder_place`). None on a two-way road.
pub fn oneway_through(road: &Road, width: f32) -> Option<f32> {
    if road.oneway == 0 {
        return None;
    }
    let lanes = &Own::of(road).ways[usize::from(road.oneway < 0)];
    let n = lanes.len().max(1);
    let k = (lanes.iter().rposition(|lane| !turn_only(lane))).unwrap_or(n - 1);
    Some(width * ((k as f32 + 0.5) / n as f32 - 0.5))
}

/// The `extra` lanes of `lanes` (as seen driving, from the left) that open or close where
/// fewer go on: the turn-only ones first, then from the left; on the motorway's
/// carriageways (`shoulder`) the rightmost (merge and exit lanes). Their indices, sorted.
fn extras(lanes: &[Lane], extra: usize, shoulder: bool) -> Vec<usize> {
    if shoulder {
        return (lanes.len().saturating_sub(extra)..lanes.len()).collect();
    }
    let mut picked: Vec<usize> = (0..lanes.len())
        .filter(|&i| turn_only(&lanes[i]))
        .take(extra)
        .collect();
    for i in 0..lanes.len() {
        if picked.len() >= extra {
            break;
        }
        if !picked.contains(&i) {
            picked.push(i);
        }
    }
    picked.sort_unstable();
    picked
}

impl Layout {
    /// Road `r`'s lanes, before openings longer than a road are settled (`own`: a road's
    /// own lanes by index).
    fn of(
        roads: &[Road],
        own: &dyn Fn(usize) -> Own,
        straight_on: [Option<(usize, usize)>; 2],
        r: usize,
    ) -> Self {
        let road = &roads[r];
        let length = road.along[road.along.len() - 1];
        let me = &own(r);
        let beyond = [0, 1].map(|e| beyond(roads, r, e));
        if me.single {
            let lane = LaneSpec::traffic(Way::Both, Lane::default());
            return Self {
                lanes: vec![lane],
                length,
                beyond,
            };
        }
        // Per direction (along, against), the lanes as seen driving, and which of them are
        // the road's own (by their index among its own).
        let mut ways: [Vec<(LaneSpec, Option<usize>)>; 2] = [0, 1].map(|d| {
            let way = [Way::Forward, Way::Backward][d];
            (me.ways[d].iter().enumerate())
                .map(|(i, &lane)| (LaneSpec::traffic(way, lane), Some(i)))
                .collect()
        });
        for e in 0..2 {
            match road.runs_into[e].or_else(|| goes_on(roads, r, e)) {
                Some((o, oe)) => {
                    let other = &own(o);
                    // The other road's direction that is this one's `d`.
                    let map = |d: usize| if e != oe { d } else { 1 - d };
                    let (n, m) = (|d: usize| me.count(d), |d: usize| other.count(map(d)));
                    if road.ends[e].1 > 0.0 {
                        // Tapered: borrow what the wide road has more of.
                        let taper = road.ends[e].1;
                        for d in 0..2 {
                            if m(d) <= n(d) || other.single {
                                continue;
                            }
                            let theirs = &other.ways[map(d)];
                            let picked = extras(theirs, m(d) - n(d), road.shoulder);
                            for (k, &i) in picked.iter().enumerate() {
                                // Before the own lane that many of theirs not picked are
                                // left of it.
                                let before = i - k;
                                let mut ramps = [Ramp::None; 2];
                                ramps[e] = Ramp::Fades(taper.min(length));
                                let spec = LaneSpec {
                                    borrowed: true,
                                    ramps,
                                    ..LaneSpec::traffic([Way::Forward, Way::Backward][d], theirs[i])
                                };
                                let list = &mut ways[d];
                                let at = (list.iter())
                                    .position(|(_, own)| *own == Some(before))
                                    .unwrap_or(list.len());
                                list.insert(at, (spec, None));
                            }
                        }
                    } else if roads[o].ends[oe].1 <= 0.0 && !other.single {
                        // A joint with no taper: the road with more lanes opens them.
                        let both = (0..2).any(|d| m(d) > n(d));
                        for d in 0..2 {
                            if n(d) <= m(d) {
                                continue;
                            }
                            let ramp = if both { SWING } else { OPEN };
                            for i in extras(&me.ways[d], n(d) - m(d), road.shoulder) {
                                open_own(&mut ways[d], i, e, ramp);
                            }
                        }
                    }
                }
                None if road.oneway == 0 => {
                    // A junction: the turn lanes open from the end their traffic enters at,
                    // unless the road straight on across it has as many lanes that way.
                    let d = e;
                    let lanes = &me.ways[d];
                    let picked: Vec<usize> =
                        (0..lanes.len()).filter(|&i| turn_only(&lanes[i])).collect();
                    let carried = straight_on[e].is_some_and(|(o, oe)| {
                        own(o).count(if e != oe { d } else { 1 - d }) >= lanes.len()
                    });
                    if picked.len() < lanes.len() && !carried {
                        for i in picked {
                            open_own(&mut ways[d], i, e, OPEN);
                        }
                    }
                }
                None if !road.shoulder && e == usize::from(road.oneway < 0) => {
                    // A one-way road leaving a junction straight on from a two-way road
                    // with fewer lanes its way (the two-way road splitting into one-way
                    // ones, e.g. at (2445, 4334)): the lanes it has more open from there
                    // over `OPEN`, turn-only first, as the island begins.
                    let d = e;
                    let lanes = &me.ways[d];
                    let coming = (straight_on[e])
                        .filter(|&(o, _)| roads[o].oneway == 0)
                        .map(|(o, oe)| own(o).count(if e != oe { d } else { 1 - d }));
                    if let Some(coming) = coming.filter(|&c| c >= 1 && c < lanes.len()) {
                        for i in extras(lanes, lanes.len() - coming, false) {
                            open_own(&mut ways[d], i, e, OPEN);
                        }
                    }
                }
                None => {}
            }
        }
        if road.shoulder {
            // The cross-section's widths, the swap lane (the rightmost, where it opens or
            // closes or the map says it's in the shoulder's place) and the shoulder.
            let (d, way) = if road.oneway < 0 {
                (1, Way::Backward)
            } else {
                (0, Way::Forward)
            };
            let list = &mut ways[d];
            for (i, (spec, _)) in list.iter_mut().enumerate() {
                spec.width = if i == 0 { STRIP + FIRST_LANE } else { LANE };
            }
            // (Borrowed at both ends, the swap lanes are two.)
            let own = list.iter().filter(|(_, own)| own.is_some()).count();
            for (i, (spec, mine)) in list.iter_mut().enumerate() {
                let rightmost = mine.is_some() && i + 1 == own && own > 1;
                let opens = spec.ramps != [Ramp::None; 2];
                if spec.borrowed || (rightmost && (road.in_shoulder || opens)) {
                    spec.kind = Kind::Swap;
                }
            }
            let shoulder = LaneSpec {
                kind: Kind::Shoulder([None; 2]),
                width: SHOULDER,
                ..LaneSpec::traffic(way, Lane::default())
            };
            list.push((shoulder, None));
        }
        let [forward, backward] = ways;
        let lanes = (backward.into_iter().rev())
            .chain(forward)
            .map(|(spec, _)| spec)
            .collect();
        Self {
            lanes,
            length,
            beyond,
        }
    }

    /// Copies the swap lane's ramps (as they are once every opening is settled) to the
    /// shoulder, which is open where the swap lane isn't.
    fn shoulder(&mut self) {
        let mut swaps = (self.lanes.iter())
            .filter(|l| l.kind == Kind::Swap)
            .map(|l| l.ramps);
        let swaps = [swaps.next(), swaps.next()];
        for lane in &mut self.lanes {
            if lane.shoulder() {
                lane.kind = Kind::Shoulder(swaps);
            }
        }
    }

    /// The lanes driving `way`, as seen driving, from the left (indices into `lanes`; not
    /// the shoulder).
    pub fn driving(&self, way: Way) -> Vec<usize> {
        let mut list: Vec<usize> = (0..self.lanes.len())
            .filter(|&k| self.lanes[k].way == way && !self.lanes[k].shoulder())
            .collect();
        if way == Way::Backward {
            list.reverse();
        }
        list
    }

    /// The through lane driving `way`: its rightmost lane not only for turning, nor a merge
    /// or exit lane in the shoulder's place (`Kind::Swap`); else its last.
    pub fn through(&self, way: Way) -> Option<usize> {
        let list = self.driving(way);
        let through = |&&k: &&usize| {
            let lane = &self.lanes[k];
            !turn_only(&lane.lane) && lane.kind == Kind::Traffic
        };
        list.iter().rev().find(through).or(list.last()).copied()
    }

    /// On a motorway carriageway (`road`, this its layout), `along` metres along it: the
    /// middle of the hard shoulder's place, right of the centreline as seen along the
    /// points: the shoulder's middle where it's open, a merge or exit lane's where one takes
    /// its place (`Kind::Swap`), and where the shoulder turns into one the middle of the two
    /// (from the line inside the swap lane to the edge). Where R sets a car down there
    /// (`Terrain::drive_spot_along`). None without a shoulder.
    pub fn shoulder_place(&self, road: &Road, along: f32) -> Option<f32> {
        let s = self.lanes.iter().position(LaneSpec::shoulder)?;
        let section = self.section(road, along);
        let swap = |k: usize| self.lanes[k].kind == Kind::Swap;
        let (inner, outer) = if s + 1 == self.lanes.len() {
            // At the right edge (along the points): the swap lanes left of it.
            let mut k = s;
            while k > 0 && swap(k - 1) {
                k -= 1;
            }
            (section.lines[k].offset, section.lines[s + 1].offset)
        } else {
            let mut k = s;
            while k + 1 < self.lanes.len() && swap(k + 1) {
                k += 1;
            }
            (section.lines[k + 1].offset, section.lines[s].offset)
        };
        Some((inner + outer) / 2.0)
    }

    /// The index of the centre line (the line right of the last lane against the points),
    /// on a two-way road with lanes both ways.
    pub fn centre(&self) -> Option<usize> {
        let back = (self.lanes.iter())
            .filter(|l| l.way == Way::Backward)
            .count();
        (back > 0 && back < self.lanes.len()).then_some(back)
    }

    /// The road across `along` metres along (`road`: the road this is the layout of).
    pub fn section(&self, road: &Road, along: f32) -> Section {
        let along = along.clamp(0.0, self.length);
        let width = road.width_at(along);
        let open: Vec<f32> = (self.lanes.iter())
            .map(|l| l.open(along, self.length))
            .collect();
        let total: f32 = (open.iter().zip(&self.lanes))
            .map(|(o, l)| o * l.width)
            .sum();
        let scale = if total > 1e-6 { width / total } else { 0.0 };
        let mut offset = -width / 2.0;
        let mut lanes = Vec::with_capacity(open.len());
        let mut offsets = vec![offset];
        for (&o, lane) in open.iter().zip(&self.lanes) {
            let w = o * lane.width * scale;
            lanes.push(LaneAt {
                width: w,
                open: o,
                middle: offset + w / 2.0,
            });
            offset += w;
            offsets.push(offset);
        }
        let n = self.lanes.len();
        offsets[n] = width / 2.0;
        let lines = (0..=n)
            .map(|k| {
                let (kind, solid) = self.line_kind(k, |i| open[i] > 0.0);
                LineAt {
                    offset: offsets[k],
                    kind,
                    solid,
                }
            })
            .collect();
        Section { lanes, lines }
    }

    /// What line `k` is and whether it's solid, given which lanes are open.
    fn line_kind(&self, k: usize, open: impl Fn(usize) -> bool) -> (Option<LineKind>, bool) {
        let n = self.lanes.len();
        if k == 0 || k == n {
            // None beyond an open shoulder: the edge line is on its inner side.
            let outer = if k == 0 { 0 } else { n - 1 };
            if self.lanes[outer].shoulder() && open(outer) {
                return (None, false);
            }
            return (Some(LineKind::Edge), true);
        }
        // Only the left one of lines lying on each other, and none on an edge.
        if !open(k - 1) {
            return (None, false);
        }
        let Some(b) = (k..n).find(|&i| open(i)) else {
            return (None, false);
        };
        let (left, right) = (&self.lanes[k - 1], &self.lanes[b]);
        if left.shoulder() || right.shoulder() {
            return (Some(LineKind::Edge), true);
        }
        let kind = if left.way != right.way {
            LineKind::Centre
        } else {
            LineKind::Between
        };
        // Beside a borrowed lane, only its tags count (the narrow road's own describe its
        // centre line, not the line to the pocket's lane).
        let solid = match (left.borrowed, right.borrowed) {
            (true, false) => left.keeps(true),
            (false, true) => right.keeps(false),
            _ => left.keeps(true) || right.keeps(false),
        };
        (Some(kind), solid)
    }

    /// The stretches along the road (sorted, end to end, from 0 to its length) within which
    /// the same lanes are open (so every line is the same kind and style).
    pub fn pieces(&self) -> Vec<(f32, f32)> {
        let mut breaks = vec![0.0, self.length];
        for lane in &self.lanes {
            for (e, ramp) in lane.ramps.iter().enumerate() {
                if let Some(l) = ramp.reach() {
                    breaks.push(if e == 0 { l } else { self.length - l });
                }
            }
        }
        breaks.retain(|b| (0.0..=self.length).contains(b));
        breaks.sort_by(f32::total_cmp);
        breaks.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        breaks.windows(2).map(|w| (w[0], w[1])).collect()
    }

    /// What line `k` is within a piece (`pieces`) that `along` lies inside.
    pub fn line_in_piece(&self, k: usize, along: f32) -> (Option<LineKind>, bool) {
        self.line_kind(k, |i| self.lanes[i].open(along, self.length) > 0.0)
    }

    /// The end (0 first point, 1 last) a lane's traffic drives towards.
    pub fn exit(way: Way) -> Option<usize> {
        match way {
            Way::Forward => Some(1),
            Way::Backward => Some(0),
            Way::Both => None,
        }
    }

    /// How far from `along` a lane driving `way` has to the junction it drives towards
    /// (through the roads running on, `beyond`).
    pub fn to_junction(&self, way: Way, along: f32) -> Option<f32> {
        Some(match Self::exit(way)? {
            0 => along + self.beyond[0],
            _ => self.length - along + self.beyond[1],
        })
    }
}

/// Carries the opening of lane `k` of road `r` at its end `e` (longer than the road) on
/// into the road its other end runs into, if that one has the same lanes that way and no
/// taper between: the road it went on into.
fn carry(roads: &[Road], layouts: &mut [Layout], r: usize, k: usize, e: usize) -> Option<usize> {
    let far = 1 - e;
    let (o, oe) = roads[r].runs_into[far]?;
    if roads[r].ends[far].1 > 0.0 || roads[o].ends[oe].1 > 0.0 {
        return None;
    }
    let spec = layouts[r].lanes[k];
    let way = spec.way;
    let theirs = match (way, far != oe) {
        (Way::Both, _) => return None,
        (w, true) => w,
        (Way::Forward, false) => Way::Backward,
        (Way::Backward, false) => Way::Forward,
    };
    let (mine, other) = (layouts[r].driving(way), layouts[o].driving(theirs));
    let i = mine.iter().position(|&j| j == k)?;
    if mine.len() != other.len() {
        return None;
    }
    let Ramp::Opens { length, from } = spec.ramps[e] else {
        return None;
    };
    let from = from + layouts[r].length;
    let target = &mut layouts[o].lanes[other[i]];
    if o == r || target.ramps[oe] != Ramp::None {
        return None;
    }
    target.ramps[oe] = Ramp::Opens { length, from };
    Some(o)
}

/// Makes the own lane `i` (of a direction's `list`) open over `ramp` from end `e`.
fn open_own(list: &mut [(LaneSpec, Option<usize>)], i: usize, e: usize, ramp: f32) {
    if let Some((spec, _)) = list.iter_mut().find(|(_, own)| *own == Some(i)) {
        spec.ramps[e] = Ramp::Opens {
            length: ramp,
            from: 0.0,
        };
    }
}

/// Per end of road `r` where no road runs on (`runs_into`): the road for cars that ends
/// there too and goes on straightest (within 45°), and its end.
pub(crate) fn straight_on(roads: &[Road], r: usize) -> [Option<(usize, usize)>; 2] {
    let road = &roads[r];
    let n = road.points.len();
    let end = |road: &Road, e: usize| {
        let n = road.points.len();
        let (p, q) = if e == 0 { (0, 1) } else { (n - 1, n - 2) };
        (
            road.points[p],
            (road.points[p] - road.points[q]).normalize_or_zero(),
        )
    };
    [0, 1].map(|e| {
        if road.runs_into[e].is_some() || n < 2 {
            return None;
        }
        let (at, out) = end(road, e);
        (road.meets.iter().map(|&o| o as usize))
            .filter(|&o| o != r && roads[o].for_cars() && !roads[o].raised)
            .flat_map(|o| [(o, 0), (o, 1)])
            .filter(|&(o, oe)| {
                roads[o].points.len() >= 2 && end(&roads[o], oe).0.distance(at) < 0.01
            })
            .map(|(o, oe)| ((o, oe), -end(&roads[o], oe).1.dot(out)))
            .filter(|&(_, cos)| cos > std::f32::consts::FRAC_1_SQRT_2)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(end, _)| end)
    })
}

/// Where the motorway carriageway `r`'s end `e` is a node other roads meet at too (no
/// `runs_into`: a ramp joins or leaves there), the carriageway the traffic goes on into
/// (or comes from) there, and its end: the bake tapers the narrower of the two into the
/// wider (`tools/bake/src/motorway.rs`, `goes_on`).
pub fn goes_on(roads: &[Road], r: usize, e: usize) -> Option<(usize, usize)> {
    let road = &roads[r];
    if !road.shoulder || road.runs_into[e].is_some() {
        return None;
    }
    let end = |road: &Road, e: usize| road.points[if e == 0 { 0 } else { road.points.len() - 1 }];
    // Traffic leaves at the last point along the points, the first against them.
    let leaves = |road: &Road, e: usize| (e == 1) == (road.oneway > 0);
    let at = end(road, e);
    (0..roads.len())
        .filter(|&o| o != r && roads[o].shoulder)
        .flat_map(|o| [(o, 0), (o, 1)])
        .find(|&(o, oe)| {
            end(&roads[o], oe).distance(at) < 0.01 && leaves(&roads[o], oe) != leaves(road, e)
        })
}

/// How far the roads running on from road `r`'s end `e` reach (m).
fn beyond(roads: &[Road], r: usize, e: usize) -> f32 {
    let (mut at, mut total) = ((r, e), 0.0);
    for _ in 0..CHAIN {
        let Some((o, oe)) = roads[at.0].runs_into[at.1] else {
            break;
        };
        if o == r {
            break;
        }
        let along = &roads[o].along;
        total += along[along.len() - 1];
        at = (o, 1 - oe);
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines with a kind (not lying on another) across a section: offset and kind.
    fn visible(section: &Section) -> Vec<(f32, LineKind)> {
        (section.lines.iter())
            .filter_map(|l| l.kind.map(|k| (l.offset, k)))
            .collect()
    }

    /// Every road's lines run on smoothly: along each road (0.5 m apart, a line moves at
    /// most 10 cm, more only as far as the road's own width changes: the bake's short
    /// tapers, and a one-way road opening a lane where a two-way road splits), and across
    /// every joint of roads running into each other the same lines lie
    /// in the same places (the edges apart by as much as the width steps there).
    #[test]
    fn lines_are_continuous_along_roads_and_across_joints() {
        let terrain = Terrain::baked();
        let layouts = Layouts::new(&terrain);
        let roads = &terrain.roads;
        let (mut joints, mut wrong) = (0, Vec::new());
        for (r, road) in roads.iter().enumerate().filter(|(_, r)| r.for_cars()) {
            let layout = layouts.get(r);
            let steps = (layout.length / 0.5).ceil().max(1.0) as usize;
            // A taper shorter than the bake's 30 m (on a carriageway piece under 60 m long,
            // half of it) fades its lane in over that: a lane's width over it a step.
            let shortest = (road.ends.iter())
                .map(|e| e.1)
                .filter(|&t| t > 0.0 && t < 29.9)
                .fold(f32::INFINITY, f32::min);
            let fading = if shortest.is_finite() {
                LANE * 0.5 / shortest
            } else {
                0.0
            };
            // A one-way road (not a carriageway) opening a lane where a two-way road splits
            // keeps its width: its line swings over by a lane's share (a smoothstep, steepest
            // 1.5 times the mean) over the opening, a little more than 10 cm a step.
            let opening = if road.oneway != 0 && !road.shoulder {
                (layout.lanes.iter())
                    .flat_map(|l| l.ramps)
                    .filter_map(|ramp| match ramp {
                        Ramp::Opens { length, .. } if length > 0.0 => Some(
                            road.width_at(0.0).max(road.width_at(layout.length)) * 0.75
                                / length.min(layout.length),
                        ),
                        _ => None,
                    })
                    .fold(0.0, f32::max)
            } else {
                0.0
            };
            let fading = fading.max(opening);
            let mut last: Option<(f32, Section)> = None;
            for k in 0..=steps {
                let along = layout.length * k as f32 / steps as f32;
                let here = layout.section(road, along);
                let width = road.width_at(along);
                if let Some((w, before)) = &last {
                    let allowed = 0.1 + (width - w).abs() + fading;
                    for (a, b) in before.lines.iter().zip(&here.lines) {
                        let step = (a.offset - b.offset).abs();
                        if step > allowed {
                            wrong.push(format!("road {r} at {along}: a line moved {step}"));
                            break;
                        }
                    }
                }
                last = Some((width, here));
            }
            for e in 0..2 {
                let Some((o, oe)) = road.runs_into[e] else {
                    continue;
                };
                let at = |l: &Layout, e: usize| if e == 0 { 0.0 } else { l.length };
                let mine = visible(&layout.section(road, at(layout, e)));
                let other = layouts.get(o);
                let mut theirs = visible(&other.section(&roads[o], at(other, oe)));
                if e == oe {
                    theirs.reverse();
                    theirs.iter_mut().for_each(|l| l.0 = -l.0);
                }
                // A single-lane road's centre line just ends.
                let single = |l: &Layout| l.lanes.len() == 1;
                if single(layout) || single(other) {
                    continue;
                }
                // A two-way road running on as a one-way one (a two-way motorway piece on the
                // Autobahn corridor, at (8428, -5521)): its centre line just ends.
                if (road.oneway == 0) != (roads[o].oneway == 0) {
                    continue;
                }
                let step = (road.width_at(at(layout, e)) - roads[o].width_at(at(other, oe))).abs();
                let kinds = |l: &[(f32, LineKind)]| l.iter().map(|l| l.1).collect::<Vec<_>>();
                let fits = kinds(&mine) == kinds(&theirs)
                    && mine.iter().zip(&theirs).all(|(a, b)| {
                        let allowed = if a.1 == LineKind::Edge {
                            step / 2.0 + 0.02
                        } else {
                            0.02
                        };
                        (a.0 - b.0).abs() <= allowed
                    });
                if !fits && r < o {
                    wrong.push(format!(
                        "road {r} end {e} into road {o} end {oe} ({:?}, {} lanes, {:?}): {mine:?} \
                         against {theirs:?}",
                        road.class, road.lanes, road.oneway
                    ));
                }
                joints += 1;
            }
        }
        assert!(
            wrong.is_empty(),
            "{} joints of {joints}:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
        assert!(joints > 1000, "{joints} joints");
    }

    /// The roads with lane tags have their lanes as tagged (their own, in order, each way)
    /// and all open at the junction they drive towards; on the B 279's pockets the centre line
    /// is solid and the line between the turn and the through lane dashed; no lane on a
    /// road with lane tags is narrower than 2.5 m where it's open all the way.
    #[test]
    fn tagged_lanes_are_as_tagged() {
        let terrain = Terrain::baked();
        let layouts = Layouts::new(&terrain);
        let (mut pockets, mut opening) = (0, 0);
        for (r, road) in terrain
            .roads
            .iter()
            .enumerate()
            .filter(|(_, r)| r.for_cars())
        {
            if road.forward.count == 0 && road.backward.count == 0 {
                continue;
            }
            let layout = layouts.get(r);
            for (way, tags) in [
                (Way::Forward, &road.forward),
                (Way::Backward, &road.backward),
            ] {
                if tags.count == 0 {
                    continue;
                }
                // As seen driving that way, from the left.
                let mut own: Vec<(usize, &LaneSpec)> = (layout.lanes.iter().enumerate())
                    .filter(|(_, l)| l.way == way && !l.borrowed && !l.shoulder())
                    .collect();
                if way == Way::Backward {
                    own.reverse();
                }
                let lanes: Vec<Lane> = own.iter().map(|(_, l)| l.lane).collect();
                assert_eq!(lanes, tags.lanes(), "road {r} {way:?}");
                let exit = Layout::exit(way).unwrap();
                let end = if exit == 0 { 0.0 } else { layout.length };
                let section = layout.section(road, end);
                // (Where a road runs on, the lane may still be opening on into it.)
                for (i, _) in own.iter().filter(|_| road.runs_into[exit].is_none()) {
                    assert!(
                        section.lanes[*i].open > 0.999,
                        "road {r} lane {i} at its exit"
                    );
                }
            }
            for (a, b) in layout.pieces() {
                let section = layout.section(road, (a + b) / 2.0);
                for (lane, at) in layout.lanes.iter().zip(&section.lanes) {
                    let full = lane.open((a + b) / 2.0, layout.length) > 0.999 && !lane.shoulder();
                    opening += usize::from(!full);
                    assert!(
                        !full || at.width >= 2.5,
                        "road {r}: a lane {} m wide",
                        at.width
                    );
                }
            }
            // A pocket: a turn lane and a through lane one way, one lane the other.
            let pocket = |w: &crate::terrain::Lanes| {
                let lanes = w.lanes();
                lanes.len() == 2
                    && lanes[0].turns == turn::LEFT
                    && lanes[0].change == LaneChange::NotLeft
            };
            if road.oneway == 0 && (pocket(&road.forward) || pocket(&road.backward)) {
                pockets += 1;
                let exit_end = if pocket(&road.forward) {
                    layout.length - 1.0
                } else {
                    1.0
                };
                let section = layout.section(road, exit_end);
                let kinds: Vec<(LineKind, bool)> = (section.lines.iter())
                    .filter_map(|l| l.kind.map(|k| (k, l.solid)))
                    .collect();
                let (centre, between) = ((LineKind::Centre, true), (LineKind::Between, false));
                let edge = (LineKind::Edge, true);
                let expected = if pocket(&road.forward) {
                    [edge, centre, between, edge]
                } else {
                    [edge, between, centre, edge]
                };
                assert_eq!(kinds, expected, "road {r}");
            }
        }
        assert!(
            pockets >= 20 && opening > 20,
            "{pockets} pockets, {opening} opening"
        );
    }

    /// The motorway's carriageways are as wide as their cross-section (the shoulder, or a
    /// merge or exit lane in its place), widen into a merge or exit lane over 30 m (half a
    /// shorter piece), and
    /// keep at least a metre off the other carriageway.
    #[test]
    fn the_carriageways_have_their_cross_section() {
        let terrain = Terrain::baked();
        let roads = &terrain.roads;
        let ways: Vec<usize> = (0..roads.len()).filter(|&r| roads[r].shoulder).collect();
        let (mut swapped, mut tapers, mut short) = (0, 0, 0);
        for &r in &ways {
            let road = &roads[r];
            assert!(
                road.class == RoadClass::Motorway && road.oneway != 0,
                "road {r}"
            );
            let n = f32::from(road.lanes.max(2));
            let width = STRIP + FIRST_LANE + LANE * (n - 1.0);
            let width = if road.in_shoulder {
                width
            } else {
                width + SHOULDER
            };
            assert!(
                (road.width - width).abs() < 0.01,
                "road {r}: {}",
                road.width
            );
            swapped += usize::from(road.in_shoulder);
            for e in 0..2 {
                let (wide, length) = road.ends[e];
                if length > 0.0 {
                    let (o, _) = road.runs_into[e].or_else(|| goes_on(roads, r, e)).unwrap();
                    assert!(roads[o].shoulder && (wide - roads[o].width).abs() < 0.01);
                    // 30 m, or half a shorter piece (the bake's `motorway::SWAP`).
                    let half = road.along.last().copied().unwrap_or(0.0) / 2.0;
                    let expected = half.min(30.0);
                    assert!(
                        (length - expected).abs() < 0.1,
                        "road {r}: a {length} m taper"
                    );
                    short += usize::from(expected < 30.0);
                    tapers += 1;
                }
            }
        }
        assert_eq!((ways.len(), swapped, tapers), (150, 56, 56));
        assert!(short <= 6, "{short} tapers shortened");
        // Every 5 m, the edge to the nearest edge of a carriageway the other way.
        let (mut least, mut at) = (f32::MAX, bevy::math::Vec2::ZERO);
        for &r in &ways {
            let road = &roads[r];
            let length = road.along[road.along.len() - 1];
            for k in 0..=(length / 5.0) as usize {
                let along = k as f32 * 5.0;
                let i = road
                    .along
                    .partition_point(|&a| a < along)
                    .min(road.points.len() - 1);
                let (p, half) = (road.points[i], road.width_at(along) / 2.0);
                for &o in ways.iter().filter(|&&o| o != r) {
                    let other = &roads[o];
                    let j = (0..other.points.len())
                        .min_by(|&a, &b| {
                            let d = |j: usize| other.points[j].distance_squared(p);
                            d(a).total_cmp(&d(b))
                        })
                        .unwrap();
                    let (a, b) = (
                        other.points[j.saturating_sub(1)],
                        other.points[(j + 1).min(other.points.len() - 1)],
                    );
                    let mine = road.points[(i + 1).min(road.points.len() - 1)]
                        - road.points[i.saturating_sub(1)];
                    let facing = (b - a).dot(mine) * f32::from(road.oneway * other.oneway);
                    if facing >= 0.0 {
                        continue;
                    }
                    let gap =
                        other.points[j].distance(p) - half - other.width_at(other.along[j]) / 2.0;
                    if gap < least {
                        (least, at) = (gap, p);
                    }
                }
            }
        }
        println!("carriageways {least} m apart at least, at {at}");
        // (0.97 m at (8022, -3310) on the Autobahn corridor, where the map's lines run
        // closer: in the backlog.)
        assert!(least > 0.95, "carriageways {least} m apart at {at}");
    }

    /// Each motorway carriageway's layout on its own is as in every road's.
    #[test]
    fn one_layout_is_as_all_on_the_motorway() {
        let terrain = Terrain::baked();
        let layouts = Layouts::new(&terrain);
        let mut count = 0;
        for (r, road) in terrain.roads.iter().enumerate() {
            if !road.shoulder {
                continue;
            }
            count += 1;
            let (one, all) = (Layouts::one(&terrain, r), layouts.get(r));
            assert_eq!(
                format!("{:?}", one),
                format!("{:?}", all),
                "road {r} on its own"
            );
        }
        assert!(count > 4, "{count} carriageways");
    }

    /// On the motorway the shoulder turns into the merge and exit lanes: wherever a
    /// carriageway widens into one, the swap lane opens as the shoulder closes (one
    /// smoothstep), every lane is as wide as the cross-section says as far as it's open (so
    /// the lanes fill the width exactly), and halfway the lines are the edges, the lane line
    /// and two lines either side of the half-open swap lane, the outer one the edge.
    #[test]
    fn the_shoulder_turns_into_merge_and_exit_lanes() {
        let terrain = Terrain::baked();
        let layouts = Layouts::new(&terrain);
        let (mut swaps, mut halfway) = (0, 0);
        for (r, road) in terrain.roads.iter().enumerate() {
            if !road.shoulder {
                continue;
            }
            let layout = layouts.get(r);
            let shoulders: Vec<usize> = (0..layout.lanes.len())
                .filter(|&k| layout.lanes[k].shoulder())
                .collect();
            let right = if road.oneway > 0 {
                layout.lanes.len() - 1
            } else {
                0
            };
            assert_eq!(shoulders, [right], "road {r}: its shoulder on the right");
            let swap: Vec<usize> = (0..layout.lanes.len())
                .filter(|&k| layout.lanes[k].kind == Kind::Swap)
                .collect();
            swaps += swap.len();
            // R sets cars down in the shoulder's place: the middle of whichever of the
            // shoulder and the swap lane is open, between them halfway.
            let middle = layout.length / 2.0;
            let section = layout.section(road, middle);
            let place = layout.shoulder_place(road, middle).unwrap();
            let open: Vec<usize> = (swap.iter().chain([&right]))
                .copied()
                .filter(|&k| section.lanes[k].open > 0.999)
                .collect();
            if let [k] = open[..] {
                assert!(
                    (section.lanes[k].middle - place).abs() < 0.01,
                    "road {r}: the open lane's middle at {}, R at {place}",
                    section.lanes[k].middle
                );
            }
            let edge = section.lines[if road.oneway > 0 { right + 1 } else { 0 }].offset;
            assert!(
                place * edge > 0.0 && (edge - place).abs() < (LANE + SHOULDER) / 2.0,
                "road {r}: R at {place}, the edge at {edge}"
            );
            let steps = (layout.length / 0.5).ceil() as usize;
            for k in 0..=steps {
                let along = layout.length * k as f32 / steps as f32;
                let section = layout.section(road, along);
                for (spec, lane) in layout.lanes.iter().zip(&section.lanes) {
                    let wanted = spec.width * lane.open;
                    assert!(
                        (lane.width - wanted).abs() < 0.02,
                        "road {r} at {along}: a lane {} m wide, not {wanted}",
                        lane.width
                    );
                }
                let open = |k: usize| section.lanes[k].open;
                let swapped: f32 = swap.iter().map(|&k| open(k)).sum();
                assert!(
                    (swapped + open(right) - 1.0).abs() < 1e-3,
                    "road {r} at {along}: the swap lanes {swapped} open, the shoulder {}",
                    open(right)
                );
                if road.in_shoulder {
                    assert!(
                        open(right) < 1e-3,
                        "road {r}: a shoulder beside its merge lane"
                    );
                }
                if (0.4..0.6).contains(&swapped) {
                    halfway += 1;
                    let kinds: Vec<LineKind> = visible(&section).iter().map(|l| l.1).collect();
                    use LineKind::*;
                    assert_eq!(
                        kinds,
                        [Edge, Between, Between, Edge,],
                        "road {r} at {along}"
                    );
                    let edges: Vec<f32> = (section.lines.iter())
                        .filter(|l| l.kind == Some(Edge))
                        .map(|l| l.offset)
                        .collect();
                    let half = road.width_at(along) / 2.0;
                    let inner = if road.oneway > 0 { edges[1] } else { -edges[0] };
                    let shoulder = section.lanes[right].width;
                    assert!(
                        (half - inner - shoulder).abs() < 0.01,
                        "road {r} at {along}"
                    );
                }
            }
        }
        assert!(
            swaps >= 9 && halfway >= 9 * 3,
            "{swaps} swap lanes, {halfway} halfway"
        );
    }

    /// A narrow road tapering into a pocket: its edges stay at its edges, its centre line
    /// shifts over the taper, and the turn lane opens from nothing between them.
    #[test]
    fn a_taper_opens_the_turn_lane() {
        let terrain = Terrain::baked();
        let layouts = Layouts::new(&terrain);
        let roads = &terrain.roads;
        let mut seen = 0;
        for (r, road) in roads.iter().enumerate() {
            for e in 0..2 {
                let (end_width, taper) = road.ends[e];
                if taper <= 0.0 || road.lanes >= 3 || road.oneway != 0 {
                    continue;
                }
                let layout = layouts.get(r);
                let Some(t) =
                    (layout.lanes.iter()).position(|l| l.borrowed && l.ramps[e] != Ramp::None)
                else {
                    continue;
                };
                let at = |from_end: f32| {
                    if e == 0 {
                        from_end
                    } else {
                        layout.length - from_end
                    }
                };
                let (far, near) = (
                    layout.section(road, at(taper)),
                    layout.section(road, at(0.0)),
                );
                assert!(far.lanes[t].width < 1e-3, "road {r}");
                assert!(
                    (near.lanes[t].width - end_width / 3.0).abs() < 0.01,
                    "road {r}"
                );
                let n = layout.lanes.len();
                for (s, along) in [(&far, at(taper)), (&near, at(0.0))] {
                    let half = road.width_at(along) / 2.0;
                    assert!((s.lines[0].offset + half).abs() < 1e-3, "road {r}");
                    assert!((s.lines[n].offset - half).abs() < 1e-3, "road {r}");
                }
                // The centre line moved by a lane's width less the narrow road's half.
                let c = layout.centre().unwrap();
                let moved = (near.lines[c].offset - far.lines[c].offset).abs();
                assert!(moved > 1.0, "road {r}: the centre line moved {moved}");
                seen += 1;
            }
        }
        assert!(seen >= 15, "{seen} tapers");
    }
}

/// The motorway as it lies in the map, for planning its cross-section: prints each
/// carriageway (lanes, width, length, where it runs on), the distance from its centreline
/// to the other carriageway's (min, median), which roads join at its 3-lane stretches'
/// ends, bridges over and under it, and houses, trees and fences near its edge.
#[cfg(test)]
mod survey {
    use super::*;
    use bevy::prelude::Vec2;

    /// Distance from `p` to road `road`'s centreline, and its direction there.
    fn to_line(road: &Road, p: Vec2) -> (f32, Vec2) {
        let mut best = (f32::MAX, Vec2::X);
        for w in road.points.windows(2) {
            let d = w[1] - w[0];
            let t = ((p - w[0]).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0);
            let dist = p.distance(w[0] + d * t);
            if dist < best.0 {
                best = (dist, d.normalize_or_zero());
            }
        }
        best
    }

    #[test]
    #[ignore]
    fn motorway_survey() {
        let terrain = Terrain::baked();
        let roads = &terrain.roads;
        let frame = terrain.frame.expect("Gerach has its frame");
        let geo = |p: Vec2| {
            let (lat, lon) = frame.to_geo((p.x as f64, p.y as f64));
            format!("({lat:.5}, {lon:.5}) [{:.0}, {:.0}]", p.x, p.y)
        };
        let carriageway = |road: &Road| {
            road.class == RoadClass::Motorway && road.oneway != 0 && road.lanes >= 2 && !road.raised
        };
        let ways: Vec<usize> = (0..roads.len())
            .filter(|&r| carriageway(&roads[r]))
            .collect();
        let describe = |r: usize| {
            let road = &roads[r];
            format!(
                "#{r} {:?} {:.1} m lanes {} oneway {} {}",
                road.class,
                road.width,
                road.lanes,
                road.oneway,
                if road.for_cars() { "" } else { "(path)" }
            )
        };
        println!("{} carriageway roads", ways.len());
        let mut all_gaps = Vec::new();
        for &r in &ways {
            let road = &roads[r];
            let length = road.along[road.along.len() - 1];
            let lanes = |l: &crate::terrain::Lanes| {
                (l.lanes().iter())
                    .map(|l| format!("{}/{:?}", l.turns, l.change))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            // The other carriageway: the nearest motorway way going the other way.
            let mut gaps = Vec::new();
            let mut along = 0.0;
            while along <= length {
                let i = road
                    .along
                    .partition_point(|&a| a < along)
                    .min(road.points.len() - 1);
                let j = i.max(1);
                let p = road.points[i];
                let dir = (road.points[j] - road.points[j - 1]).normalize_or_zero()
                    * f32::from(road.oneway);
                let other = (ways.iter())
                    .filter(|&&o| o != r)
                    .map(|&o| {
                        let (d, odir) = to_line(&roads[o], p);
                        (d, odir * f32::from(roads[o].oneway))
                    })
                    .filter(|(_, odir)| odir.dot(dir) < -0.7)
                    .map(|(d, _)| d)
                    .fold(f32::MAX, f32::min);
                if other < 60.0 {
                    gaps.push(other);
                }
                along += 5.0;
            }
            gaps.sort_by(f32::total_cmp);
            let (min, median) = if gaps.is_empty() {
                (f32::NAN, f32::NAN)
            } else {
                (gaps[0], gaps[gaps.len() / 2])
            };
            all_gaps.extend(gaps.iter().copied());
            println!(
                "{} {:.0} m{} from {} to {}; ends {:?} runs_into {:?}; lanes [{}] [{}]; \
                 to the other carriageway min {min:.1} median {median:.1}",
                describe(r),
                length,
                if road.bridge { " bridge" } else { "" },
                geo(road.points[0]),
                geo(road.points[road.points.len() - 1]),
                road.ends,
                road.runs_into,
                lanes(&road.forward),
                lanes(&road.backward),
            );
            if road.lanes >= 3 {
                for e in 0..2 {
                    let at = road.points[if e == 0 { 0 } else { road.points.len() - 1 }];
                    let joins: Vec<String> = (0..roads.len())
                        .filter(|&o| o != r && roads[o].for_cars())
                        .filter(|&o| roads[o].points.iter().any(|q| q.distance(at) < 0.05))
                        .map(describe)
                        .collect();
                    println!("    end {e} meets: {}", joins.join("; "));
                }
            }
        }
        all_gaps.sort_by(f32::total_cmp);
        let pct = |q: f32| all_gaps[((all_gaps.len() - 1) as f32 * q) as usize];
        println!(
            "centreline to the other carriageway's: min {:.1}, 5 % {:.1}, median {:.1}, 95 % {:.1}",
            pct(0.0),
            pct(0.05),
            pct(0.5),
            pct(0.95)
        );
        // Bridges over and under: a bridge road crossing a carriageway within its width
        // (or a carriageway's bridge crossing a road).
        for (o, other) in roads.iter().enumerate() {
            if ways.contains(&o) || other.raised {
                continue;
            }
            for &r in &ways {
                let road = &roads[r];
                if !(road.bridge || other.bridge) {
                    continue;
                }
                let hit = other
                    .points
                    .iter()
                    .find(|&&p| to_line(road, p).0 < road.width / 2.0);
                if let Some(&p) = hit {
                    let what = if road.bridge { "under" } else { "over" };
                    println!("bridge: {} {what} #{r} at {}", describe(o), geo(p));
                }
            }
        }
        // Near the edge: houses, trees, fences within 8 m of today's edge (and how near).
        let near = |p: Vec2| {
            (ways.iter())
                .map(|&r| (to_line(&roads[r], p).0 - roads[r].width / 2.0, r))
                .fold((f32::MAX, 0), |a, b| if b.0 < a.0 { b } else { a })
        };
        for b in &terrain.buildings {
            let (d, r) = b
                .outline
                .iter()
                .map(|&p| near(p))
                .fold((f32::MAX, 0), |a, b| if b.0 < a.0 { b } else { a });
            if d < 8.0 {
                println!(
                    "house {} {:.1} m off #{r}'s edge at {}",
                    b.id,
                    d,
                    geo(b.outline[0])
                );
            }
        }
        let mut plants = Vec::new();
        for p in &terrain.plants {
            let (d, r) = near(p.at);
            if d < 8.0 {
                plants.push(d);
                if d < 4.0 {
                    println!(
                        "plant {:?} {:.1} m off #{r}'s edge at {}",
                        p.kind,
                        d,
                        geo(p.at)
                    );
                }
            }
        }
        plants.sort_by(f32::total_cmp);
        println!(
            "{} plants within 8 m of the edge: {plants:.1?}",
            plants.len()
        );
        for f in &terrain.fences {
            let mut best = ((f32::MAX, 0), Vec2::ZERO);
            for &p in &f.points {
                if near(p).0 < best.0.0 {
                    best = (near(p), p);
                }
            }
            let ((d, r), p) = best;
            if d < 8.0 {
                println!(
                    "fence {:?} {:.1} m off #{r}'s edge at {}",
                    f.kind,
                    d,
                    geo(p)
                );
            }
        }
    }
}
