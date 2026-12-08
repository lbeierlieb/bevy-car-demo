//! The motorway's carriageways (`highway=motorway`, one way): a German cross-section with
//! a hard shoulder on the right, and the road moved off its OSM line to where that puts it.
//!
//! - **Width** (`carriageway`): the left edge strip `STRIP`, the left lane `FIRST_LANE`,
//!   the others `LANE` each, and the shoulder `SHOULDER`, but where the rightmost lane is a
//!   merge or exit lane (`lanes` 3 or more, its `turn:lanes` a merge or a turn right, or its
//!   `change:lanes` `no` or `not_left`) that lane takes the shoulder's place (the game's
//!   lane layout swaps them where it opens, `lanes.rs`). `width` tags are ignored (they
//!   rarely include the shoulder consistently).
//! - **Where it lies** (`widen`): mapped carriageways lie with their OSM line on the line
//!   between the left lane and the next (the two carriageways' lines are 9.7–11.9 m apart
//!   on Gerach: centred, the wider roads would run into each other), so each point moves
//!   right as driven by half its width less `STRIP` and `FIRST_LANE`: the left edge stays
//!   where it was, the shoulder and the merge lanes widen it to the right. Points shared
//!   with other roads (the ramps' ends) move with it, the other road following over
//!   `DRAG` (a smoothstep).
//! - **Tapers**: where a carriageway runs on into a wider one (`runs_into`), or ends at a
//!   ramp's node where the next carriageway way starts (`goes_on`), the narrower one widens
//!   over `SWAP` (the shoulder turning into the merge or exit lane over the same stretch).

use std::collections::HashMap;

use crate::Point;
use crate::osm::Tags;
use crate::roads::{Facts, Road, change, turn};

/// The left edge strip, beside the left lane (m).
pub const STRIP: f64 = 0.75;
/// The left lane's width, and the others' (m).
pub const FIRST_LANE: f64 = 3.5;
pub const LANE: f64 = 3.75;
/// The hard shoulder (m).
pub const SHOULDER: f64 = 2.5;
/// A carriageway widening into a merge or exit lane does so over this far (m), at most
/// half its length.
pub const SWAP: f64 = 30.0;
/// A road sharing a point with a carriageway follows its move over this far from it (m),
/// at most half its length.
const DRAG: f64 = 30.0;
/// Width differences smaller than this aren't tapered (m; as `roads::taper`).
const TAPER_LEAST: f64 = 0.25;

/// A carriageway of the motorway (`highway=motorway`, one way): its width and whether its
/// rightmost lane takes the shoulder's place.
pub fn carriageway(tags: &Tags) -> Option<(f64, bool)> {
    if tags.get("highway").map(String::as_str) != Some("motorway") {
        return None;
    }
    let facts = Facts::of(tags);
    let lanes = match facts.oneway {
        1 => facts.forward,
        2 => facts.backward,
        _ => return None,
    };
    let n = if facts.lanes > 0 { facts.lanes } else { 2 }.max(1) as usize;
    let last = (lanes.count as usize).checked_sub(1);
    let (turns, changes) = last.map_or((0, 0), |i| (lanes.turns[i], lanes.change[i]));
    let merging = turns & (turn::MERGE_TO_LEFT | turn::MERGE_TO_RIGHT) != 0
        || (turns & turn::RIGHT != 0 && turns & turn::THROUGH == 0);
    let kept = matches!(changes, change::NO | change::NOT_LEFT);
    let in_shoulder = n >= 3 && (merging || kept);
    let width = STRIP + FIRST_LANE + LANE * (n - 1) as f64;
    Some((
        if in_shoulder { width } else { width + SHOULDER },
        in_shoulder,
    ))
}

/// The carriageways' tapers into merge and exit lanes and their move off the OSM line
/// (see the module's docs), after `roads::taper`. Returns how many roads were moved.
pub fn widen(roads: &mut [Road]) -> usize {
    taper(roads);
    let length = |road: &Road| -> f64 {
        (road.points.windows(2))
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum()
    };
    // Each carriageway point's move, right as driven.
    let moves: Vec<Vec<Point>> = (roads.iter())
        .map(|road| {
            if !road.shoulder {
                return Vec::new();
            }
            let side = if road.facts.oneway == 2 { -1.0 } else { 1.0 };
            let n = road.points.len();
            (0..n)
                .map(|i| {
                    let (a, b) = (
                        road.points[i.saturating_sub(1)],
                        road.points[(i + 1).min(n - 1)],
                    );
                    let l = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
                    let by = side * (road.widths[i] / 2.0 - STRIP - FIRST_LANE);
                    // Right of the heading (x east, z south).
                    (-(b.1 - a.1) / l * by, (b.0 - a.0) / l * by)
                })
                .collect()
        })
        .collect();
    // Per node on a carriageway, its move: the mean of the carriageways' there.
    let mut at_node: HashMap<i64, (Point, f64)> = HashMap::new();
    for (road, moves) in roads.iter().zip(&moves) {
        for (node, m) in road.nodes.iter().zip(moves) {
            if let Some(node) = node {
                let entry = at_node.entry(*node).or_insert(((0.0, 0.0), 0.0));
                entry.0 = (entry.0.0 + m.0, entry.0.1 + m.1);
                entry.1 += 1.0;
            }
        }
    }
    let node_move = |node: &Option<i64>| {
        let (sum, n) = at_node.get(&(*node)?)?;
        Some((sum.0 / n, sum.1 / n))
    };
    let mut moved = 0;
    for (road, moves) in roads.iter_mut().zip(&moves) {
        if road.shoulder {
            for (i, p) in road.points.iter_mut().enumerate() {
                let m = node_move(&road.nodes[i]).unwrap_or(moves[i]);
                *p = (p.0 + m.0, p.1 + m.1);
            }
            moved += 1;
            continue;
        }
        // Another road: its points on carriageways move with them, the rest follow.
        let pinned: Vec<(usize, Point)> = (road.nodes.iter().enumerate())
            .filter_map(|(i, node)| Some((i, node_move(node)?)))
            .collect();
        if pinned.is_empty() {
            continue;
        }
        let reach = DRAG.min(length(road) / 2.0).max(1e-3);
        let mut along = vec![0.0];
        for w in road.points.windows(2) {
            along.push(along.last().unwrap() + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
        }
        for (i, p) in road.points.iter_mut().enumerate() {
            let (mut dx, mut dz) = (0.0, 0.0);
            for &(j, m) in &pinned {
                let t = (1.0 - (along[i] - along[j]).abs() / reach).clamp(0.0, 1.0);
                let w = t * t * (3.0 - 2.0 * t);
                dx += m.0 * w;
                dz += m.1 * w;
            }
            *p = (p.0 + dx, p.1 + dz);
        }
        moved += 1;
    }
    moved
}

/// Tapers every carriageway end running on into a wider carriageway over `SWAP`: at
/// joints (`runs_into`) and where it ends at a node the next carriageway way starts from
/// (`goes_on`). Updates `ends` and `widths`.
fn taper(roads: &mut [Road]) {
    let total = |road: &Road| -> f64 {
        (road.points.windows(2))
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum()
    };
    let mut ends = Vec::new();
    for (r, road) in roads.iter().enumerate().filter(|(_, r)| r.shoulder) {
        for e in 0..2 {
            let next = road.runs_into[e].or_else(|| goes_on(roads, r, e));
            let Some((o, _)) = next.filter(|&(o, _)| roads[o].shoulder) else {
                continue;
            };
            let wide = roads[o].width;
            if road.bridge || roads[o].bridge || wide - road.width < TAPER_LEAST {
                continue;
            }
            ends.push((r, e, wide));
        }
    }
    for (r, e, wide) in ends {
        let length = SWAP.min(total(&roads[r]) / 2.0);
        roads[r].ends[e] = (wide, length);
    }
    for road in roads.iter_mut().filter(|r| r.shoulder) {
        let total = total(road);
        let mut along = 0.0;
        for i in 0..road.points.len() {
            if i > 0 {
                let (a, b) = (road.points[i - 1], road.points[i]);
                along += (b.0 - a.0).hypot(b.1 - a.1);
            }
            road.widths[i] = road.width_at(along, total);
        }
    }
}

/// Where carriageway `r`'s end `e` is a node other roads meet at too (no `runs_into`):
/// the carriageway way the traffic goes on into there (or comes from), and its end.
pub fn goes_on(roads: &[Road], r: usize, e: usize) -> Option<(usize, usize)> {
    let road = &roads[r];
    let node = if e == 0 {
        road.nodes[0]
    } else {
        road.nodes[road.nodes.len() - 1]
    }?;
    // Traffic leaves at the last point along the points, the first against them.
    let leaves = |road: &Road, e: usize| (e == 1) == (road.facts.oneway == 1);
    (roads.iter().enumerate())
        .filter(|&(o, other)| o != r && other.shoulder)
        .flat_map(|(o, other)| {
            let last = other.nodes.len() - 1;
            [(o, 0, other.nodes[0]), (o, 1, other.nodes[last])]
        })
        .filter(|&(o, oe, n)| n == Some(node) && leaves(&roads[o], oe) != leaves(road, e))
        .map(|(o, oe, _)| (o, oe))
        .next()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(list: &[(&str, &str)]) -> Tags {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    /// Two lanes and the shoulder; a merge or exit lane in the shoulder's place; a third
    /// lane that isn't one keeps the shoulder; links and two-way motorways aren't
    /// carriageways.
    #[test]
    fn carriageways_are_as_wide_as_their_lanes_and_shoulder() {
        let way = |extra: &[(&str, &str)]| {
            let mut list = vec![("highway", "motorway"), ("oneway", "yes")];
            list.extend_from_slice(extra);
            carriageway(&tags(&list))
        };
        assert_eq!(way(&[("lanes", "2")]), Some((10.5, false)));
        assert_eq!(way(&[]), Some((10.5, false)));
        assert_eq!(way(&[("lanes", "2"), ("width", "7")]), Some((10.5, false)));
        let merge = [("lanes", "3"), ("turn:lanes", "none|none|merge_to_left")];
        assert_eq!(way(&merge), Some((11.75, true)));
        let exit = [("lanes", "3"), ("turn:lanes", "none|none|slight_right")];
        assert_eq!(way(&exit), Some((11.75, true)));
        let kept = [("lanes", "3"), ("change:lanes", "yes|not_right|no")];
        assert_eq!(way(&kept), Some((11.75, true)));
        assert_eq!(way(&[("lanes", "3")]), Some((14.25, false)));
        let link = tags(&[("highway", "motorway_link"), ("lanes", "2")]);
        assert_eq!(carriageway(&link), None);
        let two_way = tags(&[("highway", "motorway"), ("oneway", "no")]);
        assert_eq!(carriageway(&two_way), None);
    }
}
