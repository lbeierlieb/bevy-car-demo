//! The roads as the map file has them: a road's kind and class, its lanes, cycle lanes,
//! signals, stop lines and zebras, the `Road` itself, and what's worked out between
//! roads once they're read (which is drawn over which, where their ends join, which
//! meet).

use bevy::prelude::*;

use crate::physics::surface::Surface;
use crate::relief::{Feature, Waves};

/// A road's surface, or a waterway (numbered as in the baked file).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoadKind {
    Asphalt,
    Gravel,
    Water,
    Cobbles,
    Dirt,
    /// A sidewalk's concrete slabs.
    Slabs,
    /// A cycle track's red asphalt.
    Track,
    /// A railway's track bed (a path: see "Railway" in `src/rail/CLAUDE.md`).
    Ballast,
}

impl RoadKind {
    /// Bottom to top, as the map draws them.
    pub const ALL: [RoadKind; 8] = [
        RoadKind::Water,
        RoadKind::Ballast,
        RoadKind::Dirt,
        RoadKind::Gravel,
        RoadKind::Slabs,
        RoadKind::Track,
        RoadKind::Cobbles,
        RoadKind::Asphalt,
    ];

    /// The kind a baked file's byte stands for, if any.
    pub(super) fn from_byte(byte: u8) -> Option<Self> {
        [
            RoadKind::Asphalt,
            RoadKind::Gravel,
            RoadKind::Water,
            RoadKind::Cobbles,
            RoadKind::Dirt,
            RoadKind::Slabs,
            RoadKind::Track,
            RoadKind::Ballast,
        ]
        .get(usize::from(byte))
        .copied()
    }

    /// Its place in `ALL`: where roads overlap, the higher one is drawn (see `outranks`).
    fn rank(self) -> usize {
        RoadKind::ALL.iter().position(|&k| k == self).unwrap()
    }

    /// Asphalt or stones.
    pub fn paved(self) -> bool {
        matches!(
            self,
            RoadKind::Asphalt | RoadKind::Cobbles | RoadKind::Slabs | RoadKind::Track
        )
    }

    pub fn surface(self) -> Surface {
        match self {
            RoadKind::Asphalt | RoadKind::Track => Surface::Asphalt,
            // Slabs grip as stones do.
            RoadKind::Cobbles | RoadKind::Slabs => Surface::Cobbles,
            RoadKind::Gravel | RoadKind::Ballast => Surface::Gravel,
            RoadKind::Dirt => Surface::Dirt,
            RoadKind::Water => Surface::Water,
        }
    }

    /// How far the ribbon is drawn above the road's surface, so where roads overlap the
    /// better one shows (m).
    pub(crate) fn lift(self) -> f32 {
        match self {
            RoadKind::Asphalt => 0.012,
            RoadKind::Cobbles => 0.009,
            RoadKind::Slabs | RoadKind::Track => 0.008,
            RoadKind::Gravel => 0.006,
            RoadKind::Dirt => 0.003,
            RoadKind::Ballast => 0.002,
            // (Never drawn as a ribbon: see `water_mesh`.)
            RoadKind::Water => 0.0,
        }
    }

    /// Vertex colour of the ribbon (linear).
    pub fn color(self) -> [f32; 4] {
        match self {
            RoadKind::Asphalt => [0.125, 0.129, 0.137, 1.0],
            RoadKind::Cobbles => [0.19, 0.182, 0.177, 1.0],
            RoadKind::Gravel => [0.28, 0.258, 0.222, 1.0],
            RoadKind::Dirt => [0.28, 0.225, 0.17, 1.0],
            RoadKind::Water => [0.22, 0.42, 0.58, 1.0],
            RoadKind::Slabs => [0.24, 0.237, 0.231, 1.0],
            RoadKind::Track => [0.42, 0.16, 0.13, 1.0],
            RoadKind::Ballast => [0.40, 0.38, 0.35, 1.0],
        }
    }
}

/// A road's class, from OSM's `highway` (links are their road's class): what its
/// markings follow (`markings.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RoadClass {
    Motorway,
    Trunk,
    Primary,
    Secondary,
    Tertiary,
    Unclassified,
    Residential,
    LivingStreet,
    Service,
    Track,
    /// Paths, sidewalks, waterways and anything else.
    Other,
}

impl RoadClass {
    /// The class a baked file's byte stands for, if any.
    pub(super) fn from_byte(byte: u8) -> Option<Self> {
        use RoadClass::*;
        [
            Motorway,
            Trunk,
            Primary,
            Secondary,
            Tertiary,
            Unclassified,
            Residential,
            LivingStreet,
            Service,
            Track,
            Other,
        ]
        .get(usize::from(byte))
        .copied()
    }
}

/// The most lanes one way a road has (more are left out by the bake).
pub const MOST_LANES: usize = 8;

/// A road's lanes one way, from OSM's `lanes:forward`/`lanes:backward` (or a one-way
/// road's `lanes`), `turn:lanes*` and `change:lanes*`: how many (0: untagged, then today's
/// rules from `Road::lanes` apply) and per lane, from left to right as seen driving that
/// way, its turns and whether its lines may be crossed.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Lanes {
    pub count: u8,
    pub(super) lanes: [Lane; MOST_LANES],
}

impl Lanes {
    /// The lanes from left to right as seen driving that way.
    pub fn lanes(&self) -> &[Lane] {
        &self.lanes[..usize::from(self.count)]
    }
}

/// One lane of a road (see `Lanes`).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Lane {
    /// Where it goes: `turn` bits (0: untagged).
    pub turns: u8,
    pub change: LaneChange,
}

/// A lane's turns as bits (`turn:lanes`; slight and sharp turns count as left and right).
/// `NONE`: tagged without a turn (no arrow).
pub mod turn {
    pub const LEFT: u8 = 1;
    pub const THROUGH: u8 = 2;
    pub const RIGHT: u8 = 4;
    pub const REVERSE: u8 = 8;
    pub const MERGE_TO_LEFT: u8 = 16;
    pub const MERGE_TO_RIGHT: u8 = 32;
    pub const NONE: u8 = 64;
    pub const ALL: u8 = 127;
}

/// A cycle lane along one side of a road (`cycleway*=lane`), painted only: traffic keeps
/// to its lanes.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum CycleLane {
    #[default]
    None,
    /// A "Schutzstreifen": cars may use it when they must (a narrow dashed line).
    Advisory,
    /// A "Radfahrstreifen" (`:lane=exclusive`): a broad solid line.
    Exclusive,
}

impl CycleLane {
    pub(super) fn from_bits(bits: u8) -> Option<Self> {
        [Self::None, Self::Advisory, Self::Exclusive]
            .get(usize::from(bits))
            .copied()
    }
}

/// Whether one may cross a lane's lines (`change:lanes`).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum LaneChange {
    #[default]
    Untagged,
    Yes,
    /// Not over its left line.
    NotLeft,
    /// Not over its right line.
    NotRight,
    No,
}

impl LaneChange {
    pub(super) fn from_byte(byte: u8) -> Option<Self> {
        use LaneChange::*;
        [Untagged, Yes, NotLeft, NotRight, No]
            .get(usize::from(byte))
            .copied()
    }
}

/// Traffic signals on a road (from a node of its way tagged `highway=traffic_signals` or
/// `crossing=traffic_signals`; the traffic's lights, `traffic::lights`).
#[derive(Clone, Debug)]
pub struct Signals {
    pub road: usize,
    /// How far along the road (m).
    pub along: f32,
}

/// A stop or give-way line across a road (from a node of its way tagged so).
#[derive(Clone, Debug)]
pub struct JunctionLine {
    pub road: usize,
    /// How far along the road (m).
    pub along: f32,
    pub stop: bool,
}

/// A zebra crossing on a road (from a node of its way tagged so).
#[derive(Clone, Debug)]
pub struct Zebra {
    pub road: usize,
    /// How far along the road (m).
    pub along: f32,
}

/// How a road's surface lies at one of its points, as the bake worked it out
/// (`tools/bake/src/junctions.rs`): a road coming to another takes the other's slope there and
/// leaves the surface to it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lie {
    /// Rising to the right as seen along the points, on top of the crown (in
    /// `format::BANK`s a metre).
    pub(super) bank: i16,
    /// How much of its crown it has, and how much it counts in the blend where roads overlap
    /// (of 255).
    pub(super) crown: u8,
    pub(super) share: u8,
}

/// A road's cross slope, how much crown it has and its share in the blend, between points.
pub(super) struct Lying {
    pub bank: f32,
    pub crown: f32,
    pub share: f32,
}

#[derive(Clone)]
pub struct Road {
    pub kind: RoadKind,
    pub class: RoadClass,
    /// OSM's `lanes` (0: untagged).
    pub lanes: u8,
    /// One way: 0 no, 1 along its points, −1 against them.
    pub oneway: i8,
    /// The width but at tapered ends (see `ends`, `width_at`).
    pub width: f32,
    pub bridge: bool,
    /// A path (footway, cycleway, forest path, pedestrian street): a surface like any
    /// road's, but not a road for cars (traffic, R, AI drivers and shops keep off it, see
    /// `for_cars`).
    pub path: bool,
    /// A sidewalk or cycle track (a path): raised by a kerb beside its road, its ground
    /// is its own wherever it covers a point (see `ground_and_roads`); it always runs
    /// with its road on its left.
    pub raised: bool,
    /// Its left edge is a kerb: bevelled (`KERB_BEVEL`), drawn with a kerb face.
    pub kerbed: bool,
    /// A carriageway of the motorway: a hard shoulder on its right as driven, part of its
    /// width (see `lanes.rs`)...
    pub shoulder: bool,
    /// ...but its rightmost lane is a merge or exit lane in the shoulder's place.
    pub in_shoulder: bool,
    /// A roundabout's ring (`junction=roundabout` or `circular`; one way unless tagged
    /// otherwise, in the bake).
    pub roundabout: bool,
    /// A parking aisle (`service=parking_aisle`): flat, and not for traffic (see
    /// "Parking lots" in `src/editor/CLAUDE.md`).
    pub aisle: bool,
    /// Its cycle lanes, left and right as seen along its points.
    pub cycle: [CycleLane; 2],
    /// Per end (first point, last point): the width there and the length it tapers to
    /// `width` over (0: no taper), where the road runs on into a wider one.
    pub ends: [(f32, f32); 2],
    /// The lanes going along its points and against them (see `Lanes`).
    pub forward: Lanes,
    pub backward: Lanes,
    /// Per end (first point, last point): the road and which of its ends (0 first, 1 last)
    /// it runs on into, where those two are the only roads there (on the ground or not,
    /// both paths or neither). Every tapered end has one: the wider road.
    pub runs_into: [Option<(usize, usize)>; 2],
    /// Per end: the direction (first point to last) its ribbon ends square to, where it
    /// meets another road's end at an angle (halfway between the two), so no wedge opens
    /// between them on the outside of the bend.
    pub(super) joins: [Option<Vec2>; 2],
    /// Per end: where the node it starts from is, if beside it (a one-way road starting on a
    /// two-way road's lane, `node`).
    pub(crate) joints: [Option<Vec2>; 2],
    /// The other roads on the ground it shares a point with (sorted): they blend into each
    /// other near where they meet (`JOIN_REACH`).
    pub(crate) meets: Vec<u32>,
    /// The surface falls this much per metre from the middle to the edges.
    pub crown: f32,
    /// Centreline in the xz plane (x east, z south), about a metre apart.
    pub points: Vec<Vec2>,
    /// The centreline's height at each point (waterways: their water's surface).
    pub heights: Vec<f32>,
    /// How its surface lies at each point.
    pub(super) lies: Vec<Lie>,
    /// Distance along the road to each point.
    pub(crate) along: Vec<f32>,
    /// How uneven its surface is (ISO 8608's displacement spectrum at 0.1 cycles per
    /// metre, in 10⁻⁶ m³: class A is 16), and that unevenness.
    pub roughness: f32,
    pub(super) waves: Waves,
    /// Speed bumps and potholes, by how far along the road they are.
    pub features: Vec<Feature>,
    /// Its runs of segments in parking lots (first, how many, the lot's kind): there it's the
    /// lot's surface, drawn and driven (`lots::lay_roads`).
    pub(super) in_lots: Vec<(u32, u32, RoadKind)>,
}

impl Road {
    /// Where point `i` is on the network: the point, but where the road starts beside its
    /// node (`joints`) the node. Whatever asks which roads meet compares these.
    pub fn node(&self, i: usize) -> Vec2 {
        let joint = match i {
            0 => self.joints[0],
            i if i + 1 == self.points.len() => self.joints[1],
            _ => None,
        };
        joint.unwrap_or(self.points[i])
    }

    /// What segment `i` is of: the road's kind, in a parking lot the lot's.
    #[inline]
    pub fn kind_at(&self, i: usize) -> RoadKind {
        let i = i as u32;
        (self.in_lots.iter())
            .find(|&&(first, count, _)| first <= i && i < first + count)
            .map_or(self.kind, |&(.., kind)| kind)
    }

    /// How it lies `t` (0 to 1) along segment `i`.
    #[inline]
    pub(super) fn lying(&self, i: usize, t: f32) -> Lying {
        let (a, b) = (self.lies[i], self.lies[i + 1]);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Lying {
            bank: mix(f32::from(a.bank), f32::from(b.bank)) * super::format::BANK as f32,
            crown: mix(f32::from(a.crown), f32::from(b.crown)) * (1.0 / 255.0),
            share: mix(f32::from(a.share), f32::from(b.share)) * (1.0 / 255.0),
        }
    }

    /// How a road that comes to no other lies (`along`: its points' distances along it): its
    /// share small at its ends, as the bake's.
    #[cfg(test)]
    pub(super) fn lying_plain(along: &[f32]) -> Vec<Lie> {
        let total = along[along.len() - 1];
        (along.iter())
            .map(|&s| Lie {
                bank: 0,
                crown: 255,
                share: ((s.min(total - s) / 3.0).clamp(0.02, 1.0) * 255.0).round() as u8,
            })
            .collect()
    }

    /// The width `along` metres from the first point: `width`, widened towards each
    /// tapered end's width with a smoothstep (as the bake's `Road::width_at`).
    pub fn width_at(&self, along: f32) -> f32 {
        let total = self.along[self.along.len() - 1];
        let mut width = self.width;
        for (&(end, length), from_end) in self.ends.iter().zip([along, total - along]) {
            if length > 0.0 {
                let t = (1.0 - from_end / length).clamp(0.0, 1.0);
                width += (end - self.width) * t * t * (3.0 - 2.0 * t);
            }
        }
        width
    }

    /// The point `along` metres along its centreline.
    pub fn point_at(&self, along: f32) -> Vec2 {
        let (points, at) = (&self.points, &self.along);
        let i = at
            .partition_point(|&a| a <= along)
            .clamp(1, points.len() - 1);
        let span = (at[i] - at[i - 1]).max(1e-6);
        points[i - 1].lerp(points[i], ((along - at[i - 1]) / span).clamp(0.0, 1.0))
    }

    /// The point of segment `i` nearest `p`, and how far along the road it is (m from the
    /// first point; `width_at` takes it). Reckoned on the segment's length squared, as the
    /// clearances have always had it (`Gathered::road` reckons otherwise: keep them apart).
    pub(super) fn nearest_on(&self, i: usize, p: Vec2) -> (Vec2, f32) {
        let (a, b) = (self.points[i], self.points[i + 1]);
        let length = a.distance(b).max(1e-6);
        let t = ((p - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
        (a.lerp(b, t), self.along[i] + t * length)
    }

    /// Half the most `width_at` can be anywhere (both ends' tapers added, as on a road
    /// short enough for them to overlap).
    pub(super) fn half_width_most(&self) -> f32 {
        let wider = self.ends.iter().map(|e| (e.0 - self.width).max(0.0));
        (self.width + wider.sum::<f32>()) / 2.0
    }

    /// A road for cars: not a waterway or a path. Only these carry traffic, AI drivers'
    /// lines, a car put back on the road (R) and the shops' markers.
    pub fn for_cars(&self) -> bool {
        self.kind != RoadKind::Water && !self.path
    }

    /// A railway's track (its bed; a path too).
    pub fn rail(&self) -> bool {
        self.kind == RoadKind::Ballast
    }

    /// The widest the road gets.
    pub fn widest(&self) -> f32 {
        self.ends.iter().fold(self.width, |w, e| w.max(e.0))
    }

    /// The unevenness and the features at `along` metres along and `right` of the
    /// centreline, `margin` inside the edge: height, and slope along and rightward.
    /// At the edge and beyond (`margin` at most 0) the unevenness has faded out: its
    /// waves aren't summed (they'd give zeros, perhaps negative ones, which change
    /// nothing added to the road's height and slope).
    pub(super) fn relief(&self, along: f32, right: f32, margin: f32) -> (f32, Vec2) {
        let (mut height, mut slope) = if margin > 0.0 {
            self.waves.at(along, right, margin)
        } else {
            (0.0, Vec2::ZERO)
        };
        for feature in &self.features {
            let (h, s) = feature.at(along, right);
            height += h;
            slope += s;
        }
        (height, slope)
    }

    /// `relief`'s height alone, to the bit (`Waves::height`), for lookups without the
    /// ground's slope.
    pub(super) fn relief_height(&self, along: f32, right: f32, margin: f32) -> f32 {
        let mut height = if margin > 0.0 {
            self.waves.height(along, right, margin)
        } else {
            0.0
        };
        for feature in &self.features {
            height += feature.at(along, right).0;
        }
        height
    }

    /// `relief` as it was (see `ground_before`).
    #[cfg(test)]
    pub(super) fn relief_before(&self, along: f32, right: f32, margin: f32) -> (f32, Vec2) {
        let (mut height, mut slope) = self.waves.at_before(along, right, margin);
        for feature in &self.features {
            let (h, s) = feature.at(along, right);
            height += h;
            slope += s;
        }
        (height, slope)
    }

    /// Whether a feature reaches within `distance` of `along`.
    pub(super) fn feature_near(&self, along: f32, distance: f32) -> bool {
        self.features
            .iter()
            .any(|f| (f.along - along).abs() < f.reach() + distance)
    }
}

/// Whether road `a` is drawn over road `b` where they overlap (and its surface is the one
/// under the wheels): the better kind, else the wider one, else the later one.
pub(super) fn outranks(roads: &[Road], a: usize, b: usize) -> bool {
    let key = |r: usize| (!roads[r].path, roads[r].kind.rank(), roads[r].width, r);
    key(a) > key(b)
}

/// Sets each road's `meets`:the roads on the ground (not bridges or waterways) it shares
/// a point with (a junction).
pub(super) fn find_meetings(roads: &mut [Road]) {
    let on_ground = |road: &Road| !road.bridge && !road.raised && road.kind != RoadKind::Water;
    let mut at: std::collections::HashMap<IVec2, Vec<u32>> = Default::default();
    for (r, road) in roads.iter().enumerate().filter(|(_, road)| on_ground(road)) {
        for i in 0..road.points.len() {
            at.entry((road.node(i) * 100.0).round().as_ivec2())
                .or_default()
                .push(r as u32);
        }
    }
    let mut meets = vec![Vec::new(); roads.len()];
    for there in at.values().filter(|there| there.len() > 1) {
        for &a in there {
            meets[a as usize].extend(there.iter().filter(|&&b| b != a));
        }
    }
    for (road, mut meets) in roads.iter_mut().zip(meets) {
        meets.sort_unstable();
        meets.dedup();
        road.meets = meets;
    }
}

/// Where roads on the same level (not waterways) end at one point, sets the `joins` there
/// of the two running on into each other most straight (bending less than a right angle;
/// where more end there, as wide as each other there) to the direction halfway between
/// theirs. (Any others ending there end square, under the better roads:
/// `Strip::covered`.) A road starting beside the node, on another's lane (`Road::joints`),
/// ends on that one's line across.
pub(super) fn join_ends(roads: &mut [Road]) {
    // A road's end: (road, 0 for its first point or 1 for its last).
    type End = (usize, usize);
    let mut at: std::collections::HashMap<IVec2, Vec<End>> = Default::default();
    for (r, road) in roads.iter().enumerate() {
        if road.kind == RoadKind::Water {
            continue;
        }
        let n = road.points.len();
        for (end, i) in [(0, 0), (1, n - 1)] {
            let key = (road.node(i) * 100.0).round().as_ivec2();
            at.entry(key).or_default().push((r, end));
        }
    }
    // A road's direction at an end, pointing along it from first to last.
    let direction = |road: &Road, end: usize| {
        let p = &road.points;
        let n = p.len();
        match end {
            0 => (p[1] - p[0]).normalize_or_zero(),
            _ => (p[n - 1] - p[n - 2]).normalize_or_zero(),
        }
    };
    // Sorted, so the same map always joins the same way.
    let mut meetings: Vec<Vec<End>> = at.into_values().filter(|m| m.len() >= 2).collect();
    meetings.sort_unstable();
    for meeting in meetings {
        // Per pair: both directions as running from the first into the second.
        let mut best: Option<(End, End, Vec2, Vec2)> = None;
        for (k, &(a, ea)) in meeting.iter().enumerate() {
            for &(b, eb) in &meeting[k + 1..] {
                if roads[a].joints[ea].or(roads[b].joints[eb]).is_some() {
                    continue;
                }
                let (wa, wb) = (roads[a].ends[ea].0, roads[b].ends[eb].0);
                let alike = meeting.len() == 2 || (wa - wb).abs() < 0.01;
                let unlike = roads[a].bridge != roads[b].bridge || roads[a].path != roads[b].path;
                if a == b || unlike || !alike {
                    continue;
                }
                let into = |road: usize, end: usize| {
                    let d = direction(&roads[road], end);
                    if (road == a) == (end == 1) { d } else { -d }
                };
                let (da, db) = (into(a, ea), into(b, eb));
                if best.is_none_or(|(_, _, ba, bb)| da.dot(db) > ba.dot(bb)) {
                    best = Some(((a, ea), (b, eb), da, db));
                }
            }
        }
        if let Some(((a, ea), (b, eb), da, db)) = best {
            let mean = (da + db).normalize_or_zero();
            // Only bends gentler than a right angle.
            if mean != Vec2::ZERO && da.dot(db) >= 0.0 {
                roads[a].joins[ea] = Some(if ea == 1 { mean } else { -mean });
                roads[b].joins[eb] = Some(if eb == 0 { mean } else { -mean });
            }
        }
        for &(r, e) in &meeting {
            if roads[r].joints[e].is_none() {
                continue;
            }
            let own = direction(&roads[r], e);
            let out = if e == 0 { own } else { -own };
            // The one it goes on from: most straight behind it.
            let behind = (meeting.iter())
                .filter(|&&(b, eb)| b != r && roads[b].joints[eb].is_none())
                .map(|&(b, eb)| {
                    let along = roads[b].joins[eb].unwrap_or_else(|| direction(&roads[b], eb));
                    ((b, eb), if eb == 1 { along } else { -along })
                })
                .max_by(|a, b| a.1.dot(out).total_cmp(&b.1.dot(out)));
            let Some(((b, eb), on)) = behind.filter(|(_, on)| on.dot(out) > 0.7) else {
                continue;
            };
            roads[r].joins[e] = Some(if e == 0 { on } else { -on });
            roads[b].joins[eb] = Some(if eb == 1 { on } else { -on });
        }
    }
}
