//! Cemeteries (`landuse=cemetery`, `amenity=grave_yard`; closed ways on the map's chunks,
//! one inside another left to the outer): German village cemeteries, laid out from the
//! cemetery's id alone (the same map bakes the same graves). User's decisions: graves
//! solid (a cemetery is closed to cars in effect), no people.
//! - **Paths**: a main gravel path (`MAIN` wide) from the gate (a `barrier` node of a gate
//!   or entrance on its outline, else the outline's point nearest a road for cars) along
//!   whichever of its fitted rectangle's axes points most inward, to where it leaves the
//!   cemetery; side paths (`SIDE` wide) across it every `BLOCK`, out to its outline. Both
//!   are patches of gravel (`format::pitch::sport::PATH`).
//! - **Graves** in the blocks between side paths: two rows back to back, each grave's
//!   foot at a side path, its head stone at the rows' middle; side by side in `SLOT`s out
//!   from the main path. Per slot by hash: empty (`EMPTY`), a single grave, a double one
//!   (two slots) or an urn grave; the bed, the stone's shape and colour and a lantern
//!   hashed too (`format::thing::GRAVES`). A grave keeps `WALL` in from the outline (the
//!   wall or hedge is usually a mapped barrier), `CHAPEL` off buildings (chapels), and
//!   off what `wayside::Placer` keeps things off (roads, paths, barriers, other objects but
//!   graves, the trees).
//! - **Trees** first (the graves keep off them): a pair of thuja or cypress columns
//!   inside the gate by the main path, a hashed few more along it, and an old broadleaf
//!   or two by the chapel or in an open spot.

use std::collections::BTreeMap;

use crate::Point;
use crate::format::pitch::{sport, surface};
use crate::format::thing;
use crate::gardens::{Plant, PlantKind, roll};
use crate::geometry::{add, dot, perp, scale, to_segment};
use crate::osm::{Frame, Osm};
use crate::sport::{Patch, min_rect};
use crate::things::Thing;
use crate::wayside::{Placer, Wayside, road_by};

/// The main path's and the side paths' widths (m).
const MAIN: f64 = 2.4;
const SIDE: f64 = 1.4;
/// A grave's length (m) and the gap between two rows' head stones; a block between side
/// paths is two rows and that gap.
const GRAVE: f64 = 2.0;
const HEADS: f64 = 0.3;
const BLOCK: f64 = SIDE + 2.0 * GRAVE + HEADS;
/// A grave's place across its row (m), and the first one's gap off the main path's edge.
const SLOT: f64 = 1.25;
const OFF_MAIN: f64 = 0.4;
/// The share of empty slots, of double graves and of urn graves (the rest single).
const EMPTY: f64 = 0.16;
const DOUBLE: f64 = 0.16;
const URN: f64 = 0.12;
/// The share of graves with a lantern.
const LANTERN: f64 = 0.3;
/// A grave keeps this far in from the outline, and off buildings (m).
const WALL: f64 = 0.9;
const CHAPEL: f64 = 1.5;
/// A gate on the outline is this near it (m).
const GATE: f64 = 4.0;
/// Room kept round a column's and an old tree's trunk (m), and their heights.
const COLUMN_ROOM: f64 = 0.6;
const OLD_ROOM: f64 = 2.0;
const COLUMN: (f64, f64) = (5.0, 9.0);
const OLD: (f64, f64) = (17.0, 23.0);
/// The share of the blocks with a column at the main path.
const MORE_COLUMNS: f64 = 0.3;

/// The cemeteries: their graves (things), paths (patches), trees, and outlines (what
/// the open country keeps off).
pub struct Cemeteries {
    pub wayside: Wayside,
    pub paths: Vec<Patch>,
    pub plants: Vec<Plant>,
    pub outlines: Vec<Vec<Point>>,
}

/// Whether `p` lies inside `ring` at least `margin` in from its outline.
fn within(ring: &[Point], p: Point, margin: f64) -> bool {
    crate::geometry::inside(ring, p)
        && (0..ring.len().saturating_sub(1)).all(|i| to_segment(p, ring[i], ring[i + 1]) >= margin)
}

/// How far a ray from `from` along `dir` stays inside `ring` (in 0.5 m steps, at most
/// `most`).
fn reach(ring: &[Point], from: Point, dir: Point, most: f64) -> f64 {
    let mut d = 0.0;
    while d + 0.5 <= most && crate::geometry::inside(ring, add(from, scale(dir, d + 0.5))) {
        d += 0.5;
    }
    d
}

/// A strip of path from `a` to `b`, `width` wide: a closed ring.
fn strip(a: Point, b: Point, width: f64) -> Vec<Point> {
    let d = (b.0 - a.0, b.1 - a.1);
    let l = dot(d, d).sqrt().max(1e-9);
    let n = scale(perp((d.0 / l, d.1 / l)), width / 2.0);
    let m = scale(n, -1.0);
    vec![add(a, n), add(b, n), add(b, m), add(a, m), add(a, n)]
}

pub fn cemeteries(osm: &Osm, frame: &Frame, placer: &mut Placer) -> Cemeteries {
    let mut out = Cemeteries {
        wayside: Wayside {
            things: Vec::new(),
            dropped: Vec::new(),
            counts: BTreeMap::new(),
            skipped: BTreeMap::new(),
            moved: BTreeMap::new(),
            farthest: 0.0,
        },
        paths: Vec::new(),
        plants: Vec::new(),
        outlines: Vec::new(),
    };
    let local = |id: &i64| {
        let n = osm.nodes.get(id).filter(|n| !n.meta.deleted())?;
        Some(frame.to_local(n.lat, n.lon))
    };
    // The cemeteries on the map, the biggest first (one inside another is left out).
    let mut found: Vec<(f64, i64, Vec<Point>)> = Vec::new();
    for (&id, way) in osm.ways.iter().filter(|(_, w)| !w.meta.deleted()) {
        let tags = &way.meta.tags;
        let cemetery = tags.get("landuse").is_some_and(|v| v == "cemetery")
            || tags.get("amenity").is_some_and(|v| v == "grave_yard");
        if !cemetery || way.refs.len() < 4 || way.refs.first() != way.refs.last() {
            continue;
        }
        let ring: Vec<Point> = way.refs.iter().filter_map(local).collect();
        if ring.len() < 4 || !ring.iter().all(|&p| (placer.inside)(p)) {
            *out.wayside
                .skipped
                .entry("cemeteries off the map's chunks")
                .or_default() += 1;
            continue;
        }
        let area = (0..ring.len() - 1)
            .map(|i| ring[i].0 * ring[i + 1].1 - ring[i + 1].0 * ring[i].1)
            .sum::<f64>()
            .abs()
            / 2.0;
        found.push((area, id, ring));
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    // The gates and entrances.
    let gates: Vec<Point> = (osm.nodes.values())
        .filter(|n| !n.meta.deleted())
        .filter(|n| {
            n.meta.tags.get("barrier").is_some_and(|b| {
                matches!(
                    b.as_str(),
                    "gate" | "entrance" | "kissing_gate" | "swing_gate" | "wicket_gate"
                )
            })
        })
        .map(|n| frame.to_local(n.lat, n.lon))
        .collect();
    let mut done: Vec<Vec<Point>> = Vec::new();
    for (_, id, ring) in found {
        let n = ring.len() as f64;
        let middle = ring
            .iter()
            .fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
        if done.iter().any(|d| crate::geometry::inside(d, middle)) {
            *out.wayside
                .skipped
                .entry("cemeteries inside cemeteries")
                .or_default() += 1;
            continue;
        }
        lay_out(id as u64, &ring, &gates, placer, &mut out);
        out.outlines.push(ring.clone());
        done.push(ring);
    }
    out
}

/// One cemetery's paths, trees and graves.
fn lay_out(id: u64, ring: &[Point], gates: &[Point], placer: &mut Placer, out: &mut Cemeteries) {
    let (centre, axis, _) = min_rect(&ring[..ring.len() - 1]);
    let on_outline = |p: Point| {
        (0..ring.len() - 1)
            .map(|i| to_segment(p, ring[i], ring[i + 1]))
            .fold(f64::MAX, f64::min)
    };
    // The gate: a mapped one on the outline, else the outline's point nearest a road for
    // cars (every metre along it).
    let mapped = (gates.iter())
        .filter(|&&g| on_outline(g) < GATE)
        .min_by(|a, b| on_outline(**a).total_cmp(&on_outline(**b)))
        .copied();
    let gate = mapped.unwrap_or_else(|| {
        let mut best = (f64::MAX, ring[0]);
        for i in 0..ring.len() - 1 {
            let (a, b) = (ring[i], ring[i + 1]);
            let steps = ((b.0 - a.0).hypot(b.1 - a.1).ceil() as usize).max(1);
            for k in 0..steps {
                let p = add(a, scale((b.0 - a.0, b.1 - a.1), k as f64 / steps as f64));
                if let Some((edge, r, ..)) = road_by(placer.map.roads, p)
                    && !placer.map.roads[r].path
                    && edge < best.0
                {
                    best = (edge, p);
                }
            }
        }
        best.1
    });
    // The main path's way in: the rectangle's axis pointing most inward.
    let inward = (centre.0 - gate.0, centre.1 - gate.1);
    let side_axis = perp(axis);
    let along = if dot(axis, inward).abs() >= dot(side_axis, inward).abs() {
        scale(axis, dot(axis, inward).signum())
    } else {
        scale(side_axis, dot(side_axis, inward).signum())
    };
    let across = perp(along);
    // From just outside the gate (its node may lie a little in or out) to where it leaves,
    // its line kept off the rectangle's sides (a gate in a corner).
    let (_, _, half) = min_rect(&ring[..ring.len() - 1]);
    let room = if dot(along, axis).abs() > 0.5 {
        half.1
    } else {
        half.0
    } - MAIN;
    let off = (gate.0 - centre.0, gate.1 - centre.1);
    let s_gate = dot(off, across).clamp(-room.max(0.0), room.max(0.0));
    let gate = add(
        add(centre, scale(along, dot(off, along))),
        scale(across, s_gate),
    );
    let start = add(gate, scale(along, -1.0));
    let first_in = (0..40)
        .map(|k| k as f64 * 0.5)
        .find(|&d| crate::geometry::inside(ring, add(start, scale(along, d))))
        .unwrap_or(0.0);
    let start = add(start, scale(along, first_in));
    let length = reach(ring, start, along, 2000.0);
    if length < 6.0 {
        eprintln!("cemetery way {id}: no room for a path from its gate");
        *out.wayside
            .skipped
            .entry("cemeteries too small")
            .or_default() += 1;
        return;
    }
    let end = add(start, scale(along, length));
    out.paths.push(Patch::new(
        sport::PATH,
        surface::GRAVEL,
        vec![strip(start, end, MAIN)],
    ));
    let to_world = |t: f64, s: f64| add(add(start, scale(along, t)), scale(across, s));
    // Trees first: columns inside the gate, along the main path; an old tree or two.
    let mut plant = |placer: &mut Placer, at: Point, kind: PlantKind, size: f64, room: f64| {
        let probe = Thing::new(thing::URN_GRAVE, at, 0.0);
        let clear = within(ring, at, 1.0)
            && placer.why_not(&probe).is_none()
            && placer.map.house_at(at, room + 1.0, |_| false).is_none();
        if clear {
            placer.reserve(at, room);
            out.plants.push(Plant {
                at,
                kind,
                size,
                crown: 0.0,
            });
        }
        clear
    };
    let column = |salt: u64| COLUMN.0 + (COLUMN.1 - COLUMN.0) * roll(id, salt);
    let edge = MAIN / 2.0 + 0.5;
    for side in [-1.0, 1.0] {
        plant(
            placer,
            to_world(1.5, side * edge),
            PlantKind::Column,
            column(1),
            COLUMN_ROOM,
        );
    }
    let blocks = ((length - SIDE) / BLOCK).floor().max(0.0) as usize;
    for b in 0..blocks {
        if roll(id, 100 + b as u64) < MORE_COLUMNS {
            // (At the head of the block's rows, beside the main path.)
            let t = b as f64 * BLOCK + SIDE + GRAVE + HEADS / 2.0;
            let side = if roll(id, 200 + b as u64) < 0.5 {
                -1.0
            } else {
                1.0
            };
            plant(
                placer,
                to_world(t, side * edge),
                PlantKind::Column,
                column(b as u64),
                COLUMN_ROOM,
            );
        }
    }
    // The old trees: by the chapel if there is one, else in the open (tried round the
    // middle, hashed).
    let area = (0..ring.len() - 1)
        .map(|i| ring[i].0 * ring[i + 1].1 - ring[i + 1].0 * ring[i].1)
        .sum::<f64>()
        .abs()
        / 2.0;
    let old_trees = if area > 4000.0 { 2 } else { 1 };
    let chapel = (0..placer.map.houses.len()).find(|&h| {
        let o = placer.map.houses[h].outline;
        !o.is_empty() && o.iter().all(|&p| crate::geometry::inside(ring, p))
    });
    let mut planted = 0;
    for k in 0..40u64 {
        if planted == old_trees {
            break;
        }
        let at = match chapel {
            Some(h) if k < 16 => {
                let o = placer.map.houses[h].outline;
                let n = o.len() as f64;
                let c = o
                    .iter()
                    .fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
                let a = roll(id, 300 + k) * std::f64::consts::TAU;
                let r = o
                    .iter()
                    .map(|p| (p.0 - c.0).hypot(p.1 - c.1))
                    .fold(0.0, f64::max);
                add(c, scale((a.cos(), a.sin()), r + 4.0))
            }
            _ => {
                let (u, v) = (roll(id, 400 + k) - 0.5, roll(id, 500 + k) - 0.5);
                add(
                    add(centre, scale(axis, u * half.0 * 1.6)),
                    scale(side_axis, v * half.1 * 1.6),
                )
            }
        };
        let size = OLD.0 + (OLD.1 - OLD.0) * roll(id, 600 + k);
        if plant(placer, at, PlantKind::Broadleaf, size, OLD_ROOM) {
            planted += 1;
        }
    }
    // The side paths, and the graves in the blocks between them.
    for b in 0..=blocks {
        let t0 = b as f64 * BLOCK;
        // The side path at the block's start (the first at the gate's end too).
        let middle = t0 + SIDE / 2.0;
        if middle < length {
            for side in [-1.0, 1.0] {
                let from = to_world(middle, side * MAIN / 2.0);
                let dir = scale(across, side);
                let far = reach(ring, from, dir, 2000.0);
                if far > 1.0 {
                    out.paths.push(Patch::new(
                        sport::PATH,
                        surface::GRAVEL,
                        vec![strip(from, add(from, scale(dir, far)), SIDE)],
                    ));
                }
            }
        }
        // Two rows each side of the main path: the first's feet at this path, the
        // second's at the next.
        let head = t0 + SIDE + GRAVE + HEADS / 2.0;
        for row in 0..4u64 {
            let sign = if row % 2 == 0 { -1.0 } else { 1.0 };
            let side = if row < 2 { -1.0 } else { 1.0 };
            let (mut j, mut misses) = (0u64, 0);
            while misses < 6 && j < 400 {
                // Its rolls, from the cemetery's id and its block, row and slot.
                let slot = (b as u64) << 20 | row << 16 | j;
                let draw = |k: u64| roll(id, slot * 8 + k);
                let r = draw(0);
                let double = (EMPTY..EMPTY + DOUBLE).contains(&r);
                let urn = (EMPTY + DOUBLE..EMPTY + DOUBLE + URN).contains(&r);
                let span = if double { 2 } else { 1 };
                let s = side * (MAIN / 2.0 + OFF_MAIN + (j as f64 + span as f64 / 2.0) * SLOT);
                j += span;
                let (kind, length) = if double {
                    (thing::DOUBLE_GRAVE, GRAVE)
                } else if urn {
                    (thing::URN_GRAVE, 1.0)
                } else {
                    (thing::GRAVE, GRAVE)
                };
                // Its head at the rows' middle, its axis from its head to its foot.
                let at = to_world(head + sign * (HEADS / 2.0 + length / 2.0 - 0.05), s);
                let axis = scale(along, sign);
                let pick = |k: u64| (draw(k) * 4.0) as u8 & 3;
                let variant =
                    pick(1) | pick(2) << 2 | pick(3) << 4 | u8::from(draw(4) < LANTERN) << 6;
                let tall = draw(5);
                let height = match (variant >> 2) & 3 {
                    2 => 1.0 + 0.4 * tall,
                    3 => 0.75 + 0.2 * tall,
                    _ if urn => 0.55 + 0.25 * tall,
                    _ => 0.85 + 0.45 * tall,
                };
                let grave = Thing {
                    kind,
                    variant,
                    at,
                    angle: axis.1.atan2(axis.0),
                    height,
                };
                let inside = (grave.samples(0.0).iter()).all(|&p| {
                    within(ring, p, WALL) && placer.map.house_at(p, CHAPEL, |_| false).is_none()
                });
                if !inside {
                    // (Past the outline: the row ends after a few misses.)
                    misses += 1;
                    continue;
                }
                misses = 0;
                let graves = |k: u8| (thing::GRAVES..thing::SOLAR).contains(&usize::from(k));
                if r < EMPTY || placer.why_not_among(&grave, graves).is_some() {
                    continue;
                }
                placer.take(&grave);
                out.wayside.things.push(grave);
                let count = out.wayside.counts.entry("grave").or_default();
                count[0] += 1;
                count[1] += 1;
            }
        }
    }
}
