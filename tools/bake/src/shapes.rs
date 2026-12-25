//! The map's buildings given the survey's shapes (LoD2, `lod2.rs`): OSM stays in charge of
//! what exists and what it is (kind, colours, levels); the survey only gives the shape.
//!
//! Matching, by footprint overlap (sampled on a grid, `STEP`):
//! - Each survey building goes to the OSM building (a whole outline, all its split
//!   pieces) it overlaps most, if that covers `TAKEN` of the survey building's footprint
//!   or the survey building `TAKEN` of the OSM one's; else it is left out (OSM is in
//!   charge). Its footprint still masks the canopy (`canopy.rs`).
//! - An OSM building takes the shape of the survey buildings that went to it (several:
//!   one shape of several parts) when they cover `COVERED` of its outline; else it keeps
//!   the fitted box and they are left out.
//! - An OSM building without survey buildings of its own whose outline is covered
//!   `COVERED` by another's shape (one survey building over two OSM ones, a terrace the
//!   survey doesn't split) is merged into that shape: it draws nothing and has no
//!   collision of its own; the shape takes the looks of the building it went to.
//! - Roads are cleared off the shapes' footprints as off the OSM outlines
//!   (`clearance.rs`, the union of both); a shape a road still runs into farther than
//!   into the OSM outline is dropped (its building keeps the fitted box), listed in the
//!   conflicts file. So is a shape reaching past its OSM outline by `PAST_OSM` within
//!   `NEAR_ROAD` of a road for cars: the road was laid out by the OSM outline (its fences,
//!   lanterns and the AI drivers' lines; a house standing nearer trapped a bot).
//!
//! Heights: the survey's heights are kept relative to the mean of the bake's ground
//! (`height_at`, before roads and lots move it) at the points of the footprint's first
//! ring; the game adds its own ground's mean at the same points, so a house stands as
//! high over the ground as it really does, wherever the bake moved the ground.
//! Every face is triangulated here (ear clipping in its plane; holes bridged in), its
//! points going round counter-clockwise seen from outside.

use std::collections::HashMap;

use crate::Point;
use crate::lod2::{Lod2, P3, Purpose, Surface};

/// Overlap is measured on a grid this fine (m; coarser for big footprints, `MOST_SAMPLES`).
const STEP: f64 = 0.25;
const MOST_SAMPLES: f64 = 20_000.0;
/// A survey building goes to an OSM one covering this share of it, or which it covers
/// this share of.
const TAKEN: f64 = 0.5;
/// An OSM building takes the shape when its survey buildings cover this share of it (and
/// is merged into another's when that covers this share).
const COVERED: f64 = 0.5;
/// Index cells (m).
const CELL: f64 = 16.0;
/// A shape a road runs into this much farther (m) than into the OSM outline is dropped.
pub const ROAD_SLACK: f64 = 0.0;

/// A face: a roof's or a wall's, its points (x, z, height over the reference) and
/// triangles.
pub struct Face {
    pub roof: bool,
    pub points: Vec<[f64; 3]>,
    pub triangles: Vec<[u16; 3]>,
}

/// One survey building of a shape.
pub struct Part {
    /// The survey building's id (`Lod2::id`).
    pub id: u64,
    /// The footprint's rings (even-odd), local metres.
    pub footprint: Vec<Vec<Point>>,
    /// The survey's ground over the reference (m).
    pub ground: f64,
    pub faces: Vec<Face>,
    /// What the survey says it's for, and whether it has an address of its own.
    pub purpose: Purpose,
    pub address: bool,
    /// New in the land register (`Lod2::young`).
    pub young: bool,
    /// What it's drawn as (`houses`' kinds), its roof's tone (`roofs.rs`) and which way
    /// its door or gate faces: set once all of them are known (`purpose.rs`).
    pub kind: u8,
    pub tone: u8,
    pub way: Option<Point>,
}

impl Part {
    /// Its footprint's area (m²).
    pub fn area(&self) -> f64 {
        area(&self.footprint[0])
    }

    /// Its roof faces' points: over the ground (m).
    pub fn heights(&self) -> impl Iterator<Item = f64> + '_ {
        (self.faces.iter().filter(|f| f.roof))
            .flat_map(|f| &f.points)
            .map(|p| p[2] - self.ground)
    }

    /// Its lowest eave over the ground (m).
    pub fn eave(&self) -> f64 {
        self.heights().fold(f64::MAX, f64::min).min(100.0)
    }

    /// Its roof's pitch (degrees): the mean over its faces by their area.
    pub fn pitch(&self) -> f64 {
        let (mut sum, mut all) = (0.0, 0.0);
        for f in self.faces.iter().filter(|f| f.roof) {
            let n = newell(&f.points);
            let size = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
            sum += (n[2].abs() / size).acos().to_degrees() * size;
            all += size;
        }
        sum / f64::max(all, 1e-9)
    }
}

/// A building's real shape.
pub struct Shape {
    /// The building whose looks it takes (the first piece of the OSM outline it went to).
    pub building: usize,
    /// Every building it stands for (the pieces of that outline and of those merged).
    pub covers: Vec<usize>,
    pub parts: Vec<Part>,
}

/// What the matching found, for the log.
#[derive(Default, Debug)]
pub struct Counts {
    pub survey: usize,
    pub on_map: usize,
    pub left_out: usize,
    pub osm: usize,
    pub shaped: usize,
    pub merged: usize,
    pub thin: usize,
}

/// A survey building in local metres.
struct Local {
    id: u64,
    purpose: Purpose,
    address: bool,
    young: bool,
    footprint: Vec<Vec<Point>>,
    ground: f64,
    walls: Vec<Surface>,
    roofs: Vec<Surface>,
    lo: Point,
    hi: Point,
}

/// The shapes of the map's buildings. `pieces`: per building of the map (a piece of an
/// outline), its OSM id and outline; `local`: UTM to local metres; `on_map`: whether a
/// point is on the map's chunks; `ground`: the bake's ground at a point (local).
pub fn shapes(
    survey: &[Lod2],
    pieces: &[(u64, &[Point])],
    local: &dyn Fn(f64, f64) -> Point,
    on_map: &dyn Fn(Point) -> bool,
    ground: &dyn Fn(Point) -> f64,
) -> (Vec<Shape>, Vec<Vec<Point>>, Counts) {
    let mut counts = Counts {
        survey: survey.len(),
        ..Default::default()
    };
    let to_local = |s: &Surface| -> Surface {
        Surface {
            rings: (s.rings.iter())
                .map(|r| {
                    r.iter()
                        .map(|p| {
                            let (x, z) = local(p[0], p[1]);
                            [x, z, p[2]]
                        })
                        .collect()
                })
                .collect(),
        }
    };
    let buildings: Vec<Local> = (survey.iter())
        .filter_map(|b| {
            let footprint: Vec<Vec<Point>> = (b.grounds.iter())
                .flat_map(|g| g.rings.iter())
                .map(|r| r.iter().map(|p| local(p[0], p[1])).collect())
                .collect();
            if footprint.is_empty() || !footprint.iter().flatten().all(|&p| on_map(p)) {
                return None;
            }
            let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
            for p in footprint.iter().flatten() {
                lo = (lo.0.min(p.0), lo.1.min(p.1));
                hi = (hi.0.max(p.0), hi.1.max(p.1));
            }
            Some(Local {
                id: b.id,
                purpose: b.purpose,
                address: b.address,
                young: b.young,
                footprint,
                ground: b.ground(),
                walls: b.walls.iter().map(to_local).collect(),
                roofs: b.roofs.iter().map(to_local).collect(),
                lo,
                hi,
            })
        })
        .collect();
    counts.on_map = buildings.len();

    // The OSM buildings: their pieces by id, in the order they first come.
    let mut order: Vec<u64> = Vec::new();
    let mut of_id: HashMap<u64, Vec<usize>> = HashMap::new();
    for (k, (id, _)) in pieces.iter().enumerate() {
        of_id
            .entry(*id)
            .or_insert_with(|| {
                order.push(*id);
                Vec::new()
            })
            .push(k);
    }
    counts.osm = order.len();
    let element: HashMap<u64, usize> = order.iter().enumerate().map(|(e, id)| (*id, e)).collect();
    let areas: Vec<f64> = (order.iter())
        .map(|id| of_id[id].iter().map(|&k| area(pieces[k].1)).sum())
        .collect();
    let cell = |v: f64| (v / CELL).floor() as i64;
    let mut index: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (k, (_, outline)) in pieces.iter().enumerate() {
        let (lo, hi) = bounds(outline);
        for cx in cell(lo.0)..=cell(hi.0) {
            for cz in cell(lo.1)..=cell(hi.1) {
                index.entry((cx, cz)).or_default().push(k);
            }
        }
    }

    // Per survey building, its overlap with each OSM building (m²) and its own area.
    let mut overlaps: Vec<(f64, Vec<(usize, f64)>)> = Vec::with_capacity(buildings.len());
    for b in &buildings {
        let (w, h) = (b.hi.0 - b.lo.0, b.hi.1 - b.lo.1);
        let step = STEP.max((w * h / MOST_SAMPLES).sqrt());
        let mut near: Vec<usize> = Vec::new();
        for cx in cell(b.lo.0)..=cell(b.hi.0) {
            for cz in cell(b.lo.1)..=cell(b.hi.1) {
                near.extend(index.get(&(cx, cz)).into_iter().flatten());
            }
        }
        near.sort_unstable();
        near.dedup();
        let near: Vec<usize> = (near.into_iter())
            .filter(|&k| {
                let (lo, hi) = bounds(pieces[k].1);
                lo.0 <= b.hi.0 && hi.0 >= b.lo.0 && lo.1 <= b.hi.1 && hi.1 >= b.lo.1
            })
            .collect();
        let mut own = 0usize;
        let mut hits: HashMap<usize, usize> = HashMap::new();
        let (nx, nz) = ((w / step).ceil() as usize, (h / step).ceil() as usize);
        for i in 0..nx {
            for j in 0..nz {
                let p = (
                    b.lo.0 + (i as f64 + 0.5) * step,
                    b.lo.1 + (j as f64 + 0.5) * step,
                );
                if !inside(&b.footprint, p) {
                    continue;
                }
                own += 1;
                if let Some(&k) = near.iter().find(|&&k| inside_ring(pieces[k].1, p)) {
                    *hits.entry(element[&pieces[k].0]).or_default() += 1;
                }
            }
        }
        let a = step * step;
        let mut hits: Vec<(usize, f64)> =
            hits.into_iter().map(|(e, c)| (e, c as f64 * a)).collect();
        hits.sort_by(|x, y| y.1.total_cmp(&x.1).then(x.0.cmp(&y.0)));
        overlaps.push((own as f64 * a, hits));
    }

    // Each survey building to the OSM building it overlaps most.
    let mut taken: Vec<Vec<usize>> = vec![Vec::new(); order.len()];
    for (b, (own, hits)) in overlaps.iter().enumerate() {
        match hits.first() {
            Some(&(e, ov)) if ov >= TAKEN * own || ov >= TAKEN * areas[e] => taken[e].push(b),
            _ => counts.left_out += 1,
        }
    }
    // Shapes where their survey buildings cover enough of the outline.
    let mut shape_of: Vec<Option<usize>> = vec![None; order.len()];
    let mut shapes: Vec<(usize, Vec<usize>, Vec<usize>)> = Vec::new();
    for (e, parts) in taken.iter().enumerate() {
        if parts.is_empty() {
            continue;
        }
        let covered: f64 = (parts.iter())
            .filter_map(|&b| overlaps[b].1.iter().find(|h| h.0 == e).map(|h| h.1))
            .sum();
        if covered >= COVERED * areas[e] {
            shape_of[e] = Some(shapes.len());
            shapes.push((e, of_id[&order[e]].clone(), parts.clone()));
        } else {
            counts.thin += 1;
            counts.left_out += parts.len();
        }
    }
    // OSM buildings without a shape of their own, covered by another's.
    for e in 0..order.len() {
        if shape_of[e].is_some() {
            continue;
        }
        let mut by_shape: HashMap<usize, f64> = HashMap::new();
        for (b, (_, hits)) in overlaps.iter().enumerate() {
            if let Some(h) = hits.iter().find(|h| h.0 == e)
                && let Some(s) = (taken.iter().enumerate())
                    .find(|(_, parts)| parts.contains(&b))
                    .and_then(|(owner, _)| shape_of[owner])
            {
                *by_shape.entry(s).or_default() += h.1;
            }
        }
        let best = (by_shape.into_iter()).max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        if let Some((s, ov)) = best
            && ov >= COVERED * areas[e]
        {
            shapes[s].1.extend(&of_id[&order[e]]);
            counts.merged += 1;
        }
    }
    counts.shaped = shapes.len();
    let used: std::collections::HashSet<usize> =
        shapes.iter().flat_map(|s| s.2.iter().copied()).collect();
    let others: Vec<Vec<Point>> = (0..buildings.len())
        .filter(|b| !used.contains(b))
        .flat_map(|b| buildings[b].footprint.clone())
        .collect();
    let out = (shapes.into_iter())
        .map(|(_, covers, parts)| Shape {
            building: covers[0],
            parts: parts.iter().map(|&b| part(&buildings[b], ground)).collect(),
            covers,
        })
        .collect();
    (out, others, counts)
}

/// A shape reaching past its OSM outlines by more than this (m) …
const PAST_OSM: f64 = 1.0;
/// … within this of a road for cars' edge (m) is dropped: the road was laid out by the
/// OSM outline (cleared off it, its lanterns, fences and the AI drivers' lines).
const NEAR_ROAD: f64 = 3.0;

/// The shapes (by place) reaching past their OSM outlines (`outlines`, per building)
/// near a road for cars (`roads`: each one's points and width).
pub fn past_the_outline_by_roads(
    shapes: &[Shape],
    outlines: &[&[Point]],
    roads: &[(&[Point], f64)],
) -> Vec<usize> {
    let cell = |v: f64| (v / CELL).floor() as i64;
    let mut index: HashMap<(i64, i64), Vec<(Point, Point, f64)>> = HashMap::new();
    for &(points, width) in roads {
        for w in points.windows(2) {
            let (lo, hi) = bounds(w);
            let reach = width / 2.0 + NEAR_ROAD;
            for cx in cell(lo.0 - reach)..=cell(hi.0 + reach) {
                for cz in cell(lo.1 - reach)..=cell(hi.1 + reach) {
                    index
                        .entry((cx, cz))
                        .or_default()
                        .push((w[0], w[1], width / 2.0));
                }
            }
        }
    }
    let to_edge = |p: Point| {
        index
            .get(&(cell(p.0), cell(p.1)))
            .map_or(f64::MAX, |segments| {
                segments
                    .iter()
                    .map(|&(a, b, half)| segment_distance(p, a, b) - half)
                    .fold(f64::MAX, f64::min)
            })
    };
    (shapes.iter().enumerate())
        .filter(|(_, shape)| {
            let mine: Vec<&[Point]> = shape.covers.iter().map(|&b| outlines[b]).collect();
            shape.parts.iter().any(|part| {
                let ring = &part.footprint[0];
                (0..ring.len()).any(|i| {
                    // Each corner and the middle of each wall.
                    let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                    [a, ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)]
                        .into_iter()
                        .any(|p| {
                            let outside = !mine.iter().any(|o| inside_ring(o, p));
                            outside
                                && mine
                                    .iter()
                                    .map(|o| ring_distance(o, p))
                                    .fold(f64::MAX, f64::min)
                                    > PAST_OSM
                                && to_edge(p) < NEAR_ROAD
                        })
                })
            })
        })
        .map(|(s, _)| s)
        .collect()
}

fn segment_distance(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dz) = (b.0 - a.0, b.1 - a.1);
    let t =
        (((p.0 - a.0) * dx + (p.1 - a.1) * dz) / (dx * dx + dz * dz).max(1e-12)).clamp(0.0, 1.0);
    dist(p, (a.0 + dx * t, a.1 + dz * t))
}

pub fn ring_distance(ring: &[Point], p: Point) -> f64 {
    (0..ring.len())
        .map(|i| segment_distance(p, ring[i], ring[(i + 1) % ring.len()]))
        .fold(f64::MAX, f64::min)
}

/// A survey building's footprint, heights over its reference and triangulated faces.
fn part(b: &Local, ground: &dyn Fn(Point) -> f64) -> Part {
    let first = &b.footprint[0];
    let reference = first.iter().map(|&p| ground(p)).sum::<f64>() / first.len() as f64;
    let faces = (b.roofs.iter().map(|s| (true, s)))
        .chain(b.walls.iter().map(|s| (false, s)))
        .filter_map(|(roof, s)| face(roof, s, reference))
        .collect();
    Part {
        id: b.id,
        footprint: b.footprint.clone(),
        ground: b.ground - reference,
        faces,
        purpose: b.purpose,
        address: b.address,
        young: b.young,
        kind: 0,
        tone: 0,
        way: None,
    }
}

/// A surface as a face: its rings joined (holes bridged in), points over `reference`,
/// triangulated. `None` when it has no area or too many points.
fn face(roof: bool, s: &Surface, reference: f64) -> Option<Face> {
    let rings: Vec<Vec<P3>> = (s.rings.iter())
        .map(|r| clean(r))
        .filter(|r| r.len() >= 3)
        .collect();
    let outer = rings.first()?;
    let n = newell(outer);
    if n.iter().map(|v| v * v).sum::<f64>().sqrt() < 1e-4 {
        return None;
    }
    // Into the plane: drop the axis the normal is largest along, keep the 2D orientation
    // the same as seen from outside.
    let axis = (0..3)
        .max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))
        .unwrap();
    let flat = |p: &P3| -> Point {
        let (u, v) = match axis {
            0 => (p[1], p[2]),
            1 => (p[2], p[0]),
            _ => (p[0], p[1]),
        };
        if n[axis] >= 0.0 { (u, v) } else { (v, u) }
    };
    let mut points: Vec<P3> = outer.clone();
    let mut ring2: Vec<Point> = outer.iter().map(flat).collect();
    let mut idx: Vec<usize> = (0..points.len()).collect();
    for hole in &rings[1..] {
        let base = points.len();
        points.extend(hole.iter().copied());
        let h2: Vec<Point> = hole.iter().map(flat).collect();
        bridge(&mut ring2, &mut idx, &h2, base);
    }
    if points.len() > u16::MAX as usize {
        return None;
    }
    let triangles = earcut(&ring2, &idx)?;
    // In the file: x, z (here east, local z), height over the reference. Points are
    // (x, z, h) local already: the UTM was turned into (x, z) with the heights kept.
    Some(Face {
        roof,
        points: points
            .iter()
            .map(|p| [p[0], p[1], p[2] - reference])
            .collect(),
        triangles: triangles.into_iter().map(|t| t.map(|k| k as u16)).collect(),
    })
}

/// A ring without repeated points (1 cm) or points on a straight line.
fn clean(ring: &[P3]) -> Vec<P3> {
    let d = |a: &P3, b: &P3| {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    let mut out: Vec<P3> = Vec::with_capacity(ring.len());
    for p in ring {
        if out.last().is_none_or(|q| d(p, q) >= 0.01) {
            out.push(*p);
        }
    }
    while out.len() > 1 && d(&out[0], out.last().unwrap()) < 0.01 {
        out.pop();
    }
    // Drop points on the line between their neighbours (within 1 mm).
    let mut k = 0;
    while out.len() > 3 && k < out.len() {
        let n = out.len();
        let (a, p, b) = (out[(k + n - 1) % n], out[k], out[(k + 1) % n]);
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ap = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
        let c = [
            ab[1] * ap[2] - ab[2] * ap[1],
            ab[2] * ap[0] - ab[0] * ap[2],
            ab[0] * ap[1] - ab[1] * ap[0],
        ];
        let len = d(&a, &b).max(1e-9);
        let off = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() / len;
        let between = ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2] > 0.0;
        if off < 0.001 && between {
            out.remove(k);
        } else {
            k += 1;
        }
    }
    out
}

/// A ring's normal (Newell's method; its length twice the area).
pub fn newell(ring: &[P3]) -> P3 {
    let mut n = [0.0; 3];
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

/// Joins a hole into the ring (2D, counter-clockwise; the hole's points `base` on in the
/// face's list): a slit from the hole's point farthest along x to the nearest ring point
/// it sees.
fn bridge(ring: &mut Vec<Point>, idx: &mut Vec<usize>, hole: &[Point], base: usize) {
    // The hole goes round the other way.
    let mut h: Vec<(Point, usize)> = hole
        .iter()
        .enumerate()
        .map(|(k, &p)| (p, base + k))
        .collect();
    if signed(&hole.to_vec()) > 0.0 {
        h.reverse();
    }
    let start = (0..h.len())
        .max_by(|&a, &b| h[a].0.0.total_cmp(&h[b].0.0))
        .unwrap();
    let m = h[start].0;
    let crosses = |a: Point, b: Point| {
        let n = ring.len();
        (0..n).any(|i| {
            let (c, d) = (ring[i], ring[(i + 1) % n]);
            segments_cross(a, b, c, d)
        }) || (0..h.len()).any(|i| segments_cross(a, b, h[i].0, h[(i + 1) % h.len()].0))
    };
    let best = (0..ring.len())
        .filter(|&i| !crosses(m, ring[i]))
        .min_by(|&a, &b| dist(ring[a], m).total_cmp(&dist(ring[b], m)));
    let Some(i) = best else { return };
    let mut new_ring = ring[..=i].to_vec();
    let mut new_idx = idx[..=i].to_vec();
    for k in 0..=h.len() {
        let (p, id) = h[(start + k) % h.len()];
        new_ring.push(p);
        new_idx.push(id);
    }
    new_ring.push(ring[i]);
    new_idx.push(idx[i]);
    new_ring.extend_from_slice(&ring[i + 1..]);
    new_idx.extend_from_slice(&idx[i + 1..]);
    *ring = new_ring;
    *idx = new_idx;
}

/// Whether segments a–b and c–d cross properly (not just touch at their ends).
fn segments_cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    let o = |p: Point, q: Point, r: Point| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
    d1 * d2 < -1e-12 && d3 * d4 < -1e-12
}

/// Ear clipping of a ring (2D; counter-clockwise or not), `idx` each point's index in
/// the face. Triangles counter-clockwise.
fn earcut(ring: &[Point], idx: &[usize]) -> Option<Vec<[usize; 3]>> {
    let mut v: Vec<usize> = (0..ring.len()).collect();
    if signed(ring) < 0.0 {
        v.reverse();
    }
    let mut out = Vec::new();
    let cross =
        |a: Point, b: Point, c: Point| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let mut guard = 0;
    while v.len() > 3 && guard < 10 * ring.len() * ring.len() + 10 {
        guard += 1;
        let n = v.len();
        let mut clipped = false;
        for k in 0..n {
            let (a, b, c) = (v[(k + n - 1) % n], v[k], v[(k + 1) % n]);
            let (pa, pb, pc) = (ring[a], ring[b], ring[c]);
            let turn = cross(pa, pb, pc);
            if turn <= 1e-12 {
                // A straight run (a bridge's two sides) or a reflex corner.
                if turn.abs() <= 1e-12 && dist(pa, pc) < 1e-9 {
                    // Back and forth over the same point: drop it.
                    v.remove(k);
                    clipped = true;
                    break;
                }
                continue;
            }
            let blocked = v.iter().any(|&o| {
                if o == a || o == b || o == c {
                    return false;
                }
                let p = ring[o];
                if p == pa || p == pb || p == pc {
                    return false;
                }
                cross(pa, pb, p) >= -1e-12
                    && cross(pb, pc, p) >= -1e-12
                    && cross(pc, pa, p) >= -1e-12
            });
            if !blocked {
                out.push([idx[a], idx[b], idx[c]]);
                v.remove(k);
                clipped = true;
                break;
            }
        }
        if !clipped {
            // Degenerate (touching itself): a fan of what's left.
            for k in 1..v.len() - 1 {
                out.push([idx[v[0]], idx[v[k]], idx[v[k + 1]]]);
            }
            v.clear();
        }
    }
    if v.len() == 3 {
        out.push([idx[v[0]], idx[v[1]], idx[v[2]]]);
    }
    (!out.is_empty()).then_some(out)
}

pub fn signed(ring: &[Point]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| ring[i].0 * ring[(i + 1) % n].1 - ring[(i + 1) % n].0 * ring[i].1)
        .sum::<f64>()
        / 2.0
}

pub fn area(ring: &[Point]) -> f64 {
    signed(ring).abs()
}

fn dist(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

pub fn bounds(ring: &[Point]) -> (Point, Point) {
    ring.iter().fold(
        ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)),
        |(lo, hi), p| {
            (
                (lo.0.min(p.0), lo.1.min(p.1)),
                (hi.0.max(p.0), hi.1.max(p.1)),
            )
        },
    )
}

pub fn inside_ring(ring: &[Point], p: Point) -> bool {
    let n = ring.len();
    let mut odd = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            odd = !odd;
        }
    }
    odd
}

/// Inside rings filled even-odd.
fn inside(rings: &[Vec<Point>], p: Point) -> bool {
    rings.iter().filter(|r| inside_ring(r, p)).count() % 2 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tri_area(ring: &[Point], t: &[[usize; 3]]) -> f64 {
        t.iter()
            .map(|t| signed(&[ring[t[0]], ring[t[1]], ring[t[2]]]))
            .sum()
    }

    #[test]
    fn an_l_and_a_ring_are_triangulated() {
        let l = [
            (0.0, 0.0),
            (30.0, 0.0),
            (30.0, 10.0),
            (10.0, 10.0),
            (10.0, 30.0),
            (0.0, 30.0),
        ];
        let idx: Vec<usize> = (0..6).collect();
        let t = earcut(&l, &idx).unwrap();
        assert_eq!(t.len(), 4);
        assert!((tri_area(&l, &t) - 500.0).abs() < 1e-9);
        // A square with a square hole.
        let mut ring = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let mut idx: Vec<usize> = (0..4).collect();
        let hole = [(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)];
        let mut all = ring.clone();
        all.extend(hole);
        bridge(&mut ring, &mut idx, &hole, 4);
        let t = earcut(&ring, &idx).unwrap();
        assert!(
            (tri_area(&all, &t) - 84.0).abs() < 1e-9,
            "{}",
            tri_area(&all, &t)
        );
    }

    #[test]
    fn a_survey_building_goes_to_the_osm_building_it_covers() {
        // A 10 × 8 house with a gable roof, 2 m off the OSM outline; a second OSM outline
        // far away; a survey shed nowhere near an OSM one.
        let house = |x0: f64| Lod2 {
            id: 1,
            grounds: vec![Surface {
                rings: vec![vec![
                    [x0, 0.0, 100.0],
                    [x0 + 10.0, 0.0, 100.0],
                    [x0 + 10.0, 8.0, 100.0],
                    [x0, 8.0, 100.0],
                ]],
            }],
            walls: vec![Surface {
                rings: vec![vec![
                    [x0, 0.0, 100.0],
                    [x0 + 10.0, 0.0, 100.0],
                    [x0 + 10.0, 0.0, 106.0],
                    [x0, 0.0, 106.0],
                ]],
            }],
            roofs: vec![Surface {
                rings: vec![vec![
                    [x0, 0.0, 106.0],
                    [x0 + 10.0, 0.0, 106.0],
                    [x0 + 10.0, 4.0, 109.0],
                    [x0, 4.0, 109.0],
                ]],
            }],
            ..Default::default()
        };
        let survey = vec![
            house(2.0),
            Lod2 {
                id: 2,
                ..house(500.0)
            },
        ];
        let a = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)];
        let b = [(200.0, 0.0), (210.0, 0.0), (210.0, 8.0), (200.0, 8.0)];
        let pieces = [(7u64, &a[..]), (8u64, &b[..])];
        let (shapes, others, counts) =
            shapes(&survey, &pieces, &|e, n| (e, n), &|_| true, &|_| 98.0);
        assert_eq!(shapes.len(), 1, "{counts:?}");
        assert_eq!(shapes[0].covers, [0]);
        assert_eq!(others.len(), 1);
        let part = &shapes[0].parts[0];
        assert!((part.ground - 2.0).abs() < 1e-9);
        let roof = part.faces.iter().find(|f| f.roof).unwrap();
        assert_eq!(roof.triangles.len(), 2);
        assert!(roof.points.iter().all(|p| p[2] >= 8.0 - 1e-9));
    }
}
