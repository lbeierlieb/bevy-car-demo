//! Road markings: white paint on the asphalt roads for cars, drawn on the road ribbons
//! (`RoadRibbons::mesh_painted`) as a mesh of its own per chunk. Only for looks: paint
//! changes nothing for the physics, the AI or traffic.
//!
//! The map says what each road is (its class, `lanes`, `oneway` and its stop and give-way
//! lines, from OSM); how it's painted is decided here, so the rules can be tuned without
//! a re-bake. German style, roughly (RMS):
//! - Centre line (dashed): two-way roads with a lane each way (`lane_offset`) that are
//!   primary, secondary, tertiary (or trunk), or unclassified outside villages; not on
//!   roads tagged `lanes=1`. 6 m dash, 12 m gap outside villages, 3 m / 6 m inside.
//! - Edge lines (solid): those roads outside villages, and motorways (wider there),
//!   dashed 3 m / 3 m across a side road's mouth.
//! - One way roads: `lanes − 1` dashed lane lines and edge lines both sides; two-way roads
//!   tagged `lanes ≥ 3` get the extra lane lines.
//! - Stop lines (solid) and give-way lines (blocks) across the half of the road that drives
//!   towards the junction.
//! - The centre line stops short of junctions with roads as important or more (and of
//!   any the road ends at), by the crossing road's half width and `JUNCTION_GAP`.
//!
//! "In a village" is the traffic network's built-up rule (`Houses::built_up`), judged per
//! `BLOCK` along the road, so paint and speed limits agree.

use bevy::prelude::*;

use crate::terrain::{FlatMesh, Road, RoadClass, RoadKind, Strip, Terrain, uncovered};
use crate::traffic::network::{Houses, lane_offset};

/// How far the paint lies above the road ribbon (m): with the material's depth bias, it
/// stays on top at a distance.
pub const LIFT: f32 = 0.004;
/// Dash patterns repeat every this far along a road (m), and whether it's in a village is
/// judged per such block, so the patterns in and out of villages line up.
const BLOCK: f32 = 18.0;
/// Outside villages a dashed line has a dash this long at the start of each block (m)...
const RURAL_DASH: f32 = 6.0;
/// ...inside, two this long, half a block apart.
const VILLAGE_DASH: f32 = 3.0;
/// Width of lines (m): the usual, and the motorway's edge and lane lines.
const LINE: f32 = 0.12;
const MOTORWAY_EDGE: f32 = 0.25;
const MOTORWAY_LANE: f32 = 0.15;
/// The edge line's outer side lies this far inside the road's edge (m).
const EDGE_GAP: f32 = 0.2;
/// Across a side road's mouth the edge line is dashes this long with gaps as long (m)...
const MOUTH_DASH: f32 = 3.0;
/// ...beyond the side road's edges by this much (its curbed corner).
const MOUTH_CORNER: f32 = 4.0;
/// The centre line stops this far before a crossing road's edge (m).
const JUNCTION_GAP: f32 = 3.0;
/// Stop line width along the road (m); a give-way line's blocks are as long across.
const STOP_WIDTH: f32 = 0.5;
/// Give-way blocks: length across the road, and the gap between them (m).
const GIVE_WAY_BLOCK: f32 = 0.5;
const GIVE_WAY_GAP: f32 = 0.25;
/// A stop or give-way line belongs to the junction within this far along its road (m).
const JUNCTION_REACH: f32 = 30.0;
/// ...and keeps this far off the crossing road's edge (m).
const JUNCTION_CLEAR: f32 = 0.5;
/// The paint's vertex colour (linear; the material is white).
pub const PAINT: [f32; 4] = [0.75, 0.75, 0.75, 1.0];

/// The paint of every road, as painted stretches along each line.
pub struct Markings {
    roads: Vec<Option<Paint>>,
}

/// One road's lines.
struct Paint {
    /// Whether it has lines along it (else only stop and give-way lines).
    #[cfg(test)]
    lined: bool,
    /// The width of its edge lines (m), which sets where its lanes lie.
    edge: f32,
    lines: Vec<Line>,
}

/// A line along (or a mark across) a road: where it lies across, and the stretches along
/// the road that are painted (sorted, apart).
struct Line {
    across: Across,
    painted: Vec<(f32, f32)>,
}

/// Where a line's two sides lie across the road, right of the centreline (m): `q × reach +
/// m` each, where `reach` is how far the edge lines' middles are from the centreline (it
/// follows the road's width).
#[derive(Clone, Copy, Debug)]
struct Across {
    q: [f32; 2],
    m: [f32; 2],
}

impl Across {
    /// A line `width` wide at `q` of the reach (−1 the left edge line, 1 the right one).
    fn line(q: f32, width: f32) -> Self {
        Self {
            q: [q; 2],
            m: [-width / 2.0, width / 2.0],
        }
    }
}

/// Where another road for cars meets a painted road at one of its points.
struct Meeting {
    along: f32,
    /// The painted road runs on beyond it (through the point, or into a road continuing
    /// it); else it ends there, at a crossing road.
    continues: bool,
    /// The painted road has a stop or give-way line here (it's the minor road), this far
    /// off: its centre line stops before that line too.
    yields: Option<f32>,
    /// Per road leaving the point to the side: how important it is, half the length of its
    /// mouth along the painted road (its half width over the sine of the angle), and its
    /// side (true: right).
    sides: Vec<(RoadClass, f32, bool)>,
}

/// Whether a road can be painted at all: asphalt, for cars (not a sidewalk). Stop and
/// give-way lines go on any such road; the lines along it only on the classes that have
/// them (`lined`).
fn paintable(road: &Road) -> bool {
    road.kind == RoadKind::Asphalt && road.for_cars() && !road.raised
}

/// Whether a road gets lines along it: a paintable one of a main road's class.
fn lined(road: &Road) -> bool {
    paintable(road) && road.class <= RoadClass::Unclassified
}

/// A road for cars that makes a junction where it meets another.
fn joins(road: &Road) -> bool {
    road.for_cars() && !road.raised
}

impl Markings {
    pub fn new(terrain: &Terrain) -> Self {
        let roads = &terrain.roads;
        let key = |p: Vec2| (p * 100.0).round().as_ivec2();
        // The roads painted: those with lines, and those with a stop or give-way line.
        let mut painted: Vec<bool> = roads.iter().map(lined).collect();
        for line in &terrain.junction_lines {
            painted[line.road] |= paintable(&roads[line.road]);
        }
        // The points of the painted roads, and every road for cars through each.
        let mut at: std::collections::HashMap<IVec2, Vec<(usize, usize)>> = Default::default();
        for (r, road) in roads.iter().enumerate().filter(|(r, _)| painted[*r]) {
            for (i, &p) in road.points.iter().enumerate() {
                at.entry(key(p)).or_default().push((r, i));
            }
        }
        for (r, road) in roads.iter().enumerate() {
            if painted[r] || !joins(road) {
                continue;
            }
            for (i, &p) in road.points.iter().enumerate() {
                if let Some(there) = at.get_mut(&key(p)) {
                    there.push((r, i));
                }
            }
        }
        let mut meetings: Vec<Vec<Meeting>> = (0..roads.len()).map(|_| Vec::new()).collect();
        for there in at.values().filter(|t| t.len() > 1) {
            for &(r, i) in there.iter().filter(|(r, _)| painted[*r]) {
                if let Some(meeting) = meeting(roads, r, i, there) {
                    meetings[r].push(meeting);
                }
            }
        }
        for meetings in &mut meetings {
            meetings.sort_by(|a, b| a.along.total_cmp(&b.along));
        }
        for line in &terrain.junction_lines {
            if let Some(m) = junction_of(&meetings[line.road], line.along) {
                let meeting = &mut meetings[line.road][m];
                let off = (meeting.along - line.along).abs();
                meeting.yields = Some(meeting.yields.unwrap_or(0.0).max(off));
            }
        }
        let houses = Houses::new(terrain);
        let mut paint: Vec<Option<Paint>> = roads
            .iter()
            .zip(&meetings)
            .zip(&painted)
            .map(|((road, meetings), &painted)| {
                painted.then(|| match lined(road) {
                    true => paint(road, meetings, &houses),
                    false => Paint {
                        #[cfg(test)]
                        lined: false,
                        edge: LINE,
                        lines: Vec::new(),
                    },
                })
            })
            .collect();
        for line in &terrain.junction_lines {
            let road = &roads[line.road];
            if let Some(paint) = paint[line.road].as_mut() {
                paint.lines.extend(junction_line(
                    road,
                    &meetings[line.road],
                    line.along,
                    line.stop,
                    paint.edge,
                ));
            }
        }
        Self { roads: paint }
    }

    /// Whether road `r` has any paint.
    pub fn paints(&self, r: usize) -> bool {
        self.roads.get(r).is_some_and(Option::is_some)
    }

    /// The paint on one segment of a road's ribbon into `mesh`: on its rows (`rows`, as
    /// drawn), `LIFT` above, but where better roads cover it (`covered`).
    pub(crate) fn segment(
        &self,
        strip: &Strip,
        r: usize,
        rows: &[Vec<Vec3>],
        covered: &[Vec<Vec2>],
        mesh: &mut FlatMesh,
    ) {
        let Some(paint) = self.roads.get(r).and_then(Option::as_ref) else {
            return;
        };
        let (road, i, fine, across) = (strip.road, strip.i, strip.fine, strip.across);
        let (a0, a1) = (road.along[i], road.along[i + 1]);
        if a1 - a0 < 1e-4 {
            return;
        }
        // Each row's distance along, and how far its edge lines' middles are from the
        // centreline.
        let row_along = |k: usize| {
            if k == fine {
                a1
            } else {
                a0 + (a1 - a0) * k as f32 / fine as f32
            }
        };
        let widths: Vec<f32> = (0..=fine).map(|k| road.width_at(row_along(k))).collect();
        // The point on row `k` at `x` right of the centreline, on the ribbon as drawn.
        let on_row = |k: usize, x: f32| {
            let u = (x / (widths[k] / 2.0)).clamp(-1.0, 1.0);
            let j = (u + 1.0) / 2.0 * across as f32;
            let j0 = (j.floor() as usize).min(across - 1);
            rows[k][j0].lerp(rows[k][j0 + 1], j - j0 as f32)
        };
        let reach = |k: usize| widths[k] / 2.0 - EDGE_GAP - paint.edge / 2.0;
        // A line's two sides at `t` along.
        let sides = |t: f32, line: &Across| {
            let f = ((t - a0) / (a1 - a0) * fine as f32).clamp(0.0, fine as f32);
            let k = (f.floor() as usize).min(fine - 1);
            let w = f - k as f32;
            [0, 1].map(|s| {
                let x = |k: usize| line.q[s] * reach(k) + line.m[s];
                on_row(k, x(k)).lerp(on_row(k + 1, x(k + 1)), w) + Vec3::Y * LIFT
            })
        };
        for line in &paint.lines {
            let first = line.painted.partition_point(|p| p.1 <= a0);
            for &(from, to) in line.painted[first..].iter().take_while(|p| p.0 < a1) {
                let (from, to) = (from.max(a0), to.min(a1));
                if to - from < 1e-3 {
                    continue;
                }
                let mut stops = vec![from];
                stops.extend((1..fine).map(row_along).filter(|&t| t > from && t < to));
                stops.push(to);
                for pair in stops.windows(2) {
                    let [l0, r0] = sides(pair[0], &line.across);
                    let [l1, r1] = sides(pair[1], &line.across);
                    for tri in [[l0, r0, l1], [r0, r1, l1]] {
                        uncovered(tri, covered, |tri| mesh.triangle(tri, PAINT));
                    }
                }
            }
        }
    }
}

/// How another road for cars meets painted road `r` at its point `i`, if that's a
/// junction (`there`: every road for cars through the point, and its point there).
fn meeting(roads: &[Road], r: usize, i: usize, there: &[(usize, usize)]) -> Option<Meeting> {
    // The ways out of the point along each road: (road, direction).
    let arms = |r: usize, i: usize| {
        let points = &roads[r].points;
        let n = points.len();
        let out = |j: usize| (points[j] - points[i]).normalize_or_zero();
        [(i > 0).then(|| out(i - 1)), (i + 1 < n).then(|| out(i + 1))]
            .into_iter()
            .flatten()
            .filter(|d| *d != Vec2::ZERO)
            .map(move |d| (r, d))
    };
    let own: Vec<(usize, Vec2)> = arms(r, i).collect();
    let others: Vec<(usize, Vec2)> = (there.iter())
        .filter(|&&(b, _)| b != r)
        .flat_map(|&(b, j)| arms(b, j))
        .collect();
    // Two ways out in all: a road running on into the next, no junction.
    if own.len() + others.len() < 3 || own.is_empty() {
        return None;
    }
    let road = &roads[r];
    // Along the road (towards its last point).
    let ahead = match own.as_slice() {
        [(_, back), (_, on)] => (*on - *back).normalize_or(*on),
        [(_, d)] if i == 0 => *d,
        [(_, d)] => -*d,
        _ => return None,
    };
    // Where it ends here, the road straightest on from it (within 45°) continues it.
    let outward = if i == 0 { -ahead } else { ahead };
    let continuation = (own.len() == 1)
        .then(|| {
            (others.iter().enumerate())
                .map(|(k, (_, d))| (k, d.dot(outward)))
                .filter(|&(_, cos)| cos > std::f32::consts::FRAC_1_SQRT_2)
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(k, _)| k)
        })
        .flatten();
    let continues = own.len() == 2 || continuation.is_some();
    let right = Vec2::new(-ahead.y, ahead.x);
    let sides = (others.iter().enumerate())
        .filter(|&(k, _)| Some(k) != continuation)
        .map(|(_, &(b, d))| {
            let sine = ahead.perp_dot(d).abs().max(0.5);
            let half = roads[b].width / 2.0 / sine;
            (roads[b].class, half, d.dot(right) > 0.0)
        })
        .collect();
    Some(Meeting {
        along: road.along[i],
        continues,
        yields: None,
        sides,
    })
}

/// The lines along a painted road.
fn paint(road: &Road, meetings: &[Meeting], houses: &Houses) -> Paint {
    let length = road.along[road.along.len() - 1];
    let motorway = road.class == RoadClass::Motorway;
    let blocks = (length / BLOCK).ceil().max(1.0) as usize;
    // Per block, whether it's in a village.
    let village: Vec<bool> = (0..blocks)
        .map(|b| houses.built_up(point_at(road, (b as f32 + 0.5) * BLOCK)))
        .collect();
    let lanes = usize::from(road.lanes);
    // How many lanes, and whether the lines between them stop at junctions (two-way roads).
    let (count, two_way) = if road.oneway != 0 {
        (
            if lanes > 0 {
                lanes
            } else if motorway {
                2
            } else {
                1
            },
            false,
        )
    } else if lanes >= 3 {
        (lanes, true)
    } else if lanes == 1 || lane_offset(road.width).is_none() {
        (1, true)
    } else {
        (2, true)
    };
    // Unclassified roads are painted outside villages only.
    let bare = |b: usize| village[b] && road.class == RoadClass::Unclassified;
    let edge = if motorway { MOTORWAY_EDGE } else { LINE };
    let mut lines = Vec::new();
    // Dashed lines between the lanes.
    let width = if motorway { MOTORWAY_LANE } else { LINE };
    let dashes: Vec<(f32, f32)> = (0..blocks)
        .filter(|&b| !bare(b))
        .flat_map(|b| {
            let start = b as f32 * BLOCK;
            if village[b] && !motorway {
                vec![
                    (start, start + VILLAGE_DASH),
                    (start + BLOCK / 2.0, start + BLOCK / 2.0 + VILLAGE_DASH),
                ]
            } else {
                vec![(start, start + RURAL_DASH)]
            }
        })
        .map(|(a, b)| (a, b.min(length)))
        .filter(|(a, b)| b > a)
        .collect();
    let gaps: Vec<(f32, f32)> = if two_way {
        meetings
            .iter()
            .flat_map(|m| {
                (m.sides.iter())
                    .filter(|(class, ..)| {
                        !m.continues || m.yields.is_some() || *class <= road.class
                    })
                    .map(|&(_, half, _)| {
                        let line = m
                            .yields
                            .map_or(0.0, |off| off + STOP_WIDTH / 2.0 + JUNCTION_GAP);
                        let half = (half + JUNCTION_GAP).max(line);
                        (m.along - half, m.along + half)
                    })
            })
            .collect()
    } else {
        Vec::new()
    };
    let between = cut(&dashes, &gaps);
    for k in 1..count {
        let q = -1.0 + 2.0 * k as f32 / count as f32;
        lines.push(Line {
            across: Across::line(q, width),
            painted: between.clone(),
        });
    }
    // Edge lines, outside villages and on motorways.
    if motorway || road.oneway != 0 || count >= 2 {
        let solid: Vec<(f32, f32)> = merge(
            (0..blocks)
                .filter(|&b| motorway || !village[b])
                .map(|b| (b as f32 * BLOCK, ((b + 1) as f32 * BLOCK).min(length)))
                .collect(),
        );
        for right in [false, true] {
            let mouths: Vec<(f32, f32)> = merge(
                meetings
                    .iter()
                    .filter(|m| m.continues)
                    .flat_map(|m| {
                        (m.sides.iter())
                            .filter(move |s| s.2 == right)
                            .map(|&(_, half, _)| {
                                let half = half + MOUTH_CORNER;
                                (m.along - half, m.along + half)
                            })
                    })
                    .collect(),
            );
            // Across a mouth, dashes counted from the road's start.
            let mouth_dashes: Vec<(f32, f32)> = mouths
                .iter()
                .flat_map(|&(a, b)| {
                    let first = (a / (2.0 * MOUTH_DASH)).floor() as i32;
                    let last = (b / (2.0 * MOUTH_DASH)).ceil() as i32;
                    (first..=last).filter_map(move |n| {
                        let start = n as f32 * 2.0 * MOUTH_DASH;
                        let (from, to) = (start.max(a), (start + MOUTH_DASH).min(b));
                        (to > from).then_some((from, to))
                    })
                })
                .collect();
            let painted = merge(
                cut(&solid, &mouths)
                    .into_iter()
                    .chain(within(&mouth_dashes, &solid))
                    .collect(),
            );
            lines.push(Line {
                across: Across::line(if right { 1.0 } else { -1.0 }, edge),
                painted,
            });
        }
    }
    Paint {
        #[cfg(test)]
        lined: true,
        edge,
        lines,
    }
}

/// The stop or give-way line `along` road `road`, across the half that drives towards the
/// junction it belongs to (the whole road where it's one way that way): none if there's no
/// junction near, the road is one way the other way, or it's tagged on a junction's own
/// point the road passes through (which way is in isn't known).
fn junction_line(
    road: &Road,
    meetings: &[Meeting],
    along: f32,
    stop: bool,
    edge: f32,
) -> Vec<Line> {
    let length = road.along[road.along.len() - 1];
    let Some(meeting) = junction_of(meetings, along).map(|m| &meetings[m]) else {
        return Vec::new();
    };
    let to_meeting = meeting.along - along;
    // Driving along the road (towards its last point) reaches the junction.
    let ahead = if to_meeting.abs() > 0.5 {
        to_meeting > 0.0
    } else if meeting.continues {
        return Vec::new();
    } else {
        meeting.along > length / 2.0
    };
    if (road.oneway == 1 && !ahead) || (road.oneway == -1 && ahead) {
        return Vec::new();
    }
    // Clear of the crossing road.
    let clear = (meeting.sides.iter()).fold(0.0f32, |c, s| c.max(s.1)) + JUNCTION_CLEAR;
    let mut at = along;
    if (meeting.along - at).abs() < clear {
        at = if ahead {
            meeting.along - clear
        } else {
            meeting.along + clear
        };
    }
    let half = STOP_WIDTH / 2.0;
    let at = at.clamp(half, (length - half).max(half));
    let painted = vec![(at - half, at + half)];
    // Across from the centreline (one way: the other edge) to the edge on the right
    // driving in, as far as the edge line's outer side.
    let outer = edge / 2.0;
    let (q, m) = match (road.oneway != 0, ahead) {
        (true, _) => ([-1.0, 1.0], [-outer, outer]),
        (false, true) => ([0.0, 1.0], [0.0, outer]),
        (false, false) => ([-1.0, 0.0], [-outer, 0.0]),
    };
    if stop {
        return vec![Line {
            across: Across { q, m },
            painted,
        }];
    }
    // Give way: blocks from that edge in, as many as fit at the line.
    let reach = road.width_at(at) / 2.0 - EDGE_GAP - edge / 2.0;
    let span = (q[1] - q[0]) * reach + m[1] - m[0];
    let pitch = GIVE_WAY_BLOCK + GIVE_WAY_GAP;
    let count = ((span + GIVE_WAY_GAP) / pitch).floor() as usize;
    let right = ahead || road.oneway != 0;
    (0..count)
        .map(|n| {
            let inner = outer - n as f32 * pitch;
            let across = if right {
                Across {
                    q: [1.0; 2],
                    m: [inner - GIVE_WAY_BLOCK, inner],
                }
            } else {
                Across {
                    q: [-1.0; 2],
                    m: [-inner, -inner + GIVE_WAY_BLOCK],
                }
            };
            Line {
                across,
                painted: painted.clone(),
            }
        })
        .collect()
}

/// The junction (of a road's `meetings`) a stop or give-way line `along` it belongs to: the
/// nearest within `JUNCTION_REACH`.
fn junction_of(meetings: &[Meeting], along: f32) -> Option<usize> {
    (0..meetings.len())
        .filter(|&m| (meetings[m].along - along).abs() < JUNCTION_REACH)
        .min_by(|&a, &b| {
            let off = |m: usize| (meetings[m].along - along).abs();
            off(a).total_cmp(&off(b))
        })
}

/// The point `along` metres along a road's centreline.
fn point_at(road: &Road, along: f32) -> Vec2 {
    let (points, at) = (&road.points, &road.along);
    let i = at
        .partition_point(|&a| a <= along)
        .clamp(1, points.len() - 1);
    let span = (at[i] - at[i - 1]).max(1e-6);
    points[i - 1].lerp(points[i], ((along - at[i - 1]) / span).clamp(0.0, 1.0))
}

/// Stretches sorted and joined where they touch or overlap.
fn merge(mut stretches: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    stretches.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f32, f32)> = Vec::new();
    for (a, b) in stretches {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// What of the stretches `from` (sorted, apart) lies outside every one of `cuts`.
fn cut(from: &[(f32, f32)], cuts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let cuts = merge(cuts.to_vec());
    let mut out = Vec::new();
    for &(a, b) in from {
        let mut start = a;
        for &(c, d) in cuts.iter().filter(|c| c.1 > a && c.0 < b) {
            if c > start {
                out.push((start, c));
            }
            start = start.max(d);
        }
        if b > start {
            out.push((start, b));
        }
    }
    out
}

/// What of the stretches `from` lies inside `inside` (sorted, apart).
fn within(from: &[(f32, f32)], inside: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for &(a, b) in from {
        for &(c, d) in inside.iter().filter(|c| c.1 > a && c.0 < b) {
            out.push((a.max(c), b.min(d)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::RoadRibbons;

    /// Every chunk's paint, with the ribbons' triangles and the longest a chunk took (s).
    fn paint_everywhere(terrain: &Terrain) -> (FlatMesh, usize, f32, usize) {
        let (ribbons, markings) = (RoadRibbons::new(terrain), Markings::new(terrain));
        let (mut paint, mut roads, mut slowest, mut at) = (FlatMesh::default(), 0, 0.0, 0);
        for index in 0..terrain.chunk_count() {
            let (mut ribbon, mut structure, mut here) = Default::default();
            let start = std::time::Instant::now();
            let some = Some((&markings, &mut here));
            ribbons.mesh_painted(terrain, index, &mut ribbon, &mut structure, some);
            let took = start.elapsed().as_secs_f32();
            if took > slowest {
                (slowest, at) = (took, index);
            }
            roads += ribbon.triangles();
            paint.append(here);
        }
        (paint, roads, slowest, at)
    }

    /// A long left-hand curve (radius 150 m, 400 m along) of a secondary road 6.5 m wide in
    /// open country, centred on the origin.
    fn curve() -> Terrain {
        let points = (0..=400)
            .map(|k| {
                let angle = k as f32 / 150.0;
                Vec2::new(150.0 * angle.cos(), -150.0 * angle.sin()) + Vec2::new(-150.0, 200.0)
            })
            .collect();
        Terrain::flat().with_road(points, 6.5, RoadClass::Secondary, (0, 0))
    }

    /// The stretches (as angles around the curve's centre, in metres along its middle) of
    /// the paint whose vertices lie `offset` from the curve's middle line (± 2 cm).
    fn stretches_at(paint: &FlatMesh, offset: f32) -> Vec<(f32, f32)> {
        let centre = Vec2::new(-150.0, 200.0);
        let mut pieces = Vec::new();
        for tri in paint.positions.chunks(3) {
            let flat: Vec<Vec2> = tri.iter().map(|p| Vec2::new(p[0], p[2]) - centre).collect();
            let on = flat
                .iter()
                .all(|p| (p.length() - 150.0 - offset).abs() < 0.08);
            if on {
                let at = flat.iter().map(|p| (-p.y).atan2(p.x) * 150.0);
                let (lo, hi) = at.fold((f32::MAX, f32::MIN), |(l, h), a| (l.min(a), h.max(a)));
                pieces.push((lo, hi));
            }
        }
        // Joined where they touch (a dash is several quads).
        pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f32, f32)> = Vec::new();
        for (a, b) in pieces {
            match out.last_mut() {
                Some(last) if a <= last.1 + 1e-3 => last.1 = last.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out
    }

    #[test]
    fn dashes_keep_their_length_along_a_curve() {
        let (paint, ..) = paint_everywhere(&curve());
        let dashes = stretches_at(&paint, 0.0);
        assert!(dashes.len() >= 20, "{dashes:?}");
        for d in &dashes[..dashes.len() - 1] {
            assert!((d.1 - d.0 - RURAL_DASH).abs() < RURAL_DASH * 0.02, "{d:?}");
        }
        for pair in dashes.windows(2) {
            let gap = pair[1].0 - pair[0].1;
            assert!((gap - (BLOCK - RURAL_DASH)).abs() < 0.24, "{pair:?}");
        }
        // The edge lines are solid all the way (on the outside of the curve, the edge's
        // line runs a little longer than the middle).
        let reach = 6.5 / 2.0 - EDGE_GAP - LINE / 2.0;
        for side in [-reach, reach] {
            let edge = stretches_at(&paint, side);
            assert_eq!(edge.len(), 1, "{edge:?}");
            assert!((edge[0].1 - edge[0].0 - 400.0).abs() < 0.5, "{edge:?}");
        }
    }

    /// A secondary road along x and a tertiary leaving it southwards at x = 0, with a
    /// give-way line 6 m down it.
    fn junction() -> Terrain {
        let main = (0..=400)
            .map(|k| Vec2::new(k as f32 - 200.0, 0.0))
            .collect();
        let side = (0..=200).map(|k| Vec2::new(0.0, k as f32)).collect();
        let mut terrain = Terrain::flat()
            .with_road(main, 7.0, RoadClass::Secondary, (0, 0))
            .with_road(side, 6.0, RoadClass::Tertiary, (0, 0));
        terrain.junction_lines.push(crate::terrain::JunctionLine {
            road: 1,
            along: 6.0,
            stop: false,
        });
        terrain
    }

    #[test]
    fn the_minor_roads_centre_line_stops_short_of_the_junction() {
        let terrain = junction();
        let (paint, ..) = paint_everywhere(&terrain);
        let vertices = || paint.positions.iter().map(|p| Vec3::from_array(*p));
        // The side road's centre line: none within the main road's half width and the gap.
        let gap = 7.0 / 2.0 + JUNCTION_GAP;
        let centre = |v: &Vec3| v.x.abs() < 0.1 && v.z > 4.0 && (v.z - 6.0).abs() > 0.5;
        assert!(vertices().filter(centre).all(|v| v.z >= gap - 1e-3));
        assert!(vertices().filter(centre).any(|v| v.z > 20.0));
        // The main road's runs through (the side road is less important)...
        assert!(vertices().any(|v| v.z.abs() < 0.1 && v.x.abs() < 1.0));
        // ...its edge line on the side road's side is dashed across the mouth, the other
        // solid.
        let reach = 7.0 / 2.0 - EDGE_GAP - LINE / 2.0;
        let mouth = 3.0 + MOUTH_CORNER;
        let edge_at = |z: f32, x: f32| {
            paint.positions.chunks(3).any(|t| {
                t.iter().all(|p| (p[2] - z).abs() < 0.1) && {
                    let (lo, hi) = t
                        .iter()
                        .fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p[0]), h.max(p[0])));
                    lo <= x && x <= hi
                }
            })
        };
        let along_edge = |z: f32| (-60..60).filter(move |&x| edge_at(z, x as f32 + 0.5));
        let near = along_edge(reach).filter(|x| (*x as f32 + 0.5).abs() < mouth - 0.5);
        let near: Vec<i32> = near.collect();
        assert!(!near.is_empty() && near.len() < 9, "{near:?}");
        assert_eq!(along_edge(-reach).count(), 120);
        // The give-way line is across the half driving north to the junction (east),
        // 6 m down, in blocks (beside the side road's west edge line).
        let line: Vec<Vec3> = (vertices())
            .filter(|v| (v.z - 6.0).abs() < 0.26 && v.x > -2.6)
            .collect();
        assert!(line.iter().all(|v| v.x > -0.07), "{line:?}");
        assert!(line.iter().any(|v| v.x > 2.5) && line.iter().any(|v| v.x < 0.6));
        assert!(line.len() >= 3 * 6 * 3);
    }

    #[test]
    fn only_asphalt_main_roads_are_lined() {
        let terrain = Terrain::baked();
        let start = std::time::Instant::now();
        let markings = Markings::new(&terrain);
        println!(
            "markings planned in {:.1} ms",
            start.elapsed().as_secs_f32() * 1000.0
        );
        let with_junction_line: std::collections::HashSet<usize> =
            terrain.junction_lines.iter().map(|l| l.road).collect();
        let mut count = 0;
        for (r, road) in terrain.roads.iter().enumerate() {
            let main = road.class <= RoadClass::Unclassified;
            let ok = road.kind == RoadKind::Asphalt && road.for_cars() && !road.raised;
            let lined = markings.roads[r].as_ref().is_some_and(|p| p.lined);
            assert_eq!(lined, main && ok, "road {r}");
            let junction = with_junction_line.contains(&r);
            assert_eq!(markings.paints(r), ok && (main || junction), "road {r}");
            count += usize::from(lined);
        }
        assert!(count > 300, "{count}");
        // Residential streets, tracks and paths are there, and bare (but for stop and
        // give-way lines on asphalt).
        for class in [RoadClass::Residential, RoadClass::Track, RoadClass::Other] {
            let some = (terrain.roads.iter().enumerate()).filter(|(_, r)| r.class == class);
            assert!(some.clone().count() > 50);
            let bare = some.filter(|(r, _)| !with_junction_line.contains(r));
            assert!(bare.into_iter().all(|(r, _)| !markings.paints(r)));
        }
    }

    /// The paint lies on the drawn roads: every vertex 1 to 10 mm over the ribbon (the
    /// ground and the asphalt's lift) inside a painted road; every painted segment of the
    /// map builds (so every chunk does).
    #[test]
    fn the_whole_map_is_painted_on_the_ribbons() {
        let terrain = Terrain::baked();
        let markings = Markings::new(&terrain);
        let lift = RoadKind::Asphalt.lift();
        let mut per_chunk = vec![0; terrain.chunk_count()];
        let (mut worst, mut off, mut vertices) = ((0.0f32, 1.0f32), 0, 0);
        for (r, road) in terrain.roads.iter().enumerate() {
            if !markings.paints(r) {
                continue;
            }
            for i in 0..road.points.len() - 1 {
                let strip = Strip::new(&terrain, r, i);
                let rows: Vec<Vec<Vec3>> = (0..=strip.fine)
                    .map(|k| strip.row(k, 0..=strip.across))
                    .collect();
                let mut paint = FlatMesh::default();
                markings.segment(&strip, r, &rows, &strip.covered(r), &mut paint);
                per_chunk[terrain.chunk_at(road.points[i])] += paint.triangles();
                let (p, q) = (road.points[i], road.points[i + 1]);
                let reach = road.widest() / 2.0 / 0.7 + 0.01;
                for v in paint.positions.iter().map(|p| Vec3::from_array(*p)) {
                    let over = v.y - terrain.ground(v.x, v.z, v.y).height - lift;
                    worst = (worst.0.max(over), worst.1.min(over));
                    off += usize::from(!(0.001..0.010).contains(&over));
                    vertices += 1;
                    // Inside the road (mitred ends stretch up to 1/0.7).
                    let t = ((v.xz() - p).dot(q - p) / p.distance_squared(q)).clamp(0.0, 1.0);
                    assert!(v.xz().distance(p.lerp(q, t)) <= reach, "{v} on road {r}");
                }
            }
        }
        let total: usize = per_chunk.iter().sum();
        // The ribbon itself lies off `ground` by a few mm (it's looked up a little inside
        // its edges, and linear between its vertices), at junctions by a few cm.
        println!(
            "{total} paint triangles; paint over the ground: {:.4} to {:.4} m, {off} of \
             {vertices} vertices outside 1 to 10 mm",
            worst.1, worst.0
        );
        assert!(total > 100_000);
        assert!(off < vertices / 200, "{off} of {vertices}");
        assert!(worst.1 > -0.04 && worst.0 < 0.08, "{worst:?}");
        // What the paint costs the chunk with the most of it.
        let most = (0..per_chunk.len()).max_by_key(|&c| per_chunk[c]).unwrap();
        let ribbons = RoadRibbons::new(&terrain);
        let best = |f: &mut dyn FnMut()| {
            (0..5)
                .map(|_| {
                    let start = std::time::Instant::now();
                    f();
                    start.elapsed().as_secs_f32() * 1000.0
                })
                .fold(f32::MAX, f32::min)
        };
        let (mut a, mut b, mut c) = (
            FlatMesh::default(),
            FlatMesh::default(),
            FlatMesh::default(),
        );
        let plain = best(&mut || ribbons.mesh(&terrain, most, &mut a, &mut b));
        let painted = best(&mut || {
            let some = Some((&markings, &mut c));
            ribbons.mesh_painted(&terrain, most, &mut a, &mut b, some);
        });
        println!(
            "chunk {most}: {} paint triangles, ribbons {plain:.2} ms, with paint {painted:.2} ms",
            per_chunk[most]
        );
    }
}
