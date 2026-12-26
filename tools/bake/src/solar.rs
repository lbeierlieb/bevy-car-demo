//! Solar parks and rooftop panels from OSM (user's decisions: from the map, the tables'
//! tops not solid but their posts are, and a table's low edge is too low to drive under,
//! so each table is one solid box).
//! - **What's a park**: a solar plant's outline (`power=plant`, `plant:source=solar`),
//!   and an area holding ground-mounted panels (a closed `landuse` or `barrier` way that
//!   `power=generator` areas of `generator:source=solar` or `generator:method=photovoltaic`
//!   cover `COVERED` of); a panels area in none of them is a park of its own. The biggest
//!   first; one whose middle lies in a park already is left out. Its ground is meadow (a
//!   land use area over the rest), the open country keeps off it.
//! - **Tables** (`format::thing::SOLAR` kinds, `format::solar`): rows of tables on posts,
//!   facing true south (the map's frame's grid north is off true north by the UTM
//!   convergence: `south`), tilted `TILT` hashed per park. Where panels areas are mapped
//!   in a park they are its tables: an area under `ROW_MOST` wide is a mapped row, one
//!   row of tables along it (as mapped, facing its more southern side; three modules
//!   high where it's over `LARGE_FROM` wide); a wider one is a block, filled as a park
//!   without mapped panels is (its outline less `BLOCK_MARGIN`, a park's less `MARGIN`):
//!   rows east–west across it, each `ROW_GAP` times the table's rise behind the one
//!   before (they don't shade each other in winter), in the phase that fits the most,
//!   tables of up to `format::solar::COLUMNS` module columns with `TABLE_GAP` between.
//!   Every column of a table keeps off what `wayside::Placer` keeps objects off (roads
//!   and paths, buildings, mapped barriers, water, other objects measured from the
//!   table's box …).
//! - **Fence and kiosk**: a park whose outline isn't a mapped barrier (nor mostly lined
//!   by one) gets a mesh fence `FENCE` high along it, open where a road or path crosses
//!   it and at its gate: a mapped gate on the outline, else its point nearest a road for
//!   cars (tracks too), `GATE` wide. A mapped untagged `barrier=fence` round a park is a
//!   mesh fence too (`Found::park_fences`). An inverter kiosk (`thing::KIOSK`) stands inside the
//!   gate, placed before the tables.
//! - **Rooftop panels**: a solar generator node or area tagged `generator:place=roof`,
//!   or lying in a building, puts panels on that building's roof (`Found::roofs`): a mapped
//!   area's share of the roof, else a share hashed in `ROOF_SHARE`. The game lays them
//!   on the roof's sun side as it builds the roof (`buildings.rs`); only looks.

use std::collections::{BTreeMap, HashMap};

use crate::Point;
use crate::fences::{Fence, FenceKind};
use crate::format::{solar, thing};
use crate::gardens::{add, dot, roll, scale, to_segment};
use crate::osm::{Frame, Osm, Tags};
use crate::roads::RoadKind;
use crate::sport::{min_rect, perp};
use crate::things::Thing;
use crate::wayside::{Facing, Piece, Placer, Wayside};

/// A land use or barrier area holding solar panels this share of its area at least is
/// a park.
const COVERED: f64 = 0.1;
/// A park bigger than this (m²) is not one.
const BIGGEST: f64 = 1_000_000.0;
/// A panels area under this wide (its fitted rectangle's narrow side, m) is a mapped row.
const ROW_MOST: f64 = 7.5;
/// A mapped row over this wide (m) is of tables three modules high.
const LARGE_FROM: f64 = 4.2;
/// The tables keep this far in from a park's outline (its fence, the track inside it),
/// and from a panels block's (m).
const MARGIN: f64 = 5.0;
const BLOCK_MARGIN: f64 = 0.5;
/// A row's gap to the next, in the tables' rise (their high edge over their low one).
const ROW_GAP: f64 = 2.5;
/// Between two tables in a row (m).
const TABLE_GAP: f64 = 0.5;
/// How many phases of the rows across a park are tried.
const PHASES: usize = 8;
/// The share of parks without mapped rows whose tables are three modules high.
const LARGE_SHARE: f64 = 0.3;
/// A generated fence's height (m), its gate's width, and how near the outline a mapped
/// gate is.
pub const FENCE: f64 = 2.0;
const GATE: f64 = 4.0;
const GATE_NEAR: f64 = 4.0;
/// Room a generated fence leaves round a road or path crossing it, and buildings (m).
const FENCE_ROOM: f64 = 1.0;
/// A park's outline this share of whose length runs along mapped barriers is fenced.
const FENCED: f64 = 0.6;
/// How far round a park a road for its gate is looked for (m).
const ROAD_SEARCH: f64 = 500.0;
/// How far in from the gate the kiosk stands (m).
const KIOSK_IN: f64 = 5.0;
/// The share of a roof face a node's panels cover, hashed within this.
const ROOF_SHARE: (f64, f64) = (0.3, 0.75);

/// A park: its element (a relation's id negative), its outline (closed), whether a
/// mapped barrier is its outline, and the panels areas mapped in it.
pub struct Park {
    pub id: i64,
    pub what: &'static str,
    pub outline: Vec<Point>,
    pub fenced: bool,
    pub panels: Vec<Vec<Point>>,
}

/// The parks and roofs found in the map (before the land use is rasterised: their
/// ground is meadow).
pub struct Found {
    pub parks: Vec<Park>,
    /// The roofs with panels: the building's place in the list, the share covered.
    pub roofs: Vec<(usize, f64)>,
    /// Barrier ways round parks: mesh fences.
    pub park_fences: Vec<i64>,
    /// Gates mapped on a park's outline.
    pub gates: Vec<Point>,
    pub skipped: BTreeMap<&'static str, usize>,
}

impl Found {
    /// The areas whose ground is meadow (and the open country keeps off): the parks.
    pub fn grounds(&self) -> impl Iterator<Item = (i64, &Vec<Point>)> {
        self.parks.iter().map(|p| (p.id, &p.outline))
    }
}

fn solar_generator(tags: &Tags) -> bool {
    let t = |k: &str| tags.get(k).map(String::as_str);
    t("power") == Some("generator")
        && (t("generator:source") == Some("solar") || t("generator:method") == Some("photovoltaic"))
}

fn area(ring: &[Point]) -> f64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

fn centroid(ring: &[Point]) -> Point {
    let n = ring.len() as f64;
    ring.iter()
        .fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n))
}

/// The buildings by cell, to find the one a point is in.
struct Houses<'a> {
    outlines: &'a [&'a [Point]],
    cells: HashMap<(i64, i64), Vec<usize>>,
}

const HOUSE_CELL: f64 = 32.0;

impl<'a> Houses<'a> {
    fn new(outlines: &'a [&'a [Point]]) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, o) in outlines.iter().enumerate() {
            let (lo, hi) = o.iter().fold(
                ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
                |(lo, hi), p| {
                    (
                        (lo.0.min(p.0), lo.1.min(p.1)),
                        (hi.0.max(p.0), hi.1.max(p.1)),
                    )
                },
            );
            let c = |v: f64| (v / HOUSE_CELL).floor() as i64;
            for x in c(lo.0)..=c(hi.0) {
                for z in c(lo.1)..=c(hi.1) {
                    cells.entry((x, z)).or_default().push(i);
                }
            }
        }
        Self { outlines, cells }
    }

    fn at(&self, p: Point) -> Option<usize> {
        let c = (
            (p.0 / HOUSE_CELL).floor() as i64,
            (p.1 / HOUSE_CELL).floor() as i64,
        );
        (self.cells.get(&c).into_iter().flatten())
            .copied()
            .find(|&i| crate::terrain::inside(self.outlines[i], p))
    }
}

/// The solar parks and rooftop panels of the map (`buildings`: the houses' outlines, not
/// closed, in the file's order; `on_map`: whether a point lies on the map's chunks).
pub fn find(
    osm: &Osm,
    frame: &Frame,
    buildings: &[&[Point]],
    on_map: &dyn Fn(Point) -> bool,
) -> Found {
    let houses = Houses::new(buildings);
    let local = |id: &i64| {
        let n = osm.nodes.get(id).filter(|n| !n.meta.deleted())?;
        Some(frame.to_local(n.lat, n.lon))
    };
    let mut out = Found {
        parks: Vec::new(),
        roofs: Vec::new(),
        park_fences: Vec::new(),
        gates: Vec::new(),
        skipped: BTreeMap::new(),
    };
    let mut roofs: BTreeMap<usize, f64> = BTreeMap::new();
    // The ground's panels areas (id, ring).
    let mut panels: Vec<(i64, Vec<Point>)> = Vec::new();
    let mut on_roof = |at: Point, tags: &Tags, share: Option<f64>, id: u64| -> bool {
        let roof = tags.get("generator:place").is_some_and(|p| p == "roof");
        let ground = tags.get("generator:place").is_some_and(|p| p == "ground");
        match houses.at(at) {
            Some(h) if !ground => {
                let lo = ROOF_SHARE.0 + (ROOF_SHARE.1 - ROOF_SHARE.0) * roll(id, 71);
                let share = share.unwrap_or(lo);
                let s = roofs.entry(h).or_default();
                *s = (*s + share).min(1.0);
                true
            }
            _ => roof,
        }
    };
    for (&id, n) in osm.nodes.iter().filter(|(_, n)| !n.meta.deleted()) {
        if !solar_generator(&n.meta.tags) {
            continue;
        }
        let at = frame.to_local(n.lat, n.lon);
        if !on_roof(at, &n.meta.tags, None, id as u64) {
            *out.skipped
                .entry("solar generators on the ground mapped as nodes")
                .or_default() += 1;
        }
    }
    // A panels area's ring: on a roof (its share of the building's outline) or on the
    // ground.
    let mut sort = |id: i64, ring: Vec<Point>, tags: &Tags| {
        if ring.len() < 4 {
            return;
        }
        let mid = centroid(&ring[..ring.len() - 1]);
        let share = houses
            .at(mid)
            .map(|h| (area(&ring) / area(buildings[h]).max(1.0)).min(1.0));
        if !on_roof(mid, tags, share, id.unsigned_abs()) {
            panels.push((id, ring));
        }
    };
    for (&id, w) in osm.ways.iter().filter(|(_, w)| !w.meta.deleted()) {
        if solar_generator(&w.meta.tags) && w.refs.first() == w.refs.last() {
            let ring: Vec<Point> = w.refs.iter().filter_map(local).collect();
            sort(id, ring, &w.meta.tags);
        }
    }
    for (&id, r) in osm.relations.iter().filter(|(_, r)| !r.meta.deleted()) {
        if !solar_generator(&r.meta.tags) {
            continue;
        }
        for ring in crate::rings(osm, &r.members, frame, |m| m.role != "inner") {
            sort(-id, ring, &r.meta.tags);
        }
    }
    out.roofs = roofs.into_iter().collect();
    // The parks' outlines: plants, then areas holding panels.
    let mut candidates: Vec<(f64, i64, &'static str, Vec<Point>, bool)> = Vec::new();
    for (&id, w) in osm.ways.iter().filter(|(_, w)| !w.meta.deleted()) {
        let tags = &w.meta.tags;
        if w.refs.len() < 4 || w.refs.first() != w.refs.last() {
            continue;
        }
        let t = |k: &str| tags.get(k).map(String::as_str);
        let plant = t("power") == Some("plant") && t("plant:source") == Some("solar");
        let holder = !plant && (tags.contains_key("landuse") || tags.contains_key("barrier"));
        if !plant && !holder {
            continue;
        }
        let ring: Vec<Point> = w.refs.iter().filter_map(local).collect();
        if ring.len() < 4 {
            continue;
        }
        let a = area(&ring);
        if a > BIGGEST {
            continue;
        }
        let barrier = crate::fences::style(tags).is_some();
        if holder {
            let covered: f64 = (panels.iter())
                .filter(|(_, p)| crate::terrain::inside(&ring, centroid(&p[..p.len() - 1])))
                .map(|(_, p)| area(p))
                .sum();
            if covered < COVERED * a {
                continue;
            }
        }
        let what = if plant {
            "solar plant"
        } else {
            "area of solar panels"
        };
        candidates.push((a, id, what, ring, barrier));
    }
    for (&id, r) in osm.relations.iter().filter(|(_, r)| !r.meta.deleted()) {
        let tags = &r.meta.tags;
        let t = |k: &str| tags.get(k).map(String::as_str);
        if t("power") == Some("plant") && t("plant:source") == Some("solar") {
            for ring in crate::rings(osm, &r.members, frame, |m| m.role == "outer") {
                candidates.push((area(&ring), -id, "solar plant", ring, false));
            }
        }
    }
    // The biggest first; a holder that is a barrier counts as a mapped fence.
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut taken = vec![false; panels.len()];
    for (_, id, what, ring, barrier) in candidates {
        let mid = centroid(&ring[..ring.len() - 1]);
        if out
            .parks
            .iter()
            .any(|p| crate::terrain::inside(&p.outline, mid))
        {
            *out.skipped.entry("solar parks inside parks").or_default() += 1;
            continue;
        }
        if !ring.iter().any(|&p| on_map(p)) {
            *out.skipped
                .entry("solar parks off the map's chunks")
                .or_default() += 1;
            continue;
        }
        let mut inside = Vec::new();
        for (k, (_, p)) in panels.iter().enumerate() {
            if !taken[k] && crate::terrain::inside(&ring, centroid(&p[..p.len() - 1])) {
                taken[k] = true;
                inside.push(p.clone());
            }
        }
        if barrier {
            out.park_fences.push(id);
        }
        out.parks.push(Park {
            id,
            what,
            outline: ring,
            fenced: barrier,
            panels: inside,
        });
    }
    // Panels areas in no park: a park each.
    for (k, (id, p)) in panels.into_iter().enumerate() {
        if taken[k] {
            continue;
        }
        if !p.iter().any(|&q| on_map(q)) {
            *out.skipped
                .entry("solar panels off the map's chunks")
                .or_default() += 1;
            continue;
        }
        out.parks.push(Park {
            id,
            what: "solar panels",
            outline: p.clone(),
            fenced: false,
            panels: vec![p],
        });
    }
    out.park_fences.sort();
    // The gates on their outlines.
    for n in osm.nodes.values().filter(|n| !n.meta.deleted()) {
        if crate::fences::opening(&n.meta.tags).is_none() {
            continue;
        }
        let p = frame.to_local(n.lat, n.lon);
        let near =
            |ring: &Vec<Point>| (ring.windows(2)).any(|w| to_segment(p, w[0], w[1]) < GATE_NEAR);
        if out.parks.iter().any(|park| near(&park.outline)) {
            out.gates.push(p);
        }
    }
    out
}

/// The way to true south at `at` (unit): the map's frame is UTM's grid, whose north is
/// off true north by the meridians' convergence.
pub fn south(frame: &Frame, at: Point) -> Point {
    let (lat, lon) = frame.to_geo(at);
    let s = frame.to_local(lat - 0.001, lon);
    let d = (s.0 - at.0, s.1 - at.1);
    let l = d.0.hypot(d.1);
    (d.0 / l, d.1 / l)
}

/// What `place` placed: the tables and kiosks (as the objects by the way), the parks'
/// fences.
pub struct Placed {
    pub wayside: Wayside,
    pub fences: Vec<Fence>,
    /// Parks placed, tables in all.
    pub parks: usize,
    pub tables: usize,
    /// Tables of mapped rows or filled in that couldn't stand, by why.
    pub dropped: BTreeMap<&'static str, usize>,
}

fn is_solar(kind: u8) -> bool {
    (thing::SOLAR..thing::VILLAGE).contains(&usize::from(kind))
}

/// A table's look in a park: its kind and tilt (radians).
#[derive(Clone, Copy)]
struct Table {
    kind: u8,
    tilt: f64,
}

impl Table {
    fn depth(self) -> f64 {
        solar::slope(self.kind) * self.tilt.cos()
    }

    fn rise(self) -> f64 {
        solar::slope(self.kind) * self.tilt.sin()
    }

    /// A table of `columns` with its middle at `at`, its axis `axis`.
    fn at(self, at: Point, axis: Point, columns: usize) -> Thing {
        Thing {
            kind: self.kind,
            variant: (columns - 1) as u8,
            at,
            angle: axis.1.atan2(axis.0),
            height: solar::LOW + self.rise(),
        }
    }
}

/// Places the parks' kiosks and tables and makes their fences.
pub fn place(found: &Found, frame: &Frame, placer: &mut Placer) -> Placed {
    let mut out = Placed {
        wayside: Wayside {
            things: Vec::new(),
            dropped: Vec::new(),
            counts: BTreeMap::new(),
            skipped: found.skipped.clone(),
            moved: BTreeMap::new(),
            farthest: 0.0,
        },
        fences: Vec::new(),
        parks: 0,
        tables: 0,
        dropped: BTreeMap::new(),
    };
    for park in &found.parks {
        let uid = park.id.unsigned_abs();
        let ring = &park.outline;
        let mid = centroid(&ring[..ring.len() - 1]);
        let tilt = (solar::TILT.0 + (solar::TILT.1 - solar::TILT.0) * roll(uid, 81)).to_radians();
        let south = south(frame, mid);
        let before = out.wayside.things.len();
        // The gate and the kiosk inside it (not for a lone mapped row).
        let lone_row =
            park.panels.len() == 1 && min_rect(&ring[..ring.len() - 1]).2.1 * 2.0 < ROW_MOST;
        let gate = (!lone_row).then(|| gate(ring, &found.gates, placer));
        if let Some(g) = gate {
            let inward = {
                let d = (mid.0 - g.0, mid.1 - g.1);
                let l = d.0.hypot(d.1).max(1e-9);
                (d.0 / l, d.1 / l)
            };
            let at = add(g, scale(inward, KIOSK_IN));
            let kiosk = Piece::new(thing::KIOSK, 0, 2.6 + 0.4 * roll(uid, 82));
            let facing = Facing::Front((-inward.0, -inward.1));
            let result = placer.place(at, &[kiosk], None, facing, false);
            out.wayside
                .record("solar park's kiosk", park.id, at, result);
            if !park.fenced && !lined(ring, placer) {
                out.fences.extend(fence(park.id, ring, g, placer));
            }
        }
        if park.panels.is_empty() {
            let kind = if roll(uid, 83) < LARGE_SHARE {
                thing::LARGE_TABLE
            } else {
                thing::TABLE
            };
            fill(ring, MARGIN, Table { kind, tilt }, south, placer, &mut out);
        }
        for p in &park.panels {
            let (centre, axis, (hl, hw)) = min_rect(&p[..p.len() - 1]);
            if 2.0 * hw < ROW_MOST {
                let kind = if 2.0 * hw > LARGE_FROM {
                    thing::LARGE_TABLE
                } else {
                    thing::TABLE
                };
                row(
                    centre,
                    axis,
                    hl,
                    Table { kind, tilt },
                    south,
                    placer,
                    &mut out,
                );
            } else {
                let table = Table {
                    kind: thing::TABLE,
                    tilt,
                };
                fill(p, BLOCK_MARGIN, table, south, placer, &mut out);
            }
        }
        let tables = (out.wayside.things[before..].iter())
            .filter(|t| is_solar(t.kind))
            .count();
        eprintln!(
            "{} {}: {} panels areas, {tables} tables{}",
            park.what,
            park.id,
            park.panels.len(),
            if park.fenced { ", fenced" } else { "" }
        );
        out.tables += tables;
        out.parks += usize::from(tables > 0);
    }
    out
}

/// A park's gate: a mapped gate on its outline, else its point nearest a road for cars
/// (tracks too), sampled every metre.
fn gate(ring: &[Point], gates: &[Point], placer: &Placer) -> Point {
    let on_outline = |p: Point| {
        (0..ring.len() - 1)
            .map(|i| to_segment(p, ring[i], ring[i + 1]))
            .fold(f64::MAX, f64::min)
    };
    if let Some(&g) = (gates.iter())
        .filter(|&&g| on_outline(g) < GATE_NEAR)
        .min_by(|a, b| on_outline(**a).total_cmp(&on_outline(**b)))
    {
        return g;
    }
    // The roads for cars' segments near the park (and their half widths).
    let (lo, hi) = ring.iter().fold(
        ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
        |(lo, hi), p| {
            (
                (lo.0.min(p.0), lo.1.min(p.1)),
                (hi.0.max(p.0), hi.1.max(p.1)),
            )
        },
    );
    let near_box = |p: Point| {
        p.0 > lo.0 - ROAD_SEARCH
            && p.0 < hi.0 + ROAD_SEARCH
            && p.1 > lo.1 - ROAD_SEARCH
            && p.1 < hi.1 + ROAD_SEARCH
    };
    let segments: Vec<(Point, Point, f64)> = (placer.map.roads.iter())
        .filter(|r| !r.path && !matches!(r.kind, RoadKind::Water | RoadKind::Ballast))
        .flat_map(|r| {
            (r.points.windows(2).zip(&r.widths))
                .filter(|(w, _)| near_box(w[0]) || near_box(w[1]))
                .map(|(w, width)| (w[0], w[1], width / 2.0))
        })
        .collect();
    let mut best = (f64::MAX, ring[0]);
    for p in dense(ring, 1.0) {
        if !(placer.inside)(p) {
            continue;
        }
        let edge = (segments.iter())
            .map(|&(a, b, half)| to_segment(p, a, b) - half)
            .fold(f64::MAX, f64::min);
        if edge < best.0 {
            best = (edge, p);
        }
    }
    best.1
}

/// A ring's points every `step` at most (closed: its first point again at its end).
fn dense(ring: &[Point], step: f64) -> Vec<Point> {
    let mut out = Vec::new();
    for w in ring.windows(2) {
        let n = ((w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) / step)
            .ceil()
            .max(1.0) as usize;
        for k in 0..n {
            out.push(add(
                w[0],
                scale((w[1].0 - w[0].0, w[1].1 - w[0].1), k as f64 / n as f64),
            ));
        }
    }
    out.push(ring[ring.len() - 1]);
    out
}

/// Whether mapped barriers run along most of a ring.
fn lined(ring: &[Point], placer: &Placer) -> bool {
    let points = dense(ring, 2.0);
    let along = points
        .iter()
        .filter(|&&p| placer.map.mapped(p, 3.0))
        .count();
    along as f64 >= FENCED * points.len() as f64
}

/// A park's mesh fence along its outline, open at the gate `g` and where roads, paths
/// or buildings are; in runs (off the map's chunks left out).
fn fence(id: i64, ring: &[Point], g: Point, placer: &Placer) -> Vec<Fence> {
    let open = |p: Point| {
        (p.0 - g.0).hypot(p.1 - g.1) < GATE / 2.0
            || !(placer.inside)(p)
            || placer.map.road_within(p, |_| FENCE_ROOM).is_some()
            || placer.map.house_at(p, FENCE_ROOM, |_| false).is_some()
    };
    // Start the walk at an open point if there is one, so no run is cut at the ring's
    // seam.
    let mut points = dense(ring, 1.0);
    points.pop();
    let start = points.iter().position(|&p| open(p)).unwrap_or(0);
    points.rotate_left(start);
    points.push(points[0]);
    let mut runs: Vec<Vec<Point>> = vec![Vec::new()];
    for p in points {
        if open(p) {
            if !runs.last().unwrap().is_empty() {
                runs.push(Vec::new());
            }
        } else {
            runs.last_mut().unwrap().push(p);
        }
    }
    (runs.into_iter())
        .filter(|r| r.len() >= 3)
        .map(|r| Fence {
            way: id.abs(),
            home: None,
            kind: FenceKind::Metal,
            height: FENCE,
            width: 0.0,
            points: straight(r),
        })
        .collect()
}

/// A line without the points lying on a straight between their neighbours.
fn straight(points: Vec<Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for (k, &p) in points.iter().enumerate() {
        if k > 0 && k + 1 < points.len() {
            let (a, b) = (*out.last().unwrap(), points[k + 1]);
            if to_segment(p, a, b) < 0.01 {
                continue;
            }
        }
        out.push(p);
    }
    out
}

/// One mapped row of tables: along its axis through `centre`, `half` long either way,
/// facing whichever side is more southern.
fn row(
    centre: Point,
    axis: Point,
    half: f64,
    table: Table,
    south: Point,
    placer: &mut Placer,
    out: &mut Placed,
) {
    // The axis whose left (the front) is more southern.
    let axis = if dot(perp(axis), south) >= 0.0 {
        axis
    } else {
        scale(axis, -1.0)
    };
    let length = 2.0 * half;
    let most = f64::from(solar::COLUMNS) * solar::COLUMN;
    let count = ((length + TABLE_GAP) / (most + TABLE_GAP)).ceil().max(1.0) as usize;
    let columns = ((length - (count - 1) as f64 * TABLE_GAP) / solar::COLUMN).floor() as usize;
    if columns == 0 {
        return;
    }
    let count = count.min(columns);
    // The columns shared out, the first tables taking the rest.
    let sizes: Vec<usize> = (0..count)
        .map(|k| columns / count + usize::from(k < columns % count))
        .collect();
    let used = columns as f64 * solar::COLUMN + (count - 1) as f64 * TABLE_GAP;
    let mut u = -used / 2.0;
    for n in sizes {
        let l = n as f64 * solar::COLUMN;
        let t = table.at(add(centre, scale(axis, u + l / 2.0)), axis, n);
        u += l + TABLE_GAP;
        put(t, placer, out);
    }
}

/// Places a table if every column of it may stand (counted as a mapped row's or a
/// park's).
fn put(t: Thing, placer: &mut Placer, out: &mut Placed) {
    let count = out.wayside.counts.entry("solar table").or_default();
    count[0] += 1;
    match placer.why_not_among(&t, is_solar) {
        None => {
            count[1] += 1;
            placer.take(&t);
            out.wayside.things.push(t);
        }
        Some(why) => {
            count[3] += 1;
            *out.dropped.entry(why).or_default() += 1;
        }
    }
}

/// Fills `ring` (closed) less `margin` with rows of tables facing `south`.
fn fill(
    ring: &[Point],
    margin: f64,
    table: Table,
    south: Point,
    placer: &mut Placer,
    out: &mut Placed,
) {
    let axis = (south.1, -south.0);
    let (depth, rise) = (table.depth(), table.rise());
    let pitch = depth + ROW_GAP * rise;
    let (v0, v1) = ring.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &p| {
        (lo.min(dot(p, south)), hi.max(dot(p, south)))
    });
    let world = |u: f64, v: f64| add(scale(axis, u), scale(south, v));
    let uv: Vec<Point> = ring
        .iter()
        .map(|&p| (dot(p, axis), dot(p, south)))
        .collect();
    // Where a row at `v` lies inside the ring less the margin along its length: the
    // ring's spans across lines over its depth and the margin beyond, in common, each
    // less the margin at its ends.
    let spans = |v: f64| {
        let mut common: Vec<(f64, f64)> = vec![(f64::MIN, f64::MAX)];
        for d in [
            -depth / 2.0 - margin,
            -depth / 2.0,
            0.0,
            depth / 2.0,
            depth / 2.0 + margin,
        ] {
            let line = scanline(&uv, v + d);
            common = intersect(&common, &line);
        }
        (common.into_iter())
            .map(|(a, b)| (a + margin, b - margin))
            .filter(|(a, b)| b - a >= solar::COLUMN)
            .collect::<Vec<_>>()
    };
    // A row's tables: (first column's start, columns), placed within its spans where
    // `fits` says.
    let lay = |v: f64, fits: &mut dyn FnMut(f64) -> bool| {
        let mut tables = Vec::new();
        for (a, b) in spans(v) {
            let mut u = a;
            while u + solar::COLUMN <= b {
                if !fits(u) {
                    u += 0.5;
                    continue;
                }
                let mut n = 1;
                while n < usize::from(solar::COLUMNS)
                    && u + (n + 1) as f64 * solar::COLUMN <= b
                    && fits(u + n as f64 * solar::COLUMN)
                {
                    n += 1;
                }
                tables.push((u, n));
                u += n as f64 * solar::COLUMN + TABLE_GAP;
            }
        }
        tables
    };
    let rows = |phase: f64| {
        let mut v = v0 + depth / 2.0 + phase;
        let mut out = Vec::new();
        while v + depth / 2.0 <= v1 {
            out.push(v);
            v += pitch;
        }
        out
    };
    // The phase of the rows that fits the most columns.
    let mut best = (0, 0.0);
    for k in 0..PHASES {
        let phase = pitch * k as f64 / PHASES as f64;
        let columns: usize = (rows(phase).into_iter())
            .map(|v| lay(v, &mut |_| true).iter().map(|t| t.1).sum::<usize>())
            .sum();
        if columns > best.0 {
            best = (columns, phase);
        }
    }
    for v in rows(best.1) {
        let mut fits = |u: f64| {
            let c = table.at(world(u + solar::COLUMN / 2.0, v), axis, 1);
            placer.why_not_among(&c, is_solar).is_none()
        };
        for (u, n) in lay(v, &mut fits) {
            let l = n as f64 * solar::COLUMN;
            put(table.at(world(u + l / 2.0, v), axis, n), placer, out);
        }
    }
}

/// The spans of the line at `v` inside a ring of (u, v) points (closed), along u.
fn scanline(ring: &[Point], v: f64) -> Vec<(f64, f64)> {
    let mut xs: Vec<f64> = (ring.windows(2))
        .filter(|w| (w[0].1 > v) != (w[1].1 > v))
        .map(|w| w[0].0 + (v - w[0].1) / (w[1].1 - w[0].1) * (w[1].0 - w[0].0))
        .collect();
    xs.sort_by(f64::total_cmp);
    xs.chunks_exact(2).map(|c| (c[0], c[1])).collect()
}

/// The spans two lists of spans (each sorted, apart) have in common.
fn intersect(a: &[(f64, f64)], b: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (lo, hi) = (a[i].0.max(b[j].0), a[i].1.min(b[j].1));
        if lo < hi {
            out.push((lo, hi));
        }
        if a[i].1 < b[j].1 {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}
