//! Roads as their own geometry: centrelines smoothed through the mapped points, heights
//! along them (`profile.rs`), a crown across, and the terrain cut and filled to meet them.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::Point;
use crate::corners::Corner;
use crate::geometry::{add, distance, length, perp, scale, sub, unit};
use crate::junctions::{self, Follow, Lie, Order, Split, Through};
use crate::profile::{self, Problem, Tie};
use crate::sparse::Sparse;

/// Spacing of the smoothed centreline (m).
pub const STEP: f64 = 1.0;
/// Beside the road's edge, the terrain stays level with it this far (m)...
const SHOULDER: f64 = 1.0;
/// ...and then slopes this steeply (rise over run) towards the natural ground.
const EMBANKMENT: f64 = 0.6;
/// How far beyond the shoulder the terrain may be reshaped (m).
const EMBANKMENT_REACH: f64 = 12.0;
/// The terrain a metre or more inside a road lies this far below the road's surface (m),
/// fading to none at the edge.
const SINK: f64 = 0.08;
/// Under a bridge the ground stays this far below the deck's edges at least: the slab's
/// depth (`DECK_DEPTH` in the game's `terrain/bridges.rs`) and a little room (m)...
const UNDER_DECK: f64 = 1.05;
/// ...out to this far beyond the deck's edges (the parapets and a margin; m).
const UNDER_DECK_REACH: f64 = 0.8;
/// A road that comes to a through road is held to its height at their node with this
/// weight, and per metre to its surface this far (m) inside its edge...
const HELD: f64 = 1e5;
const LANDING: f64 = 1.8;
/// ...and further in bends freely (what's left of the stiffness): what it does there is the
/// through road's surface anyway.
const FREE: f64 = 1e-3;
/// The shortest rise and fall it follows from there to where its cross slope is its own.
const LANDING_WAVELENGTH: f64 = 25.0;
/// Weight of the lidar on a bridge, where it shows the ground under the deck.
const BRIDGE_TRUST: f64 = 1e-4;
/// A road's point this far inside another road on the ground (m) is tied to its surface
/// (`tie_overlaps`)...
const TIE_INSIDE: f64 = 0.25;
/// ...with this weight per metre (shared by the five places across), against the
/// lidar's 1 (heavy: they're one surface).
const TIE: f64 = 30.0;
/// Points nearer each other than this are taken as this far apart for slopes (m).
const MIN_LENGTH: f64 = 0.2;
/// Where a road runs on into a wider one, it widens to it over this many metres per metre
/// of difference (each edge moving out 1 in 16)...
const TAPER_PER_METRE: f64 = 8.0;
/// ...but over this many metres at least and at most, and never over more than half the
/// road.
const TAPER_SHORTEST: f64 = 6.0;
const TAPER_LONGEST: f64 = 30.0;
/// Width differences smaller than this aren't tapered (m).
const TAPER_LEAST: f64 = 0.25;

/// A road's surface, or a waterway.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoadKind {
    Asphalt = 0,
    Gravel = 1,
    Water = 2,
    Cobbles = 3,
    /// Earth and grass.
    Dirt = 4,
    /// A sidewalk's concrete slabs.
    Slabs = 5,
    /// A cycle track's red asphalt.
    Track = 6,
    /// A railway's track bed (`rails.rs`).
    Ballast = 7,
}

#[derive(Clone)]
pub struct Road {
    pub kind: RoadKind,
    pub width: f64,
    pub bridge: bool,
    /// A path: not a road for cars (see the game's `Road::for_cars`); no curbed corners,
    /// and it doesn't taper into roads.
    pub path: bool,
    /// A sidewalk or cycle track beside a road (`sidewalks.rs`), with the road on its
    /// left; its left edge is the kerb if `kerbed`.
    pub raised: bool,
    pub kerbed: bool,
    /// A carriageway of the motorway, with a hard shoulder on its right as driven
    /// (`motorway.rs`), and whether its rightmost lane is a merge or exit lane in the
    /// shoulder's place.
    pub shoulder: bool,
    pub in_shoulder: bool,
    /// Per end (first point, last point): the width there and the length it tapers to
    /// `width` over (0: no taper), where the road runs on into a wider one (`taper`).
    pub ends: [(f64, f64); 2],
    /// Per end: the road and which of its ends (0 first point, 1 last) this one runs on
    /// into, where the two are the only roads meeting there (both drivable, both paths or
    /// neither; `taper`). Every tapered end has one.
    pub runs_into: [Option<(usize, usize)>; 2],
    /// The width at each point (`width` but where an end tapers).
    pub widths: Vec<f64>,
    /// Smoothed centreline, at most `STEP` apart, through every mapped point.
    pub points: Vec<Point>,
    /// The OSM node each point is, if it's a mapped one.
    pub nodes: Vec<Option<i64>>,
    /// Height of the centreline at each point (waterways: none).
    pub heights: Vec<f64>,
    /// How its surface lies at each point (empty: as `Lie::default`), told by `profiles`.
    pub lies: Vec<Lie>,
    /// How far its middle lies below what its profile is fitted as at each point (empty:
    /// none): a one-way road on a two-way one's lane (`junctions::split`).
    pub down: Vec<f64>,
    /// Per end: the node's place where the road starts beside it (`junctions::split`).
    pub joints: [Option<Point>; 2],
    /// How bumpy the surface is: the displacement spectrum at 0.1 cycles per metre, in
    /// 10⁻⁶ m³, as in ISO 8608 (class A is 16, each class four times the one before).
    pub roughness: f64,
    /// A parking aisle (`service=parking_aisle`): laid flat (no crown), and not for
    /// traffic (the game's `Road::aisle`; see `lots.rs`).
    pub aisle: bool,
    /// What OSM says of it, for the game's road markings (`facts`).
    pub facts: Facts,
}

/// What OSM says of a road for its markings and traffic (the game decides how it's
/// painted and driven): its class (`highway`), `lanes` (0: untagged), `oneway` and its
/// lanes each way with their turns and changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Facts {
    /// 0 motorway, 1 trunk, 2 primary, 3 secondary, 4 tertiary, 5 unclassified,
    /// 6 residential, 7 living street, 8 service, 9 track, 10 anything else (links are
    /// their road's class).
    pub class: u8,
    pub lanes: u8,
    /// 0 both ways, 1 one way along its points, 2 one way against them.
    pub oneway: u8,
    /// The lanes going along its points (`lanes:forward`, or a one-way road's `lanes`)
    /// and against them (`lanes:backward`).
    pub forward: Lanes,
    pub backward: Lanes,
    /// The cycle lanes painted along it (`cycleway*=lane`): per side (left, right as seen
    /// along its points) 0 none, 1 a "Schutzstreifen" (cars may use it), 2 a
    /// "Radfahrstreifen" (`:lane=exclusive`).
    pub cycle: [u8; 2],
    /// A roundabout's ring (`junction=roundabout` or `circular`): one way along its points
    /// unless tagged otherwise.
    pub roundabout: bool,
}

impl Default for Facts {
    fn default() -> Self {
        Facts {
            class: 10,
            lanes: 0,
            oneway: 0,
            forward: Lanes::default(),
            backward: Lanes::default(),
            cycle: [0; 2],
            roundabout: false,
        }
    }
}

/// A road's cycle lanes (`Facts::cycle`) from its tags (`oneway`: as in `Facts`): a plain
/// `cycleway=lane` is on both sides of a two-way road, on the right as driven of a one-way
/// one; `cycleway:both|left|right` set sides; a lane is exclusive where its side's
/// `:lane` (or the plain `cycleway:lane`) says so.
fn cycle_lanes(tags: &crate::Tags, oneway: u8) -> [u8; 2] {
    let tag = |k: &str| tags.get(k).map(String::as_str);
    let mut lane = [false; 2];
    if tag("cycleway") == Some("lane") {
        lane = match oneway {
            1 => [false, true],
            2 => [true, false],
            _ => [true, true],
        };
    }
    if let Some(v) = tag("cycleway:both") {
        lane = [v == "lane"; 2];
    }
    for (s, side) in ["left", "right"].into_iter().enumerate() {
        if let Some(v) = tag(&format!("cycleway:{side}")) {
            lane[s] = v == "lane";
        }
    }
    [0, 1].map(|s| {
        let side = ["left", "right"][s];
        let exclusive = [
            format!("cycleway:{side}:lane"),
            "cycleway:both:lane".into(),
            "cycleway:lane".into(),
        ]
        .iter()
        .find_map(|k| tag(k))
            == Some("exclusive");
        match (lane[s], exclusive) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        }
    })
}

/// The most lanes one way that a road keeps.
pub const MOST_LANES: usize = 8;

/// A road's lanes one way, from left to right as seen driving that way (as OSM lists
/// them): how many (0: untagged) and per lane its turns and change.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Lanes {
    pub count: u8,
    /// Per lane the `turn` bits (0: untagged).
    pub turns: [u8; MOST_LANES],
    /// Per lane its `change` (0: untagged).
    pub change: [u8; MOST_LANES],
}

/// A lane's turns, as bits (`turn:lanes`; slight and sharp turns are folded into left
/// and right). `NONE` is a lane tagged without a turn (`none` or empty).
pub mod turn {
    pub const LEFT: u8 = 1;
    pub const THROUGH: u8 = 2;
    pub const RIGHT: u8 = 4;
    pub const REVERSE: u8 = 8;
    pub const MERGE_TO_LEFT: u8 = 16;
    pub const MERGE_TO_RIGHT: u8 = 32;
    pub const NONE: u8 = 64;

    /// One lane's value, e.g. `left;through`.
    pub fn of(value: &str) -> u8 {
        let bits = value.split(';').fold(0, |bits, v| {
            bits | match v.trim() {
                "left" | "slight_left" | "sharp_left" => LEFT,
                "through" => THROUGH,
                "right" | "slight_right" | "sharp_right" => RIGHT,
                "reverse" => REVERSE,
                "merge_to_left" => MERGE_TO_LEFT,
                "merge_to_right" => MERGE_TO_RIGHT,
                _ => 0,
            }
        });
        if bits == 0 { NONE } else { bits }
    }
}

/// Whether one may cross a lane's lines (`change:lanes`): 0 untagged, then these.
pub mod change {
    pub const YES: u8 = 1;
    /// Not over its left line.
    pub const NOT_LEFT: u8 = 2;
    /// Not over its right line.
    pub const NOT_RIGHT: u8 = 3;
    pub const NO: u8 = 4;

    /// One lane's value (0 for one we don't know).
    pub fn of(value: &str) -> u8 {
        match value.trim() {
            "yes" => YES,
            "not_left" => NOT_LEFT,
            "not_right" => NOT_RIGHT,
            "no" => NO,
            _ => 0,
        }
    }

    /// The same change seen from the other way (a two-way road's lane listed from the
    /// way's direction while it runs against it).
    pub fn mirrored(change: u8) -> u8 {
        match change {
            NOT_LEFT => NOT_RIGHT,
            NOT_RIGHT => NOT_LEFT,
            c => c,
        }
    }
}

impl Facts {
    /// A road's facts from its way's tags. Motorways and their links are one way unless
    /// tagged `oneway=no`.
    pub fn of(tags: &crate::Tags) -> Self {
        let tag = |k: &str| tags.get(k).map(String::as_str);
        let highway = tag("highway").unwrap_or("");
        let class = match highway.trim_end_matches("_link") {
            "motorway" => 0,
            "trunk" => 1,
            "primary" => 2,
            "secondary" => 3,
            "tertiary" => 4,
            "unclassified" => 5,
            "residential" => 6,
            "living_street" => 7,
            "service" => 8,
            "track" => 9,
            _ => 10,
        };
        let count = |k: &str| {
            tag(k)
                .and_then(|v| v.trim().parse::<u8>().ok())
                .map(|n| n.min(MOST_LANES as u8))
        };
        let lanes = count("lanes").unwrap_or(0);
        let roundabout = matches!(tag("junction"), Some("roundabout" | "circular"));
        let oneway = match tag("oneway") {
            Some("yes" | "true" | "1") => 1,
            Some("-1" | "reverse") => 2,
            Some(_) => 0,
            None if class == 0 || roundabout => 1,
            None => 0,
        };
        // A list per lane, `|` between them.
        let list = |k: &str| tag(k).map(|v| v.split('|').collect::<Vec<_>>());
        let mut ways = [Lanes::default(); 2];
        for (d, suffix) in [(0, "forward"), (1, "backward")] {
            let along = oneway == d + 1;
            let turns = list(&format!("turn:lanes:{suffix}"))
                .or_else(|| list("turn:lanes").filter(|_| along));
            let changes = list(&format!("change:lanes:{suffix}"))
                .or_else(|| list("change:lanes").filter(|_| along));
            let way = &mut ways[d as usize];
            way.count = count(&format!("lanes:{suffix}"))
                .or((along).then_some(lanes))
                .filter(|&n| n > 0)
                .or_else(|| {
                    let n = turns.as_ref().or(changes.as_ref())?.len();
                    Some(n.min(MOST_LANES) as u8)
                })
                .unwrap_or(0);
            let n = way.count as usize;
            for (i, v) in turns.iter().flatten().take(n).enumerate() {
                way.turns[i] = turn::of(v);
            }
            for (i, v) in changes.iter().flatten().take(n).enumerate() {
                way.change[i] = change::of(v);
            }
        }
        // A two-way road's `change:lanes` lists all its lanes from left to right as seen
        // along its points: first those against them (from the far edge in), then those
        // along. Without counts each way, an even number is shared out half and half.
        let shared = oneway == 0 && ways.iter().all(|w| w.count == 0) && lanes % 2 == 0;
        let changes = list("change:lanes").filter(|l| shared && l.len() == lanes as usize);
        if let Some(changes) = changes {
            let half = lanes as usize / 2;
            for way in &mut ways {
                way.count = half as u8;
            }
            for (i, v) in changes.iter().enumerate() {
                let c = change::of(v);
                if i < half {
                    ways[1].change[half - 1 - i] = change::mirrored(c);
                } else {
                    ways[0].change[i - half] = c;
                }
            }
        }
        let [forward, backward] = ways;
        Facts {
            class,
            lanes,
            oneway,
            forward,
            backward,
            cycle: cycle_lanes(tags, oneway),
            roundabout,
        }
    }
}

/// A stop or give-way line across a road, where a node of its way is tagged
/// `highway=stop` or `highway=give_way` (the game paints it), or traffic signals
/// (`highway=traffic_signals` or `crossing=traffic_signals`: the game's traffic stops at
/// them and draws them).
#[derive(Debug)]
pub struct JunctionLine {
    pub road: usize,
    /// How far along the road (m).
    pub along: f64,
    /// `GIVE_WAY`, `STOP` or `SIGNALS`.
    pub kind: u8,
}

/// What a junction line is (`JunctionLine::kind`, as the map file has it).
pub const GIVE_WAY: u8 = 0;
pub const STOP: u8 = 1;
pub const SIGNALS: u8 = 2;

/// The junction lines of the tagged nodes (`(node, kind)`) on the roads for cars (not
/// paths, sidewalks or waterways) whose ways have them: one per road the node is on.
pub fn junction_lines(roads: &[Road], tagged: &[(i64, u8)]) -> Vec<JunctionLine> {
    let wanted: HashMap<i64, u8> = tagged.iter().copied().collect();
    let mut lines = Vec::new();
    for (r, road) in roads.iter().enumerate() {
        if !road.drivable() || road.path || road.raised {
            continue;
        }
        let mut along = 0.0;
        for (i, node) in road.nodes.iter().enumerate() {
            if i > 0 {
                along += distance(road.points[i - 1], road.points[i]);
            }
            if let Some(&kind) = node.and_then(|n| wanted.get(&n)) {
                lines.push(JunctionLine {
                    road: r,
                    along,
                    kind,
                });
            }
        }
    }
    lines
}

/// Whether a node is a zebra crossing: `crossing=zebra`, `crossing_ref=zebra`,
/// `crossing:markings=zebra`, or a marked crossing without lights (`crossing=uncontrolled`
/// or `marked` with `crossing:markings=yes`: in Germany the only such is a zebra).
pub fn zebra(tags: &crate::Tags) -> bool {
    let tag = |k: &str| tags.get(k).map(String::as_str);
    let marked = matches!(tag("crossing"), Some("uncontrolled" | "marked"))
        && tag("crossing:markings") == Some("yes");
    tag("crossing") == Some("zebra")
        || tag("crossing_ref") == Some("zebra")
        || tag("crossing:markings") == Some("zebra")
        || marked
}

/// Roughness (see `Road::roughness`) for OSM's `smoothness`, or by surface if it isn't
/// tagged: asphalt smooth (class A), stones a little rougher, tracks rougher still.
pub fn roughness(kind: RoadKind, smoothness: Option<&str>) -> f64 {
    match smoothness {
        Some("excellent") => 4.0,
        Some("good") => 16.0,
        Some("intermediate") => 64.0,
        Some("bad") => 256.0,
        Some("very_bad") => 1024.0,
        Some("horrible") => 4096.0,
        Some("very_horrible" | "impassable") => 8192.0,
        _ => match kind {
            RoadKind::Asphalt => 16.0,
            RoadKind::Cobbles => 64.0,
            RoadKind::Gravel => 128.0,
            RoadKind::Dirt => 512.0,
            RoadKind::Slabs | RoadKind::Track => 16.0,
            RoadKind::Ballast => 128.0,
            RoadKind::Water => 0.0,
        },
    }
}

/// Something built into a road where a node is tagged so: speed bumps, humps and tables
/// across it (`traffic_calming`), and potholes (`hazard=pothole`).
pub struct Feature {
    pub kind: FeatureKind,
    /// The road it's on, how far along it and how far right of the centreline (m).
    pub road: usize,
    pub along: f64,
    pub right: f64,
    /// Length along the road (bumps) or diameter (potholes), and height (negative: depth).
    pub size: f64,
    pub height: f64,
}

#[derive(Clone, Copy)]
pub enum FeatureKind {
    /// A short bump with a rounded top.
    Bump = 0,
    /// A long, gentle hump.
    Hump = 1,
    /// A flat top with ramps.
    Table = 2,
    Pothole = 3,
}

impl Feature {
    /// The feature a node with these tags (`height`, `diameter` and `depth` in metres
    /// override the defaults) describes, without its place yet.
    pub fn kind_of(tags: &crate::Tags) -> Option<(FeatureKind, f64, f64)> {
        let number = |k: &str| {
            tags.get(k)
                .and_then(|v| v.trim_end_matches('m').trim().parse::<f64>().ok())
        };
        let (kind, size, height) = match tags.get("traffic_calming").map(String::as_str) {
            Some("bump") => (FeatureKind::Bump, 0.6, 0.08),
            Some("hump") => (FeatureKind::Hump, 3.7, 0.07),
            Some("table") => (FeatureKind::Table, 8.0, 0.07),
            _ if tags.get("hazard").is_some_and(|h| h == "pothole") => {
                let depth = number("depth").unwrap_or(0.06);
                return Some((
                    FeatureKind::Pothole,
                    number("diameter").unwrap_or(0.8),
                    -depth,
                ));
            }
            _ => return None,
        };
        Some((kind, size, number("height").unwrap_or(height)))
    }

    /// Puts a feature at `p` onto the nearest drivable road reaching there (if any).
    pub fn place(
        roads: &[Road],
        (kind, size, height): (FeatureKind, f64, f64),
        p: Point,
    ) -> Option<Self> {
        let mut best: Option<(f64, Feature)> = None;
        for (r, road) in roads
            .iter()
            .enumerate()
            .filter(|(_, r)| r.drivable() && !r.raised)
        {
            let mut along = 0.0;
            for pair in road.points.windows(2) {
                let ((x0, z0), (x1, z1)) = (pair[0], pair[1]);
                let (dx, dz) = (x1 - x0, z1 - z0);
                let length = dx.hypot(dz).max(1e-9);
                let t = (((p.0 - x0) * dx + (p.1 - z0) * dz) / (length * length)).clamp(0.0, 1.0);
                let off = (p.0 - x0 - dx * t).hypot(p.1 - z0 - dz * t);
                // Right of the road: the side its perpendicular (-dz, dx) points to.
                let right = ((p.0 - x0) * -dz + (p.1 - z0) * dx) / length;
                if off <= road.width / 2.0 + 1.0 && best.as_ref().is_none_or(|b| off < b.0) {
                    let feature = Feature {
                        kind,
                        road: r,
                        along: along + t * length,
                        right,
                        size,
                        height,
                    };
                    best = Some((off, feature));
                }
                along += length;
            }
        }
        best.map(|b| b.1)
    }
}

impl Road {
    /// A road through the mapped (node, point)s, smoothed with a centripetal Catmull-Rom
    /// spline: it passes through each of them (so roads still meet where they share one)
    /// without the corners.
    pub fn new(kind: RoadKind, width: f64, bridge: bool, mapped: &[(i64, Point)]) -> Self {
        let mut mapped = mapped.to_vec();
        mapped.dedup_by(|b, a| a.1 == b.1);
        let p: Vec<Point> = mapped.iter().map(|m| m.1).collect();
        let n = p.len();
        let mut points = vec![p[0]];
        let mut nodes = vec![Some(mapped[0].0)];
        for i in 0..n - 1 {
            // A closed way bends on through its ends; an open one is extended straight.
            let closed = n > 2 && p[0] == p[n - 1];
            let before = match i {
                0 if closed => p[n - 2],
                0 => mirror(p[1], p[0]),
                _ => p[i - 1],
            };
            let after = match i + 2 {
                j if j < n => p[j],
                _ if closed => p[1],
                _ => mirror(p[n - 2], p[n - 1]),
            };
            let span = [before, p[i], p[i + 1], after];
            let steps = (distance(p[i], p[i + 1]) / STEP).ceil().max(1.0) as usize;
            for s in 1..steps {
                points.push(catmull_rom(span, s as f64 / steps as f64));
                nodes.push(None);
            }
            points.push(p[i + 1]);
            nodes.push(Some(mapped[i + 1].0));
        }
        let widths = vec![width; points.len()];
        Road {
            kind,
            width,
            bridge,
            path: false,
            raised: false,
            kerbed: false,
            shoulder: false,
            in_shoulder: false,
            ends: [(width, 0.0); 2],
            runs_into: [None; 2],
            widths,
            points,
            nodes,
            heights: Vec::new(),
            lies: Vec::new(),
            down: Vec::new(),
            joints: [None; 2],
            roughness: 0.0,
            aisle: false,
            facts: Facts::default(),
        }
    }

    /// The road surface falls this much per metre from the middle to the edges (a parking
    /// aisle lies flat, as its lot does).
    pub fn crown(&self) -> f64 {
        if self.aisle {
            return 0.0;
        }
        match self.kind {
            RoadKind::Asphalt | RoadKind::Cobbles => 0.025,
            RoadKind::Gravel | RoadKind::Dirt => 0.03,
            RoadKind::Water | RoadKind::Slabs | RoadKind::Track | RoadKind::Ballast => 0.0,
        }
    }

    /// The shortest rise and fall the road follows (m): main roads are built smoothest.
    fn wavelength(&self) -> f64 {
        match self.kind {
            RoadKind::Asphalt if self.width >= 6.0 => 80.0,
            RoadKind::Asphalt => 45.0,
            RoadKind::Cobbles => 30.0,
            // Railways climb and fall the gentlest.
            RoadKind::Ballast => 120.0,
            _ => 25.0,
        }
    }

    /// How its surface lies at point `i`.
    pub fn lie(&self, i: usize) -> Lie {
        self.lies.get(i).copied().unwrap_or_default()
    }

    /// Its surface's height `t` (0 to 1) along segment `i`, `side` metres right of its middle
    /// as seen along its points (negative: left), as the game has it.
    pub fn surface(&self, i: usize, t: f64, side: f64) -> f64 {
        let (a, b) = (self.lie(i), self.lie(i + 1));
        let mix = |a: f64, b: f64| a + (b - a) * t;
        mix(self.heights[i], self.heights[i + 1]) + mix(a.bank, b.bank) * side
            - self.crown() * mix(a.crown, b.crown) * side.abs()
    }

    /// Its surface's height at point `i`, `side` metres right of its middle.
    pub fn surface_at(&self, i: usize, side: f64) -> f64 {
        let lie = self.lie(i);
        self.heights[i] + lie.bank * side - self.crown() * lie.crown * side.abs()
    }

    /// The slope of its surface (its rise per metre east and south) and its height there
    /// (as `surface`).
    pub fn slope_at(&self, i: usize, t: f64, side: f64) -> (Point, f64) {
        let (a, b) = (self.lie(i), self.lie(i + 1));
        let mix = |a: f64, b: f64| a + (b - a) * t;
        let ahead = sub(self.points[i + 1], self.points[i]);
        let long = distance(self.points[i], self.points[i + 1]).max(1e-9);
        let rise = (self.heights[i + 1] - self.heights[i]) / long;
        let across = mix(a.bank, b.bank) - self.crown() * mix(a.crown, b.crown) * side.signum();
        let ahead = unit(ahead);
        (
            add(scale(ahead, rise), scale(perp(ahead), across)),
            self.surface(i, t, side),
        )
    }

    pub fn drivable(&self) -> bool {
        self.kind != RoadKind::Water
    }

    /// The width `along` metres from the first point of a road `total` long: `width`,
    /// widened towards each tapered end's width with a smoothstep. The game's
    /// `Road::width_at` does the same.
    pub fn width_at(&self, along: f64, total: f64) -> f64 {
        let mut width = self.width;
        for ((end, length), from_end) in self.ends.iter().zip([along, total - along]) {
            if *length > 0.0 {
                let t = (1.0 - from_end / length).clamp(0.0, 1.0);
                width += (end - self.width) * t * t * (3.0 - 2.0 * t);
            }
        }
        width
    }

    /// The widest the road gets.
    pub fn widest(&self) -> f64 {
        self.ends.iter().fold(self.width, |w, e| w.max(e.0))
    }
}

/// Where two drivable roads on the ground run on into each other end to end (the only two
/// ends at a mapped node, no road passing through it) and differ in width, widens the
/// narrower one's end to the wider one's width (see `TAPER_PER_METRE`), so the edge
/// doesn't step out. Sets `ends`, `runs_into` (also where the widths are the same, or one
/// is a bridge) and `widths`.
pub fn taper(roads: &mut [Road]) {
    // Per mapped node: the road ends there, and whether a road passes through it.
    let mut at: BTreeMap<i64, (Vec<(usize, usize)>, bool)> = BTreeMap::new();
    for (r, road) in roads.iter().enumerate() {
        if !road.drivable() {
            continue;
        }
        let last = road.points.len() - 1;
        for (i, node) in road.nodes.iter().enumerate() {
            let Some(node) = node else { continue };
            let entry = at.entry(*node).or_default();
            match i {
                0 => entry.0.push((r, 0)),
                i if i == last => entry.0.push((r, 1)),
                _ => entry.1 = true,
            }
        }
    }
    let mut ends = Vec::new();
    for road in roads.iter_mut() {
        road.runs_into = [None; 2];
    }
    for (meeting, through) in at.values() {
        if *through || meeting.len() != 2 {
            continue;
        }
        let [(a, ea), (b, eb)] = [meeting[0], meeting[1]];
        if a == b || roads[a].path != roads[b].path {
            continue;
        }
        roads[a].runs_into[ea] = Some((b, eb));
        roads[b].runs_into[eb] = Some((a, ea));
        if roads[a].bridge || roads[b].bridge {
            continue;
        }
        let (wa, wb) = (roads[a].width, roads[b].width);
        if (wa - wb).abs() < TAPER_LEAST {
            continue;
        }
        let ((narrow, end), wide) = if wa < wb {
            ((a, ea), wb)
        } else {
            ((b, eb), wa)
        };
        ends.push((narrow, end, wide));
    }
    for road in roads.iter_mut() {
        road.ends = [(road.width, 0.0); 2];
    }
    for (r, end, wide) in ends {
        let road = &mut roads[r];
        let total: f64 = length(&road.points);
        let length = ((wide - road.width) * TAPER_PER_METRE)
            .clamp(TAPER_SHORTEST, TAPER_LONGEST)
            .min(total / 2.0);
        road.ends[end] = (wide, length);
    }
    for road in roads.iter_mut() {
        let total: f64 = length(&road.points);
        let mut along = 0.0;
        let mut widths = Vec::with_capacity(road.points.len());
        for (i, &p) in road.points.iter().enumerate() {
            if i > 0 {
                along += distance(road.points[i - 1], p);
            }
            widths.push(road.width_at(along, total));
        }
        road.widths = widths;
    }
}

/// `p` mirrored through `centre`.
fn mirror(p: Point, centre: Point) -> Point {
    (2.0 * centre.0 - p.0, 2.0 * centre.1 - p.1)
}

/// The centripetal Catmull-Rom spline through `p[1]` and `p[2]` at `t` (0 to 1) between
/// them (Barry and Goldman's pyramid).
fn catmull_rom(p: [Point; 4], t: f64) -> Point {
    let mut k = [0.0; 4];
    for i in 1..4 {
        k[i] = k[i - 1] + distance(p[i - 1], p[i]).sqrt().max(1e-6);
    }
    let u = k[1] + (k[2] - k[1]) * t;
    let lerp = |a: Point, b: Point, ka: f64, kb: f64| {
        let w = (u - ka) / (kb - ka);
        (a.0 + (b.0 - a.0) * w, a.1 + (b.1 - a.1) * w)
    };
    let a1 = lerp(p[0], p[1], k[0], k[1]);
    let a2 = lerp(p[1], p[2], k[1], k[2]);
    let a3 = lerp(p[2], p[3], k[2], k[3]);
    let b1 = lerp(a1, a2, k[0], k[2]);
    let b2 = lerp(a2, a3, k[1], k[3]);
    lerp(b1, b2, k[1], k[2])
}

/// Unit direction along the road at point `i`, and the distance to the next point.
fn tangent(points: &[Point], i: usize) -> Point {
    let (a, b) = (
        points[i.saturating_sub(1)],
        points[(i + 1).min(points.len() - 1)],
    );
    let length = distance(a, b).max(1e-9);
    ((b.0 - a.0) / length, (b.1 - a.1) / length)
}

/// Sets the heights of all drivable roads: smooth profiles that follow `lidar`, the
/// ground height at a point. The lidar is read across the road's width at each point and
/// the median taken, so a centreline mapped a little off onto a verge or a ditch still
/// finds the road. Nodes in `pins` (their `ele`) hold the roads through them at that
/// height. The pairs of roads in `apart` (by index, either way round) aren't tied where
/// they overlap (`tie_overlaps`): one passes under the other with no deck between
/// (`underpass.rs`). Which road goes through at a junction and how the others come to it is
/// in `junctions.rs` (returned); `splits` are its one-way roads on two-way ones' lanes.
pub fn profiles(
    roads: &mut [Road],
    pins: &HashMap<i64, f64>,
    apart: &HashSet<(usize, usize)>,
    splits: &[Split],
    lidar: impl Fn(Point) -> f64,
) -> Through {
    let through = junctions::through(roads, splits);
    let mut problem = Problem::default();
    // Points that are the same mapped node share a height, but a road that comes to a
    // through road there has its own, held to the through road's.
    let mut of_node: HashMap<i64, usize> = HashMap::new();
    let mut vars: Vec<Vec<usize>> = Vec::new();
    let mut held: Vec<(usize, usize, usize, i64)> = Vec::new();
    for (r, road) in roads.iter().enumerate() {
        let mut ids = Vec::new();
        for (i, &node) in road.nodes.iter().enumerate() {
            let fresh = |problem: &mut Problem| {
                problem.count += 1;
                problem.count - 1
            };
            ids.push(match node {
                Some(node) if through.yields.contains(&(r, i)) => {
                    let id = fresh(&mut problem);
                    held.push((r, i, id, node));
                    id
                }
                Some(node) => *of_node.entry(node).or_insert_with(|| {
                    let id = fresh(&mut problem);
                    if let Some(&ele) = pins.get(&node) {
                        problem.pins.push((id, ele));
                    }
                    id
                }),
                None => fresh(&mut problem),
            });
        }
        vars.push(ids);
    }
    // Where a road ends, it runs on into another: the only other one there, or else
    // whichever leaves the shared point most nearly straight ahead (if any does). It
    // bends smoothly across, and two roads running on into each other are solved as one.
    struct Arm {
        road: usize,
        /// The road's point at the shared one, and the next point along the arm.
        at: usize,
        next: usize,
        direction: Point,
        length: f64,
        stiffness: f64,
    }
    let mut arms: BTreeMap<usize, Vec<Arm>> = BTreeMap::new();
    for (r, (road, ids)) in roads.iter().zip(&vars).enumerate() {
        if !road.drivable() {
            continue;
        }
        let p = &road.points;
        let stiffness = profile::stiffness(road.wavelength());
        for i in 0..p.len() {
            for j in [i.wrapping_sub(1), i + 1] {
                if j < p.len() && ids[j] != ids[i] {
                    let length = distance(p[i], p[j]).max(1e-9);
                    let direction = ((p[j].0 - p[i].0) / length, (p[j].1 - p[i].1) / length);
                    arms.entry(ids[i]).or_default().push(Arm {
                        road: r,
                        at: i,
                        next: j,
                        direction,
                        length,
                        stiffness,
                    });
                }
            }
        }
    }
    // The two arms going through at a node, and arms where no more than two meet, may run on
    // into each other; a road that comes to a through road doesn't run on.
    let is_end = |arm: &Arm| arm.at == 0 || arm.at == roads[arm.road].points.len() - 1;
    // Each road end (road, at) to the arm it runs on into: (road, at) of that arm.
    let mut runs_on: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    let mut joined = HashSet::new();
    for here in arms.values() {
        for arm in here.iter().filter(|a| is_end(a)) {
            let others = here.iter().filter(|a| !std::ptr::eq(*a, arm));
            let into = if here.len() == 2 && here.iter().all(is_end) {
                others.into_iter().next()
            } else {
                let dot =
                    |a: &&Arm| arm.direction.0 * a.direction.0 + arm.direction.1 * a.direction.1;
                others
                    .filter(|a| dot(a) < -0.85)
                    .min_by(|a, b| dot(a).total_cmp(&dot(b)))
            };
            let Some(into) = into else { continue };
            let ids = (&vars[arm.road], &vars[into.road]);
            let (from, node, to) = (ids.0[arm.next], ids.0[arm.at], ids.1[into.next]);
            if joined.insert((from.min(to), node, from.max(to))) {
                problem.bends.push((
                    [from, node, to],
                    [arm.length, into.length],
                    arm.stiffness.min(into.stiffness),
                ));
            }
            if is_end(into) && into.road != arm.road {
                runs_on.insert((arm.road, arm.at), (into.road, into.at));
            }
        }
    }
    // Chains of roads running on into each other (both ways), each road in one.
    let mut used = vec![false; roads.len()];
    let mut piece_of: Vec<usize> = (0..roads.len()).collect();
    for start in 0..roads.len() {
        if used[start] || !roads[start].drivable() {
            continue;
        }
        used[start] = true;
        let mut pieces = vec![start];
        let mut chain: Vec<usize> = vars[start].clone();
        for forward in [true, false] {
            let (mut road, mut end) = (
                start,
                if forward {
                    roads[start].points.len() - 1
                } else {
                    0
                },
            );
            while let Some(&(next, at)) = runs_on.get(&(road, end)) {
                if used[next] || runs_on.get(&(next, at)) != Some(&(road, end)) {
                    break;
                }
                used[next] = true;
                pieces.push(next);
                let mut ids = vars[next].clone();
                if at != 0 {
                    ids.reverse();
                }
                // `ids` now starts at the shared point.
                if forward {
                    chain.extend(&ids[1..]);
                } else {
                    ids.reverse();
                    ids.pop();
                    ids.extend(chain);
                    chain = ids;
                }
                road = next;
                end = if at == 0 {
                    roads[next].points.len() - 1
                } else {
                    0
                };
            }
        }
        for &r in &pieces {
            piece_of[r] = start;
        }
        problem.chains.push(chain);
    }
    let order = Order::new(&through, piece_of);
    let follows = junctions::follows(roads, &through, &order);
    fit_to_lidar(roads, &vars, &follows, &mut problem, lidar);
    // (Where it follows the through road there it's held to its surface.)
    for (r, i, id, node) in held {
        if follows.get(&r).is_none_or(|f| f[i].is_none()) {
            let to = of_node[&node];
            problem
                .ties
                .push(Tie::one_way([id, to, to], [1.0, -1.0, 0.0], HELD, 0.0));
        }
    }
    hold_to_through_roads(roads, &vars, &follows, &mut problem);
    let mut apart = apart.clone();
    for split in splits {
        let [a, b] = split.ways.map(|w| w.0);
        apart.extend([(a, b), (a, split.two_way.0), (b, split.two_way.0)]);
    }
    tie_overlaps(roads, &vars, &apart, &order, &follows, &mut problem);
    let heights = problem.solve();
    for (road, ids) in roads.iter_mut().zip(&vars) {
        road.heights = if road.drivable() {
            (ids.iter().enumerate())
                .map(|(k, &i)| heights[i] - road.down.get(k).copied().unwrap_or(0.0))
                .collect()
        } else {
            Vec::new()
        };
    }
    junctions::lie(roads, &through, &follows);
    through
}

/// Pulls every road towards the lidar (the median across it at each point) and keeps it
/// from bending: not where it lies inside a through road it comes to (it's held to that one
/// there), and more readily just outside, where it leaves that one's crossfall for its own
/// slope.
fn fit_to_lidar(
    roads: &[Road],
    vars: &[Vec<usize>],
    follows: &HashMap<usize, Vec<Option<Follow>>>,
    problem: &mut Problem,
    lidar: impl Fn(Point) -> f64,
) {
    for (r, (road, ids)) in roads.iter().zip(vars).enumerate() {
        if !road.drivable() {
            continue;
        }
        let follow = |i: usize| follows.get(&r).and_then(|f| f[i]);
        let p = &road.points;
        let gaps: Vec<f64> = p.windows(2).map(|w| distance(w[0], w[1])).collect();
        let stiffness = profile::stiffness(road.wavelength());
        for i in 0..p.len() {
            let length =
                (gaps.get(i.wrapping_sub(1)).unwrap_or(&0.0) + gaps.get(i).unwrap_or(&0.0)) / 2.0;
            let (tx, tz) = tangent(p, i);
            let mut across: Vec<f64> = [-0.4, -0.2, 0.0, 0.2, 0.4]
                .iter()
                .map(|f| {
                    let c = f * road.width;
                    lidar((p[i].0 - tz * c, p[i].1 + tx * c))
                })
                .collect();
            across.sort_by(f64::total_cmp);
            let within = follow(i).map(|f| f.beyond);
            let trust = match within {
                _ if road.bridge => BRIDGE_TRUST,
                Some(beyond) if beyond <= 0.0 => BRIDGE_TRUST,
                _ => 1.0,
            };
            let down = road.down.get(i).copied().unwrap_or(0.0);
            problem
                .data
                .push((ids[i], trust * length, across[2] + down));
            let stiffness = match within {
                Some(beyond) if beyond < -LANDING => FREE,
                Some(_) => stiffness.min(profile::stiffness(LANDING_WAVELENGTH)),
                None => stiffness,
            };
            if i > 0 && i + 1 < p.len() {
                problem.bends.push((
                    [ids[i - 1], ids[i], ids[i + 1]],
                    [gaps[i - 1], gaps[i]],
                    stiffness,
                ));
            }
        }
    }
}

/// Holds the roads that come to a through road to its surface just inside its edge.
fn hold_to_through_roads(
    roads: &[Road],
    vars: &[Vec<usize>],
    follows: &HashMap<usize, Vec<Option<Follow>>>,
    problem: &mut Problem,
) {
    let mut order: Vec<usize> = follows.keys().copied().collect();
    order.sort_unstable();
    for a in order {
        for (i, follow) in follows[&a].iter().enumerate() {
            let Some(f) = follow.filter(|f| (-LANDING..=0.0).contains(&f.beyond)) else {
                continue;
            };
            let b = &vars[f.road];
            problem.ties.push(Tie::one_way(
                [vars[a][i], b[f.segment], b[f.segment + 1]],
                [1.0, -(1.0 - f.t), -f.t],
                HELD,
                -roads[f.road].crown() * f.side.abs(),
            ));
        }
    }
}

/// Where a road's surface lies well inside another road on the ground (where they meet,
/// cross or run alongside, mapped as touching or not), it's tied to that road's surface
/// there: the game draws overlapping roads as one, blended, and two at different heights
/// folded steeply. Looked at five places across each point (the edges overlap a road
/// alongside first), one tie per place and other road, from its nearest segment. A road
/// that yields to the other (`Order`) is tied to it and not the other way; where it comes
/// to a through road (`follows`), with the slope it has there. Not the pairs in `apart` (see
/// `profiles`).
fn tie_overlaps(
    roads: &[Road],
    vars: &[Vec<usize>],
    apart: &HashSet<(usize, usize)>,
    order: &Order,
    follows: &HashMap<usize, Vec<Option<Follow>>>,
    problem: &mut Problem,
) {
    const CELL: f64 = 8.0;
    let cell = |(x, z): Point| ((x / CELL).floor() as i32, (z / CELL).floor() as i32);
    let on_ground = |r: &Road| r.drivable() && !r.bridge;
    // Segments by the cells they reach into.
    let mut cells: HashMap<(i32, i32), Vec<(usize, usize)>> = HashMap::new();
    for (r, road) in roads.iter().enumerate().filter(|(_, r)| on_ground(r)) {
        for (i, w) in road.points.windows(2).enumerate() {
            let half = road.widths[i].max(road.widths[i + 1]) / 2.0;
            let lo = cell((w[0].0.min(w[1].0) - half, w[0].1.min(w[1].1) - half));
            let hi = cell((w[0].0.max(w[1].0) + half, w[0].1.max(w[1].1) + half));
            for cx in lo.0..=hi.0 {
                for cz in lo.1..=hi.1 {
                    cells.entry((cx, cz)).or_default().push((r, i));
                }
            }
        }
    }
    // Whether road `a` comes to road `b` at its point `i`.
    let comes = |a: usize, i: usize, b: usize| {
        (follows.get(&a).and_then(|f| f[i])).is_some_and(|f| order.same(f.road, b))
    };
    let before = problem.ties.len();
    for (a, road) in roads.iter().enumerate().filter(|(_, r)| on_ground(r)) {
        let gaps: Vec<f64> = road
            .points
            .windows(2)
            .map(|w| distance(w[0], w[1]))
            .collect();
        let follow = |i: usize| follows.get(&a).and_then(|f| f[i]);
        for (i, &centre) in road.points.iter().enumerate() {
            let length =
                (gaps.get(i.wrapping_sub(1)).unwrap_or(&0.0) + gaps.get(i).unwrap_or(&0.0)) / 2.0;
            let (tx, tz) = tangent(&road.points, i);
            let half = road.widths[i] / 2.0;
            // Across the road: its edges overlap a road alongside before its middle does.
            for share in [-0.95, -0.5, 0.0, 0.5, 0.95] {
                let side = share * half;
                let p = (centre.0 - tz * side, centre.1 + tx * side);
                // Per other road: (how far inside its edge, segment, along it, off its
                // centre).
                let mut best: Vec<(usize, f64, usize, f64, f64)> = Vec::new();
                for &(b, j) in cells.get(&cell(p)).into_iter().flatten() {
                    let untied = apart.contains(&(a, b)) || apart.contains(&(b, a));
                    if b == a || untied || order.yields(roads, b, a) {
                        continue;
                    }
                    if comes(b, j, a) || comes(b, j + 1, a) {
                        continue;
                    }
                    let other = &roads[b];
                    let (q0, q1) = (other.points[j], other.points[j + 1]);
                    let (dx, dz) = (q1.0 - q0.0, q1.1 - q0.1);
                    let len2 = dx * dx + dz * dz;
                    if len2 < 1e-12 {
                        continue;
                    }
                    let t = ((p.0 - q0.0) * dx + (p.1 - q0.1) * dz) / len2;
                    if !(0.0..=1.0).contains(&t) {
                        continue;
                    }
                    let off = (p.0 - q0.0 - dx * t).hypot(p.1 - q0.1 - dz * t);
                    let reach =
                        (other.widths[j] + (other.widths[j + 1] - other.widths[j]) * t) / 2.0;
                    let inside = reach - off;
                    let shared = [vars[b][j], vars[b][j + 1]].contains(&vars[a][i]);
                    if inside < TIE_INSIDE || shared {
                        continue;
                    }
                    match best.iter_mut().find(|e| e.0 == b) {
                        Some(e) if e.1 >= inside => {}
                        Some(e) => *e = (b, inside, j, t, off),
                        None => best.push((b, inside, j, t, off)),
                    }
                }
                for (b, _, j, t, off) in best {
                    let other = &roads[b];
                    let heights = [vars[a][i], vars[b][j], vars[b][j + 1]];
                    let weight = TIE * length.max(0.5) / 5.0;
                    // Our surface there (our centre less our crown's fall) = the other's
                    // (its centre between the two points, less its crown's fall).
                    if !order.yields(roads, a, b) && !comes(a, i, b) {
                        problem.ties.push(Tie::new(
                            heights,
                            [1.0, -(1.0 - t), -t],
                            weight,
                            road.crown() * side.abs() - other.crown() * off,
                        ));
                        continue;
                    }
                    // Where it comes to it from its edge, our surface there is our centre
                    // and that much of its slope our way, less what's left of our crown.
                    let ease = follow(i).map_or(0.0, |f| f.ease());
                    if follow(i).is_some_and(|f| f.beyond <= 0.0) {
                        continue;
                    }
                    let ahead = sub(other.points[j + 1], other.points[j]);
                    let long = ahead.0.hypot(ahead.1).max(MIN_LENGTH);
                    let ahead = unit(ahead);
                    let right = (-tz, tx);
                    let along = ease * side * (ahead.0 * right.0 + ahead.1 * right.1) / long;
                    let out = perp(ahead);
                    let from = sub(p, other.points[j]);
                    let across = (out.0 * right.0 + out.1 * right.1)
                        * (from.0 * out.0 + from.1 * out.1).signum();
                    problem.ties.push(Tie::one_way(
                        heights,
                        [1.0, -(1.0 - t) - along, -t + along],
                        weight,
                        road.crown() * (1.0 - ease) * side.abs() - other.crown() * off
                            + ease * side * other.crown() * across,
                    ));
                }
            }
        }
    }
    eprintln!(
        "{} places on roads tied to roads they overlap",
        problem.ties.len() - before
    );
}

/// The terrain grid: vertices `cell` apart, `cells_x` × `cells_z` cells, the first vertex
/// at `lo`.
#[derive(Clone, Copy)]
pub struct Grid {
    pub cells_x: usize,
    pub cells_z: usize,
    pub cell: f64,
    pub lo: Point,
}

impl Grid {
    /// The vertex columns or rows between `lo` and `hi` along x (`along_z` false) or z.
    pub fn span(&self, lo: f64, hi: f64, along_z: bool) -> std::ops::RangeInclusive<usize> {
        let (first, count) = if along_z {
            (self.lo.1, self.cells_z)
        } else {
            (self.lo.0, self.cells_x)
        };
        let index = |v: f64| ((v - first) / self.cell).clamp(0.0, count as f64) as usize;
        index(lo)..=index(hi)
    }

    /// Calls `f` with the index and position of every vertex between `lo` and `hi`.
    pub fn each_vertex(&self, lo: Point, hi: Point, mut f: impl FnMut(usize, Point)) {
        let n = self.cells_x + 1;
        for iz in self.span(lo.1, hi.1, true) {
            for ix in self.span(lo.0, hi.0, false) {
                f(iz * n + ix, self.vertex(ix, iz));
            }
        }
    }

    pub fn vertex(&self, ix: usize, iz: usize) -> Point {
        (
            ix as f64 * self.cell + self.lo.0,
            iz as f64 * self.cell + self.lo.1,
        )
    }
}

/// Cuts and fills the terrain `heights` (one per grid vertex) to the drivable roads that
/// aren't bridges and the corners between them. The game cuts the roads out of the
/// ground and joins the ground to their edges, so what's under a road is out of sight
/// (it lies up to `SINK` below the lowest road over it). Beside the roads, within their
/// shoulders, the terrain is level with their edges: with the nearest one's, blended
/// with the others' by how near each is, so between two roads at different heights it
/// slopes from one to the other instead of stepping at either's edge. Beyond the
/// shoulders it slopes at `EMBANKMENT` up or down to the natural ground, from the
/// nearest road or corner.
pub fn conform(roads: &[Road], corners: &[Corner], heights: &mut [f64], grid: &Grid) {
    let n = grid.cells_x + 1;
    // Only near the roads and corners (most of the rectangle is beyond their reach).
    let mut near = Sparse::new(n, grid.cells_z + 1, Near::default());
    for road in roads.iter().filter(|r| r.drivable() && !r.bridge) {
        for (i, pair) in road.points.windows(2).enumerate() {
            let ((x0, z0), (x1, z1)) = (pair[0], pair[1]);
            let (dx, dz) = (x1 - x0, z1 - z0);
            let len2 = (dx * dx + dz * dz).max(1e-9);
            let (w0, w1) = (road.widths[i], road.widths[i + 1]);
            let reach = w0.max(w1) / 2.0 + SHOULDER + EMBANKMENT_REACH;
            for iz in grid.span(z0.min(z1) - reach, z0.max(z1) + reach, true) {
                for ix in grid.span(x0.min(x1) - reach, x0.max(x1) + reach, false) {
                    let (px, pz) = grid.vertex(ix, iz);
                    let t = (((px - x0) * dx + (pz - z0) * dz) / len2).clamp(0.0, 1.0);
                    let off = (px - x0 - dx * t).hypot(pz - z0 - dz * t);
                    let half = (w0 + (w1 - w0) * t) / 2.0;
                    let edge = off - half;
                    let right = (px - x0 - dx * t) * -dz + (pz - z0 - dz * t) * dx >= 0.0;
                    let side = off.min(half) * if right { 1.0 } else { -1.0 };
                    let surface = road.surface(i, t, side);
                    near.slot(ix, iz).add(edge, surface);
                }
            }
        }
    }
    for corner in corners {
        for (i, edge, surface) in corner.near_vertices(grid, SHOULDER + EMBANKMENT_REACH) {
            near.slot(i % n, i / n).add(edge, surface);
        }
    }
    near.each_held(|ix, iz, near| {
        let h = &mut heights[iz * n + ix];
        if near.edge.is_infinite() {
            return;
        }
        if near.edge < 0.0 {
            *h = near.under - SINK * (-near.edge).min(1.0);
        } else if near.weights > 0.0 {
            *h = near.blend / near.weights;
        } else {
            let run = near.edge - SHOULDER;
            *h = near.surface + (*h - near.surface).clamp(-run * EMBANKMENT, run * EMBANKMENT);
        }
    });
}

/// What a grid vertex has seen of the roads and corners near it (see `conform`).
#[derive(Clone, Copy)]
struct Near {
    /// The distance beyond the nearest one's edge (negative inside) and its surface there.
    edge: f64,
    surface: f64,
    /// The lowest surface of those it's inside.
    under: f64,
    /// Of those whose shoulder it's on: the sum of their weights, and of their edges'
    /// heights times their weights.
    weights: f64,
    blend: f64,
}

impl Default for Near {
    fn default() -> Self {
        Self {
            edge: f64::INFINITY,
            surface: 0.0,
            under: f64::INFINITY,
            weights: 0.0,
            blend: 0.0,
        }
    }
}

impl Near {
    /// Another road or corner, `edge` from the vertex, its surface `surface` there. A
    /// road's segments each count: only the one nearest the vertex adds to the blend
    /// (its weight falls fast with distance), roughly.
    fn add(&mut self, edge: f64, surface: f64) {
        if edge < self.edge {
            (self.edge, self.surface) = (edge, surface);
        }
        if edge < 0.0 {
            self.under = self.under.min(surface);
        } else if edge < SHOULDER {
            let w = 1.0 / (edge + 0.05).powi(4);
            self.weights += w;
            self.blend += w * surface;
        }
    }
}

/// Lowers the terrain under bridges to `UNDER_DECK` below their decks, where it would
/// otherwise come up through them: approach embankments reaching under a deck's ends, and
/// small bridges over ditches, whose lidar is at road level but for the ditch. Only
/// alongside the deck, not beyond its ends, where the approaches carry on.
pub fn carve_under_bridges(roads: &[Road], heights: &mut [f64], grid: &Grid) {
    let n = grid.cells_x + 1;
    for road in roads.iter().filter(|r| r.drivable() && r.bridge) {
        let reach = road.width / 2.0 + UNDER_DECK_REACH;
        let edge = |i: usize| {
            let half = road.width / 2.0;
            road.surface_at(i, half).min(road.surface_at(i, -half))
        };
        for (i, pair) in road.points.windows(2).enumerate() {
            let ((x0, z0), (x1, z1)) = (pair[0], pair[1]);
            let (dx, dz) = (x1 - x0, z1 - z0);
            let len2 = (dx * dx + dz * dz).max(1e-9);
            for iz in grid.span(z0.min(z1) - reach, z0.max(z1) + reach, true) {
                for ix in grid.span(x0.min(x1) - reach, x0.max(x1) + reach, false) {
                    let (px, pz) = grid.vertex(ix, iz);
                    let t = ((px - x0) * dx + (pz - z0) * dz) / len2;
                    let off = (px - x0 - dx * t).hypot(pz - z0 - dz * t);
                    if (0.0..=1.0).contains(&t) && off <= reach {
                        let limit = edge(i) * (1.0 - t) + edge(i + 1) * t - UNDER_DECK;
                        let h = &mut heights[iz * n + ix];
                        *h = h.min(limit);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(width: f64, from: (i64, Point), to: (i64, Point)) -> Road {
        Road::new(RoadKind::Asphalt, width, false, &[from, to])
    }

    #[test]
    fn a_roads_facts_come_from_its_tags() {
        let facts = |tags: &[(&str, &str)]| {
            let tags: crate::Tags = (tags.iter())
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            let f = Facts::of(&tags);
            (f.class, f.lanes, f.oneway)
        };
        assert_eq!(facts(&[("highway", "primary")]), (2, 0, 0));
        assert_eq!(facts(&[("highway", "motorway"), ("lanes", "3")]), (0, 3, 1));
        assert_eq!(facts(&[("highway", "motorway_link")]), (0, 0, 1));
        let two_way = [("highway", "motorway"), ("oneway", "no")];
        assert_eq!(facts(&two_way), (0, 0, 0));
        let against = [("highway", "tertiary"), ("oneway", "-1"), ("lanes", "1")];
        assert_eq!(facts(&against), (4, 1, 2));
        assert_eq!(facts(&[("highway", "secondary_link")]), (3, 0, 0));
        assert_eq!(
            facts(&[("highway", "residential"), ("oneway", "yes")]),
            (6, 0, 1)
        );
        assert_eq!(facts(&[("highway", "footway")]), (10, 0, 0));
        assert_eq!(facts(&[("highway", "track"), ("lanes", "lots")]), (9, 0, 0));
        // A roundabout's ring is one way along its points unless tagged otherwise.
        let ring = [("highway", "secondary"), ("junction", "roundabout")];
        assert_eq!(facts(&ring), (3, 0, 1));
        let tags: crate::Tags = (ring.iter())
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        assert!(Facts::of(&tags).roundabout);
        let two_way = [
            ("highway", "tertiary"),
            ("junction", "circular"),
            ("oneway", "no"),
        ];
        assert_eq!(facts(&two_way), (4, 0, 0));
    }

    #[test]
    fn zebras_are_known_by_their_tags() {
        let zebra = |t: &[(&str, &str)]| super::zebra(&tags(t));
        let crossing = ("highway", "crossing");
        assert!(zebra(&[crossing, ("crossing", "zebra")]));
        let uncontrolled = ("crossing", "uncontrolled");
        assert!(zebra(&[crossing, uncontrolled, ("crossing_ref", "zebra")]));
        assert!(zebra(&[crossing, ("crossing:markings", "zebra")]));
        assert!(zebra(&[
            crossing,
            uncontrolled,
            ("crossing:markings", "yes")
        ]));
        assert!(zebra(&[
            crossing,
            ("crossing", "marked"),
            ("crossing:markings", "yes")
        ]));
        // An island with no markings, lights, nothing said, markings at lights.
        assert!(!zebra(&[
            crossing,
            uncontrolled,
            ("crossing:island", "yes")
        ]));
        assert!(!zebra(&[crossing, ("crossing", "traffic_signals")]));
        assert!(!zebra(&[crossing, ("crossing", "unmarked")]));
        assert!(!zebra(&[crossing]));
        let lights = ("crossing", "traffic_signals");
        assert!(!zebra(&[crossing, lights, ("crossing:markings", "yes")]));
    }

    #[test]
    fn a_roads_cycle_lanes_come_from_its_tags() {
        let cycle = |t: &[(&str, &str)]| Facts::of(&tags(t)).cycle;
        let road = ("highway", "tertiary");
        assert_eq!(cycle(&[road]), [0, 0]);
        assert_eq!(cycle(&[road, ("cycleway", "lane")]), [1, 1]);
        assert_eq!(cycle(&[road, ("cycleway", "track")]), [0, 0]);
        let one_way = [road, ("cycleway", "lane"), ("oneway", "yes")];
        assert_eq!(cycle(&one_way), [0, 1]);
        let against = [road, ("cycleway", "lane"), ("oneway", "-1")];
        assert_eq!(cycle(&against), [1, 0]);
        assert_eq!(cycle(&[road, ("cycleway:both", "lane")]), [1, 1]);
        let mixed = [
            road,
            ("cycleway:left", "lane"),
            ("cycleway:right", "lane"),
            ("cycleway:right:lane", "exclusive"),
        ];
        assert_eq!(cycle(&mixed), [1, 2]);
        let both = [
            road,
            ("cycleway:both", "lane"),
            ("cycleway:both:lane", "exclusive"),
        ];
        assert_eq!(cycle(&both), [2, 2]);
        let one = [road, ("cycleway", "lane"), ("cycleway:left", "no")];
        assert_eq!(cycle(&one), [0, 1]);
    }

    fn tags(tags: &[(&str, &str)]) -> crate::Tags {
        (tags.iter())
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn a_turn_pockets_lanes_come_from_its_tags() {
        // A B 279 pocket way (way 203963625).
        let f = Facts::of(&tags(&[
            ("highway", "primary"),
            ("lanes", "3"),
            ("lanes:forward", "2"),
            ("lanes:backward", "1"),
            ("turn:lanes:forward", "left|through;right"),
            ("change:lanes:forward", "not_left|yes"),
            ("change:lanes:backward", "no"),
        ]));
        assert_eq!((f.lanes, f.forward.count, f.backward.count), (3, 2, 1));
        assert_eq!(
            f.forward.turns[..2],
            [turn::LEFT, turn::THROUGH | turn::RIGHT]
        );
        assert_eq!(f.forward.change[..2], [change::NOT_LEFT, change::YES]);
        assert_eq!((f.backward.turns[0], f.backward.change[0]), (0, change::NO));
        assert!(f.forward.turns[2..].iter().all(|&t| t == 0));
        // A one-way road's plain lists are its own way's; slight turns count as turns.
        let f = Facts::of(&tags(&[
            ("highway", "motorway"),
            ("lanes", "3"),
            ("turn:lanes", "none|sharp_left|slight_right"),
            ("change:lanes", "yes|not_right|no"),
        ]));
        assert_eq!((f.forward.count, f.backward.count), (3, 0));
        assert_eq!(f.forward.turns[..3], [turn::NONE, turn::LEFT, turn::RIGHT]);
        let changes = [change::YES, change::NOT_RIGHT, change::NO];
        assert_eq!(f.forward.change[..3], changes);
        let against = Facts::of(&tags(&[
            ("highway", "residential"),
            ("oneway", "-1"),
            ("lanes", "2"),
            ("turn:lanes", "left|right"),
        ]));
        assert_eq!((against.forward.count, against.backward.count), (0, 2));
        assert_eq!(against.backward.turns[..2], [turn::LEFT, turn::RIGHT]);
        // A two-way road's plain `change:lanes` lists the lanes against its points first,
        // from the far edge, as seen along them.
        let f = Facts::of(&tags(&[
            ("highway", "secondary"),
            ("lanes", "4"),
            ("change:lanes", "no|not_left|yes|no"),
        ]));
        assert_eq!((f.forward.count, f.backward.count), (2, 2));
        assert_eq!(f.forward.change[..2], [change::YES, change::NO]);
        assert_eq!(f.backward.change[..2], [change::NOT_RIGHT, change::NO]);
        // Untagged: nothing either way.
        let f = Facts::of(&tags(&[("highway", "primary"), ("lanes", "2")]));
        assert_eq!(
            (f.forward, f.backward),
            (Lanes::default(), Lanes::default())
        );
        // More than eight lanes are cut to eight.
        let f = Facts::of(&tags(&[("highway", "primary"), ("lanes:forward", "12")]));
        assert_eq!(f.forward.count, 8);
    }

    #[test]
    fn junction_lines_lie_where_their_nodes_are() {
        let mut path = road(2.0, (5, (0.0, 10.0)), (2, (10.0, 0.0)));
        path.path = true;
        let roads = vec![
            Road::new(
                RoadKind::Asphalt,
                6.0,
                false,
                &[(1, (0.0, 0.0)), (2, (10.0, 0.0)), (3, (30.0, 0.0))],
            ),
            path,
        ];
        let lines = junction_lines(&roads, &[(2, GIVE_WAY), (3, STOP), (4, STOP)]);
        // Not on the path, nor where no road has the node.
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|l| l.road == 0));
        assert!((lines[0].along - 10.0).abs() < 1e-9 && lines[0].kind == GIVE_WAY);
        assert!((lines[1].along - 30.0).abs() < 1e-9 && lines[1].kind == STOP);
    }

    #[test]
    fn roads_alongside_each_other_meet_where_they_overlap() {
        // Two 4 m roads 3 m apart, not connected, overlapping by a metre; the lidar is a
        // metre higher under the second.
        let line = |z: f64, first: i64| -> Vec<(i64, Point)> {
            (0..=10)
                .map(|k| (first + k, (k as f64 * 10.0, z)))
                .collect()
        };
        let mut roads = vec![
            Road::new(RoadKind::Asphalt, 4.0, false, &line(0.0, 1)),
            Road::new(RoadKind::Asphalt, 4.0, false, &line(3.0, 100)),
        ];
        profiles(
            &mut roads,
            &HashMap::new(),
            &HashSet::new(),
            &[],
            |(_, z)| {
                if z > 1.5 { 11.0 } else { 10.0 }
            },
        );
        // In the middle of the overlap, 1.5 m off each centreline, the two surfaces.
        let surface = |road: &Road| {
            let i = road.points.len() / 2;
            road.heights[i] - road.crown() * 1.5
        };
        let (a, b) = (surface(&roads[0]), surface(&roads[1]));
        assert!((a - b).abs() < 0.05, "{a} against {b}");
    }

    #[test]
    fn a_narrow_road_widens_into_a_wide_one() {
        let mut roads = vec![
            road(4.0, (1, (0.0, 0.0)), (2, (100.0, 0.0))),
            road(6.0, (2, (100.0, 0.0)), (3, (200.0, 0.0))),
            // Three ends at one node.
            road(3.0, (3, (200.0, 0.0)), (4, (200.0, 50.0))),
            road(6.0, (3, (200.0, 0.0)), (5, (300.0, 0.0))),
        ];
        taper(&mut roads);
        let narrow = &roads[0];
        // 2 m wider over 16 m before the shared node, smoothly.
        assert_eq!(narrow.ends, [(4.0, 0.0), (6.0, 16.0)]);
        assert_eq!(narrow.widths[0], 4.0);
        assert_eq!(narrow.widths[84], 4.0);
        assert!((narrow.widths[92] - 5.0).abs() < 1e-9);
        assert_eq!(*narrow.widths.last().unwrap(), 6.0);
        // The wide road stays as it is; three ends at a node taper nothing.
        assert!(roads[1..].iter().all(|r| r.ends.iter().all(|e| e.1 == 0.0)));
        // Both ends of the joint know each other; three ends at a node know none.
        assert_eq!(roads[0].runs_into, [None, Some((1, 0))]);
        assert_eq!(roads[1].runs_into, [Some((0, 1)), None]);
        assert!(roads[2..].iter().all(|r| r.runs_into == [None; 2]));
        assert!(roads.iter().all(|r| r.widths.len() == r.points.len()));
    }
}
