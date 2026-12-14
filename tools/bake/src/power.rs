//! Power lines from OSM (user's decisions: from the map, supports solid, wires not):
//! `power=line` (high voltage, lattice towers) and `power=minor_line` (poles); cables
//! (`power=cable`, `location=underground`) and a substation's busbars and bays are left
//! out. Each support is a thing of the map's one list (`format::thing::PYLON`, `POLE`,
//! `POLE_FRAME`, a portal a `GANTRY`), placed with `wayside::Placer` as the objects by the
//! way are, turned across its line (its axis along its crossarms, bisecting the line's
//! angle there); the wires are spans between supports, which the game hangs (its
//! `things/wires.rs`).
//! - **Lines**: the ways' segments are one network (ways sharing a segment are one span,
//!   the most cables); it's walked from its ends and branches through the supports
//!   between, so a line's supports all face one way and a circuit stays on its side.
//! - **Towers**: the design by `design` (`donau`, `two-level`: Donau; `one-level`;
//!   `barrel`, `three-level`: barrel), untagged by `cables` (4, two railway circuits: one
//!   level; else Donau); anchor towers where `line_attachment=anchor`, at ends, branches
//!   and angles over `TOWER_ANGLE`; 220 kV and more wider. Heights from `height`, else
//!   hashed by design (`TOWER_HEIGHTS`). **Poles**: `material` (concrete, steel or metal,
//!   else wood), `design=triangle` a triangle head (untagged: concrete and steel poles
//!   have one, wooden a crossarm); at an end, branch or an angle over `POLE_ANGLE` a
//!   strong pole, a wooden one an A-frame. A `power=portal` is a gantry, a terminal an end
//!   pole (or tower) where it fits; untagged nodes of a line are its supports.
//! - **Clearance**: each support's height rises (by `RAISE_MOST` at most) till every
//!   span's lowest wire keeps `AIM_HV` or `AIM_MINOR` above the ground under it
//!   (`format::power`'s heads and sag, the game's ground grid as it's written).
//! - **Past the map's edge**: lines come in whole. A support beyond the chunks isn't
//!   placed (nothing solid off the map) but kept, drawn by the game, while the one
//!   before it on the way out lies within `BEYOND` of the last on the map, so a line runs
//!   on into the fog instead of stopping in mid-air; its ground is the lidar's there,
//!   else its neighbour's.
//! - A support that finds no place is dropped (a conflict); its neighbours' wires then
//!   span past it.

use std::cmp::Reverse;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use crate::Point;
use crate::format::{power, thing};
use crate::gardens::{point_id, roll};
use crate::osm::{Frame, Osm, Tags};
use crate::wayside::{Facing, Piece, Placer, Wayside};

/// Supports beyond the map's chunks are kept while the one before them lies within this
/// of the last on the map (m, along the line).
const BEYOND: f64 = 550.0;
/// Nothing is kept further than this off the map's rectangle (m; the game reads no point
/// further off than its `OFF_MAP`).
const FARTHEST: f64 = 900.0;
/// A tower or pole turning its line by more than this (degrees) is an anchor (strong).
const TOWER_ANGLE: f64 = 8.0;
const POLE_ANGLE: f64 = 12.0;
/// The towers' hashed heights by design (m): Donau, one level, barrel; anchors this much
/// taller; extra high voltage this much more.
const TOWER_HEIGHTS: [(f64, f64); 3] = [(30.0, 36.0), (27.0, 32.0), (34.0, 40.0)];
const ANCHOR_TALLER: f64 = 2.0;
const EHV_TALLER: f64 = 18.0;
/// Poles' hashed heights (m) by material: wood, concrete, steel.
const POLE_HEIGHTS: [(f64, f64); 3] = [(9.0, 10.5), (11.0, 13.0), (13.0, 16.0)];
/// A minor line's span longer than this (m) misses poles in the map; those added make
/// spans of about `MINOR_SPAN`.
const LONGEST_MINOR: f64 = 260.0;
const MINOR_SPAN: f64 = 150.0;
/// How far a tower and a pole that don't fit where mapped may move in the open (m; a
/// pole by a road moves to its verge).
const TOWER_SEARCH: f64 = 15.0;
const POLE_SEARCH: f64 = 6.0;
/// The portal's height (m).
const PORTAL: f64 = 12.0;
/// The clearance the bake aims at under every span's lowest wire (m): high voltage and
/// minor lines (the game's tests check a metre less).
pub const AIM_HV: f64 = 9.0;
pub const AIM_MINOR: f64 = 6.0;
/// How much a support may rise over its hashed height for the clearance (m).
const RAISE_MOST: [f64; 2] = [20.0, 8.0];

/// A support of a line.
#[derive(Clone, Debug)]
pub struct Support {
    pub id: i64,
    pub at: Point,
    /// The ground under it (m above sea level).
    pub ground: f64,
    pub kind: u8,
    pub variant: u8,
    /// The way its axis (its crossarms) runs, radians from x towards z.
    pub angle: f64,
    pub height: f64,
    /// Placed on the map (in the things list: solid, drawn with its chunk); else beyond
    /// the chunks, only drawn.
    pub placed: bool,
    /// The height it was given before the clearance (m).
    pub hashed: f64,
}

/// A span between two supports (by their places in `Lines::supports`), its conductor
/// count and whether it's high voltage (its earth wires strung over it).
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub a: usize,
    pub b: usize,
    pub wires: u8,
    pub hv: bool,
}

/// The lines' supports and spans.
pub struct Lines {
    pub supports: Vec<Support>,
    pub spans: Vec<Span>,
}

/// A line's way as read: its nodes, cables, voltage (V, the highest) and class.
struct LineWay {
    refs: Vec<i64>,
    cables: u8,
    voltage: f64,
    hv: bool,
}

/// What a segment of the network carries (the most of the ways along it).
#[derive(Clone, Copy)]
struct Carries {
    cables: u8,
    voltage: f64,
    hv: bool,
}

fn number_sum(v: &str) -> Option<f64> {
    let parts: Vec<f64> = (v.split(';'))
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    (!parts.is_empty()).then(|| parts.iter().sum())
}

fn number_max(v: &str) -> Option<f64> {
    (v.split(';'))
        .filter_map(|p| p.trim().parse::<f64>().ok())
        .reduce(f64::max)
}

fn metres(tags: &Tags, key: &str) -> Option<f64> {
    let v = tags.get(key)?.trim().trim_end_matches('m').trim();
    v.parse::<f64>().ok().filter(|h| h.is_finite() && *h > 0.0)
}

fn sub(a: Point, b: Point) -> Point {
    (a.0 - b.0, a.1 - b.1)
}

fn unit(a: Point) -> Point {
    let l = a.0.hypot(a.1).max(1e-12);
    (a.0 / l, a.1 / l)
}

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The lines' ways in `osm` (not underground, not a substation's busbars).
fn ways(osm: &Osm) -> BTreeMap<i64, LineWay> {
    let mut out = BTreeMap::new();
    for (&id, w) in &osm.ways {
        let tags = &w.meta.tags;
        if w.meta.deleted() {
            continue;
        }
        let t = |k: &str| tags.get(k).map(String::as_str);
        let hv = match t("power") {
            Some("line") => true,
            Some("minor_line") => false,
            _ => continue,
        };
        if t("location").is_some_and(|l| l.contains("underground"))
            || matches!(t("line"), Some("busbar" | "bay"))
        {
            continue;
        }
        let refs: Vec<i64> = (w.refs.iter())
            .copied()
            .filter(|r| osm.nodes.get(r).is_some_and(|n| !n.meta.deleted()))
            .collect();
        if refs.len() < 2 {
            continue;
        }
        let cables = t("cables")
            .and_then(number_sum)
            .unwrap_or(if hv { 6.0 } else { 3.0 });
        let voltage = (t("voltage").and_then(number_max)).unwrap_or(if hv { 110e3 } else { 20e3 });
        out.insert(
            id,
            LineWay {
                refs,
                cables: cables.clamp(1.0, 12.0) as u8,
                voltage,
                hv,
            },
        );
    }
    out
}

/// The lines in `osm`, their supports placed among what's on the map (after the tall
/// things, with the same `placer`; `rectangle` the map's, lower and upper corner). The
/// heights are the hashed ones: `settle` raises them for the clearance once the ground is
/// known. Also the placed supports as things (in a `Wayside`, as the objects by the way).
pub fn power(
    osm: &Osm,
    frame: &Frame,
    placer: &mut Placer,
    rectangle: (Point, Point),
) -> (Lines, Wayside) {
    let ways = ways(osm);
    // The lines' nodes: where, their tags.
    let mut nodes: BTreeMap<i64, (Point, Tags)> = BTreeMap::new();
    for w in ways.values() {
        for &id in &w.refs {
            let n = &osm.nodes[&id];
            nodes.insert(id, (frame.to_local(n.lat, n.lon), n.meta.tags.clone()));
        }
    }
    // A pole of no `material` or `design` is as most of its line's tagged ones are.
    for w in ways.values() {
        for key in ["material", "design"] {
            let mut count: BTreeMap<&str, usize> = BTreeMap::new();
            for id in &w.refs {
                if let Some(v) = osm.nodes[id].meta.tags.get(key) {
                    *count.entry(v.as_str()).or_default() += 1;
                }
            }
            let Some((most, _)) = count.into_iter().max_by_key(|&(v, n)| (n, Reverse(v))) else {
                continue;
            };
            for id in &w.refs {
                let tags = &mut nodes.get_mut(id).unwrap().1;
                if tags.get("power").is_some_and(|p| p == "pole") && !tags.contains_key(key) {
                    tags.insert(key.into(), most.into());
                }
            }
        }
    }
    // The network: segments by their ends (lower id first), each node's neighbours.
    let mut segments: BTreeMap<(i64, i64), Carries> = BTreeMap::new();
    for w in ways.values() {
        for pair in w.refs.windows(2) {
            if pair[0] == pair[1] {
                continue;
            }
            let key = (pair[0].min(pair[1]), pair[0].max(pair[1]));
            let c = segments.entry(key).or_insert(Carries {
                cables: 0,
                voltage: 0.0,
                hv: false,
            });
            c.cables = c.cables.max(w.cables);
            c.voltage = c.voltage.max(w.voltage);
            c.hv |= w.hv;
        }
    }
    // A minor line's span longer than `LONGEST_MINOR` misses poles in the map: poles
    // between, as many as make spans of about `MINOR_SPAN`, of its first end's material
    // and head.
    let long: Vec<((i64, i64), Carries)> = (segments.iter())
        .filter(|&(&(a, b), c)| !c.hv && distance(nodes[&a].0, nodes[&b].0) > LONGEST_MINOR)
        .map(|(&k, &c)| (k, c))
        .collect();
    let mut added = 0;
    for ((a, b), c) in long {
        segments.remove(&(a, b));
        let (pa, pb) = (nodes[&a].0, nodes[&b].0);
        let pieces = (distance(pa, pb) / MINOR_SPAN).ceil() as usize;
        let like = if nodes[&a].1.get("power").is_some_and(|p| p == "pole") {
            a
        } else {
            b
        };
        let tags: Tags = (nodes[&like].1.iter())
            .filter(|(k, _)| matches!(k.as_str(), "power" | "material" | "design"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut chain = vec![a];
        for k in 1..pieces {
            let t = k as f64 / pieces as f64;
            let p = (pa.0 + (pb.0 - pa.0) * t, pa.1 + (pb.1 - pa.1) * t);
            // (Its id from its point: negative, as no OSM node's.)
            let id = -((point_id(p) >> 2) as i64) - 1;
            nodes.insert(id, (p, tags.clone()));
            chain.push(id);
            added += 1;
        }
        chain.push(b);
        for w in chain.windows(2) {
            segments.insert((w[0].min(w[1]), w[0].max(w[1])), c);
        }
    }
    eprintln!("power lines: {added} poles added in minor lines' long spans");
    let local = |id: i64| nodes[&id].0;
    let mut next: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    for &(a, b) in segments.keys() {
        next.entry(a).or_default().insert(b);
        next.entry(b).or_default().insert(a);
    }
    // Which to keep: those on the map, and beyond it along the lines while the one before
    // lies within `BEYOND` of the last on the map (a Dijkstra from the map's).
    let on_map = |id: i64| (placer.inside)(local(id));
    let near_rectangle = |p: Point| {
        let (lo, hi) = rectangle;
        p.0 > lo.0 - FARTHEST
            && p.0 < hi.0 + FARTHEST
            && p.1 > lo.1 - FARTHEST
            && p.1 < hi.1 + FARTHEST
    };
    let mut along: BTreeMap<i64, f64> = BTreeMap::new();
    let mut heap = BinaryHeap::new();
    for &id in next.keys() {
        if on_map(id) {
            along.insert(id, 0.0);
            heap.push(Reverse((0u64, id)));
        }
    }
    let mut keep: BTreeSet<i64> = along.keys().copied().collect();
    while let Some(Reverse((mm, id))) = heap.pop() {
        let d = mm as f64 / 1000.0;
        if along.get(&id).is_some_and(|&e| e < d) || d >= BEYOND {
            continue;
        }
        for &n in &next[&id] {
            let e = d + distance(local(id), local(n));
            if !near_rectangle(local(n)) {
                continue;
            }
            keep.insert(n);
            if along.get(&n).is_none_or(|&old| e < old) {
                along.insert(n, e);
                heap.push(Reverse(((e * 1000.0) as u64, n)));
            }
        }
    }
    let kept_next = |id: i64| -> Vec<i64> {
        (next.get(&id).into_iter().flatten())
            .copied()
            .filter(|n| keep.contains(n))
            .collect()
    };
    // The walks: from every end or branch along the supports between; then rings.
    let mut walked: BTreeSet<(i64, i64)> = BTreeSet::new();
    let mut walks: Vec<Vec<i64>> = Vec::new();
    let walk_from = |start: i64, first: i64, walked: &mut BTreeSet<(i64, i64)>| {
        let mut walk = vec![start];
        let (mut prev, mut here) = (start, first);
        loop {
            walked.insert((prev.min(here), prev.max(here)));
            walk.push(here);
            let on = kept_next(here);
            if on.len() != 2 || here == start {
                break;
            }
            let to = if on[0] == prev { on[1] } else { on[0] };
            if walked.contains(&(here.min(to), here.max(to))) {
                break;
            }
            (prev, here) = (here, to);
        }
        walk
    };
    let ids: Vec<i64> = keep.iter().copied().collect();
    for pass in 0..2 {
        for &id in &ids {
            let on = kept_next(id);
            if pass == 0 && on.len() == 2 {
                continue;
            }
            for n in on {
                if !walked.contains(&(id.min(n), id.max(n))) {
                    let walk = walk_from(id, n, &mut walked);
                    walks.push(walk);
                }
            }
        }
    }
    // Each support's line direction, its turn (degrees) and how many spans meet there.
    let mut direction: BTreeMap<i64, (Point, f64, usize)> = BTreeMap::new();
    for walk in &walks {
        for (i, &id) in walk.iter().enumerate() {
            let degree = kept_next(id).len();
            if degree == 2 && i > 0 && i + 1 < walk.len() {
                let d_in = unit(sub(local(id), local(walk[i - 1])));
                let d_out = unit(sub(local(walk[i + 1]), local(id)));
                let turn = (d_in.0 * d_out.0 + d_in.1 * d_out.1)
                    .clamp(-1.0, 1.0)
                    .acos();
                let mid = unit((d_in.0 + d_out.0, d_in.1 + d_out.1));
                direction.insert(id, (mid, turn.to_degrees(), 2));
            } else if let Entry::Vacant(slot) = direction.entry(id) {
                // An end: along its one span; a branch: through the two spans most nearly
                // in line.
                let aways: Vec<Point> = (kept_next(id).iter())
                    .map(|&n| unit(sub(local(n), local(id))))
                    .collect();
                let d = if aways.len() == 1 {
                    let o = if i == 0 { 1.0 } else { -1.0 };
                    (aways[0].0 * o, aways[0].1 * o)
                } else {
                    let mut best = (f64::INFINITY, (1.0, 0.0));
                    for (j, a) in aways.iter().enumerate() {
                        for b in &aways[j + 1..] {
                            let dot = a.0 * b.0 + a.1 * b.1;
                            if dot < best.0 {
                                best = (dot, unit((b.0 - a.0, b.1 - a.1)));
                            }
                        }
                    }
                    best.1
                };
                slot.insert((d, 180.0, degree));
            }
        }
    }
    // What stands at each node.
    let mut supports: Vec<Support> = Vec::new();
    let mut index: BTreeMap<i64, usize> = BTreeMap::new();
    for &id in &ids {
        let Some(&(dir, turn, degree)) = direction.get(&id) else {
            continue;
        };
        let tags = &nodes[&id].1;
        let t = |k: &str| tags.get(k).map(String::as_str);
        let carried: Vec<Carries> = (kept_next(id).iter())
            .map(|&n| segments[&(id.min(n), id.max(n))])
            .collect();
        let hv = carried.iter().any(|c| c.hv);
        let cables = (carried.iter().filter(|c| c.hv == hv))
            .map(|c| c.cables)
            .max()
            .unwrap_or(3);
        let voltage = carried.iter().map(|c| c.voltage).fold(0.0, f64::max);
        let uid = id as u64;
        let strain = t("line_attachment").map(|a| a == "anchor");
        let (kind, variant, height) = if t("power") == Some("portal") {
            (
                thing::GANTRY,
                0,
                metres(tags, "height").unwrap_or(PORTAL).clamp(8.0, 30.0),
            )
        } else if hv {
            let design = match t("design") {
                Some("donau" | "two-level" | "donau_inverted") => 0,
                Some("one-level") => 1,
                Some("barrel" | "three-level") => 2,
                _ if cables == 4 => 1,
                _ => 0,
            };
            let anchor = strain.unwrap_or(false) || degree != 2 || turn > TOWER_ANGLE;
            let ehv = voltage >= 220e3;
            let (lo, hi) = TOWER_HEIGHTS[design as usize];
            let extra =
                if anchor { ANCHOR_TALLER } else { 0.0 } + if ehv { EHV_TALLER } else { 0.0 };
            let h = metres(tags, "height")
                .filter(|h| (15.0..=90.0).contains(h))
                .unwrap_or_else(|| lo + (hi - lo) * roll(uid, 3) + extra);
            (
                thing::PYLON,
                design + 3 * u8::from(anchor) + 6 * u8::from(ehv),
                h,
            )
        } else {
            let material = match t("material") {
                Some("concrete") => 1,
                Some("steel" | "metal") => 2,
                _ => 0,
            };
            let head = match t("design") {
                Some("triangle") => 1,
                Some(_) => 0,
                None => u8::from(material != 0),
            };
            let strong = strain.unwrap_or(false) || degree != 2 || turn > POLE_ANGLE;
            let (lo, hi) = POLE_HEIGHTS[material as usize];
            let h = metres(tags, "height")
                .filter(|h| (6.0..=25.0).contains(h))
                .unwrap_or_else(|| lo + (hi - lo) * roll(uid, 3));
            if material == 0 && strong {
                (thing::POLE_FRAME, head + 2 * u8::from(degree == 1), h)
            } else {
                (thing::POLE, material + 3 * head + 6 * u8::from(strong), h)
            }
        };
        // (The axis runs across the line: its front faces along it.)
        let axis = (-dir.1, dir.0);
        index.insert(id, supports.len());
        supports.push(Support {
            id,
            at: local(id),
            ground: f64::NAN,
            kind,
            variant,
            angle: axis.1.atan2(axis.0),
            height,
            placed: false,
            hashed: height,
        });
    }
    // Placed where they stand on the map, or moved off roads, houses … where they don't.
    let mut placed = Wayside {
        things: Vec::new(),
        dropped: Vec::new(),
        counts: BTreeMap::new(),
        skipped: BTreeMap::new(),
        moved: BTreeMap::new(),
        farthest: 0.0,
    };
    let mut dropped: BTreeSet<i64> = BTreeSet::new();
    for s in supports.iter_mut() {
        if !on_map(s.id) {
            continue;
        }
        let what = match s.kind {
            thing::PYLON => "power tower",
            thing::GANTRY => "power portal",
            _ => "power pole",
        };
        let front = (-s.angle.sin(), s.angle.cos());
        let piece = Piece::new(s.kind, s.variant, s.height);
        // (A tower moves off what it stands on in the open, further than a pole, which
        // moves to a road's verge.)
        let tower = s.kind == thing::PYLON;
        let before = placer.search;
        placer.search = if tower { TOWER_SEARCH } else { POLE_SEARCH };
        let result = placer.place(s.at, &[piece], None, Facing::Fixed(front), !tower);
        placer.search = before;
        match &result {
            Ok((things, _)) => {
                s.at = things[0].at;
                s.placed = true;
            }
            // (At the map's edge: drawn as beyond it.)
            Err("off the map") => {
                *placed
                    .skipped
                    .entry("supports at the map's edge, not solid")
                    .or_default() += 1;
                continue;
            }
            Err(_) => {
                dropped.insert(s.id);
            }
        }
        placed.record(what, s.id, s.at, result);
    }
    // The spans along the walks, past a dropped support.
    let mut spans = Vec::new();
    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    for walk in &walks {
        let mut last: Option<(i64, Carries)> = None;
        for (i, &id) in walk.iter().enumerate() {
            let carries = (i > 0).then(|| segments[&(id.min(walk[i - 1]), id.max(walk[i - 1]))]);
            if dropped.contains(&id) {
                if let (Some((from, c)), Some(here)) = (last, carries) {
                    last = Some((from, more(c, here)));
                }
                continue;
            }
            if let Some((from, c)) = last {
                let c = carries.map_or(c, |here| more(c, here));
                let (a, b) = (index[&from], index[&id]);
                if seen.insert((a.min(b), a.max(b))) {
                    spans.push(Span {
                        a,
                        b,
                        wires: c.cables,
                        hv: c.hv,
                    });
                }
            }
            last = Some((
                id,
                Carries {
                    cables: 0,
                    voltage: 0.0,
                    hv: false,
                },
            ));
        }
    }
    // (Supports without a span left, and the dropped ones, go.)
    let mut used = vec![false; supports.len()];
    for s in &spans {
        used[s.a] = true;
        used[s.b] = true;
    }
    let mut renumber = vec![usize::MAX; supports.len()];
    let mut kept = Vec::new();
    for (i, s) in supports.into_iter().enumerate() {
        if used[i] && !dropped.contains(&s.id) {
            renumber[i] = kept.len();
            kept.push(s);
        }
    }
    for s in &mut spans {
        (s.a, s.b) = (renumber[s.a], renumber[s.b]);
    }
    (
        Lines {
            supports: kept,
            spans,
        },
        placed,
    )
}

/// What a span past a dropped support carries: the most of both.
fn more(a: Carries, b: Carries) -> Carries {
    Carries {
        cables: a.cables.max(b.cables),
        voltage: a.voltage.max(b.voltage),
        hv: a.hv || b.hv,
    }
}

/// The lowest conductor's height above a support's ground (m).
fn lowest(s: &Support) -> f64 {
    power::head(s.kind, s.variant, s.height).map_or(s.height, |h| h.lowest())
}

/// The least clearance under a span's lowest wire (m), over the ground `on_map` knows.
pub fn clearance(a: &Support, b: &Support, hv: bool, on_map: &dyn Fn(Point) -> Option<f64>) -> f64 {
    let length = distance(a.at, b.at);
    let catenary = if hv {
        power::CATENARY_HV
    } else {
        power::CATENARY_MINOR
    };
    let sag = power::sag(length, catenary);
    let (ya, yb) = (a.ground + lowest(a), b.ground + lowest(b));
    let steps = (length / 4.0).ceil().max(2.0) as usize;
    let mut least = f64::INFINITY;
    for k in 0..=steps {
        let t = k as f64 / steps as f64;
        let p = (
            a.at.0 + (b.at.0 - a.at.0) * t,
            a.at.1 + (b.at.1 - a.at.1) * t,
        );
        if let Some(g) = on_map(p) {
            let y = ya + (yb - ya) * t - 4.0 * sag * t * (1.0 - t);
            least = least.min(y - g);
        }
    }
    least
}

/// The supports' ground (`on_map` the map's ground where it has chunks, `lidar` the raw
/// ground elsewhere if known), then their heights raised till the spans keep the
/// clearance. Returns the spans still short of it (m short, the span).
pub fn settle(
    lines: &mut Lines,
    on_map: &dyn Fn(Point) -> Option<f64>,
    lidar: &dyn Fn(Point) -> Option<f64>,
) -> Vec<(f64, usize)> {
    for s in lines.supports.iter_mut() {
        s.ground = on_map(s.at).or_else(|| lidar(s.at)).unwrap_or(f64::NAN);
    }
    // (Beyond the lidar: a neighbour's ground, as far as the spans reach.)
    for _ in 0..lines.spans.len() {
        let mut changed = false;
        for span in &lines.spans {
            let (a, b) = (lines.supports[span.a].ground, lines.supports[span.b].ground);
            if a.is_nan() && !b.is_nan() {
                lines.supports[span.a].ground = b;
                changed = true;
            } else if b.is_nan() && !a.is_nan() {
                lines.supports[span.b].ground = a;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for s in lines.supports.iter_mut().filter(|s| s.ground.is_nan()) {
        s.ground = 0.0;
    }
    for _ in 0..12 {
        let mut short = false;
        for span in &lines.spans {
            let aim = if span.hv { AIM_HV } else { AIM_MINOR };
            let (a, b) = (&lines.supports[span.a], &lines.supports[span.b]);
            let gap = aim - clearance(a, b, span.hv, on_map);
            if gap > 0.01 {
                short = true;
                for i in [span.a, span.b] {
                    let s = &mut lines.supports[i];
                    let most = s.hashed + RAISE_MOST[usize::from(s.kind != thing::PYLON)];
                    // (A tower's arms are at shares of its height: raise it by more.)
                    let by = if s.kind == thing::PYLON {
                        gap / 0.6
                    } else {
                        gap
                    };
                    s.height = (s.height + by.min(2.0)).min(most);
                }
            }
        }
        if !short {
            break;
        }
    }
    (lines.spans.iter().enumerate())
        .filter_map(|(i, span)| {
            let aim = if span.hv { AIM_HV } else { AIM_MINOR };
            let (a, b) = (&lines.supports[span.a], &lines.supports[span.b]);
            let gap = aim - clearance(a, b, span.hv, on_map);
            (gap > 0.01).then_some((gap, i))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::class;
    use crate::plots::Map;

    /// A minor line of four poles turning at the third and a tower line: the poles turned
    /// across the line (the angle one bisecting it, strong), the spans in line order, the
    /// ends strong; a support beyond the map kept but not placed.
    #[test]
    fn lines_are_read_and_their_supports_turned() {
        // 1e-3 degrees are 111 m north, 72 m east here.
        let xml = "<?xml version='1.0' encoding='UTF-8'?>\n<osm version='0.6'>\n\
            <node id='1' version='1' lat='50.0' lon='10.8'><tag k='power' v='pole' /></node>\n\
            <node id='2' version='1' lat='50.0' lon='10.801'><tag k='power' v='pole' />\
            <tag k='material' v='wood' /></node>\n\
            <node id='3' version='1' lat='50.0' lon='10.802'><tag k='power' v='pole' />\
            <tag k='material' v='wood' /></node>\n\
            <node id='4' version='1' lat='50.001' lon='10.802'><tag k='power' v='pole' />\
            <tag k='material' v='concrete' /></node>\n\
            <way id='5' version='1'><nd ref='1' /><nd ref='2' /><nd ref='3' /><nd ref='4' />\
            <tag k='power' v='minor_line' /><tag k='cables' v='3' /></way>\n\
            <node id='6' version='1' lat='50.003' lon='10.8'><tag k='power' v='tower' />\
            <tag k='design' v='one-level' /></node>\n\
            <node id='7' version='1' lat='50.003' lon='10.805'><tag k='power' v='tower' /></node>\n\
            <node id='8' version='1' lat='50.003' lon='10.810'><tag k='power' v='tower' /></node>\n\
            <way id='9' version='1'><nd ref='6' /><nd ref='7' /><nd ref='8' />\
            <tag k='power' v='line' /><tag k='voltage' v='110000' /><tag k='cables' v='6' /></way>\n\
            </osm>\n";
        let osm = Osm::parse(xml).unwrap();
        let frame = Frame::around(50.0, 10.8);
        let land = |_: Point| class::MEADOW;
        let map = Map::new(&[], &[], &[], &[], &[], &land);
        let last = frame.to_local(50.003, 10.810);
        let inside = move |p: Point| distance(p, last) > 10.0;
        let mut placer = Placer::new(&map, &[], &[], &[], &inside);
        let (lines, placed) = power(&osm, &frame, &mut placer, ((-1e4, -1e4), (1e4, 1e4)));
        let of = |id: i64| lines.supports.iter().find(|s| s.id == id).unwrap();
        assert_eq!(lines.supports.len(), 7);
        assert_eq!(lines.spans.len(), 5);
        // Along x: the axis across, along z.
        assert!(of(2).angle.sin().abs() > 0.99, "{:?}", of(2));
        assert_eq!(of(2).kind, thing::POLE);
        // The angle pole bisects the turn of 90° (the grid turned a little off north), a
        // wooden A-frame.
        let a = of(3).angle.rem_euclid(std::f64::consts::PI);
        assert!(
            (a - std::f64::consts::FRAC_PI_4 * 3.0).abs() < 0.05
                || (a - std::f64::consts::FRAC_PI_4).abs() < 0.05,
            "{a}"
        );
        assert_eq!((of(3).kind, of(3).variant), (thing::POLE_FRAME, 0));
        assert_eq!((of(1).kind, of(1).variant), (thing::POLE_FRAME, 2));
        // The concrete end pole: strong, with a triangle head.
        assert_eq!((of(4).kind, of(4).variant), (thing::POLE, 1 + 3 + 6));
        assert_eq!((of(6).kind, of(6).variant % 3), (thing::PYLON, 1));
        assert_eq!(of(7).variant, 0);
        assert!(of(7).height >= 30.0);
        assert!(!of(8).placed && of(7).placed);
        assert_eq!(placed.things.len(), 6);
        let span = lines.spans.iter().find(|s| s.hv).unwrap();
        assert_eq!(span.wires, 6);
    }

    /// On a hill between two poles the clearance raises them.
    #[test]
    fn supports_rise_for_the_clearance() {
        let pole = |x: f64| Support {
            id: 1,
            at: (x, 0.0),
            ground: f64::NAN,
            kind: thing::POLE,
            variant: 0,
            angle: std::f64::consts::FRAC_PI_2,
            height: 9.0,
            placed: true,
            hashed: 9.0,
        };
        let mut lines = Lines {
            supports: vec![pole(0.0), pole(100.0)],
            spans: vec![Span {
                a: 0,
                b: 1,
                wires: 3,
                hv: false,
            }],
        };
        let hill = |p: Point| Some(4.0 * (1.0 - ((p.0 - 50.0) / 50.0).powi(2)).max(0.0));
        let short = settle(&mut lines, &hill, &|_| None);
        assert!(short.is_empty(), "{short:?}");
        assert!(lines.supports[0].height > 10.0);
        let (a, b) = (&lines.supports[0], &lines.supports[1]);
        assert!(clearance(a, b, false, &hill) >= AIM_MINOR - 0.01);
    }
}
