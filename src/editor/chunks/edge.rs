//! The map's edge as the selection will make it: the barricades' line (`EDGE_BARRICADES`
//! in from the nearest chunk that's out) and the rescue line (`EDGE_RESCUE`), as lines
//! traced on a 4 m field of `Chunks::distance_out` in the chunks along the edge, and
//! where roads cross the barricades' line (a barricade each).

use std::collections::HashMap;

use bevy::prelude::*;

use super::selection::Chunks;
use crate::terrain::{EDGE_BARRICADES, EDGE_RESCUE};

/// The field's step (m); a chunk's side is a whole number of them.
const STEP: f32 = 4.0;

/// The edge's lines and barricades.
#[derive(Default, Clone)]
pub struct Edge {
    pub barricades: Vec<Vec<Vec2>>,
    pub rescue: Vec<Vec<Vec2>>,
    /// Where a road crosses the barricades' line.
    pub marks: Vec<Vec2>,
}

impl Edge {
    /// The edge of `chunks`, with barricades on `roads` (each a line of map points).
    pub fn new<'a>(chunks: &Chunks, roads: impl IntoIterator<Item = &'a [Vec2]>) -> Edge {
        let (barricades, rescue) = lines(chunks);
        let marks = (roads.into_iter())
            .flat_map(|road| crossings(chunks, road))
            .collect();
        Edge {
            barricades,
            rescue,
            marks,
        }
    }
}

/// Where the line `road` crosses the barricades' line (found to a few centimetres).
pub fn crossings(chunks: &Chunks, road: &[Vec2]) -> Vec<Vec2> {
    let inside = |p: Vec2| chunks.distance_out(p) >= EDGE_BARRICADES;
    let mut found = Vec::new();
    for pair in road.windows(2) {
        let (mut a, mut b) = (pair[0], pair[1]);
        let a_in = inside(a);
        if a_in == inside(b) {
            continue;
        }
        while a.distance(b) > 0.05 {
            let m = (a + b) / 2.0;
            if inside(m) == a_in {
                a = m;
            } else {
                b = m;
            }
        }
        found.push((a + b) / 2.0);
    }
    found
}

/// The barricades' and the rescue line, as polylines.
fn lines(chunks: &Chunks) -> (Vec<Vec<Vec2>>, Vec<Vec<Vec2>>) {
    let g = chunks.grid;
    let n = (g.side / STEP).round() as i32;
    let mut segments = [Vec::new(), Vec::new()];
    for c in chunks.iter().filter(|c| chunks.near_edge(*c)) {
        // The field on the chunk's samples, by global sample index (so neighbours compute
        // the same values and points on their shared side).
        let base = c * n;
        let point = |s: IVec2| g.origin + s.as_vec2() * STEP;
        let size = (n + 1) as usize;
        let field: Vec<f32> = (0..=n)
            .flat_map(|j| (0..=n).map(move |i| IVec2::new(i, j)))
            .map(|o| chunks.distance_out(point(base + o)))
            .collect();
        let at = |i: i32, j: i32| field[j as usize * size + i as usize];
        for (k, level) in [EDGE_BARRICADES, EDGE_RESCUE].into_iter().enumerate() {
            // A hair off the line, so no sample (they lie on whole metres) is on it: a
            // sample on it would be a crossing of several cells, forking the line.
            let level = level + 0.0137;
            // Where the level crosses the side between two samples (from the lower index
            // to the higher, so both chunks find the same point).
            let cross = |a: IVec2, b: IVec2| {
                let (va, vb) = (at(a.x, a.y), at(b.x, b.y));
                let t = (level - va) / (vb - va);
                point(base + a).lerp(point(base + b), t)
            };
            for j in 0..n {
                for i in 0..n {
                    let corners = [
                        IVec2::new(i, j),
                        IVec2::new(i + 1, j),
                        IVec2::new(i + 1, j + 1),
                        IVec2::new(i, j + 1),
                    ];
                    let above = corners.map(|s| at(s.x, s.y) >= level);
                    // The cell's sides, each from its lower sample index to the higher.
                    let sides = [
                        (corners[0], corners[1]),
                        (corners[1], corners[2]),
                        (corners[3], corners[2]),
                        (corners[0], corners[3]),
                    ];
                    let crossed: Vec<Vec2> = (sides.iter())
                        .filter(|(a, b)| {
                            above[corners.iter().position(|c| c == a).unwrap()]
                                != above[corners.iter().position(|c| c == b).unwrap()]
                        })
                        .map(|&(a, b)| cross(a, b))
                        .collect();
                    // Two crossings: one segment; four (a saddle): sides paired in turn.
                    for pair in crossed.as_chunks::<2>().0 {
                        segments[k].push([pair[0], pair[1]]);
                    }
                }
            }
        }
    }
    let [barricades, rescue] = segments;
    (chain(barricades), chain(rescue))
}

/// Joins segments that share ends into polylines.
fn chain(segments: Vec<[Vec2; 2]>) -> Vec<Vec<Vec2>> {
    let key = |p: Vec2| ((p.x * 100.0).round() as i64, (p.y * 100.0).round() as i64);
    let mut at: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, s) in segments.iter().enumerate() {
        for p in s {
            at.entry(key(*p)).or_default().push(i);
        }
    }
    let mut used = vec![false; segments.len()];
    let mut lines = Vec::new();
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let mut line = std::collections::VecDeque::from(segments[start].to_vec());
        // Grow at the back, then at the front.
        for front in [false, true] {
            loop {
                let end = if front { line[0] } else { line[line.len() - 1] };
                let next = (at.get(&key(end)).into_iter().flatten()).find(|&&i| !used[i]);
                let Some(&i) = next else {
                    break;
                };
                used[i] = true;
                let s = segments[i];
                let far = if key(s[0]) == key(end) { s[1] } else { s[0] };
                if front {
                    line.push_front(far);
                } else {
                    line.push_back(far);
                }
            }
        }
        lines.push(line.into());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::super::selection::Grid;
    use super::*;

    /// On an L the barricades' line runs 100 m in, round the inner corner as an arc;
    /// it's one closed line, and a road across the arm is barricaded where it crosses.
    #[test]
    fn the_edge_lines_follow_an_l() {
        let g = Grid::new(Vec2::new(-4800.0, -4224.0), 96.0);
        let mut chunks = Chunks::empty(g);
        chunks.add(IVec2::new(0, 0), IVec2::new(9, 4));
        chunks.add(IVec2::new(0, 5), IVec2::new(4, 9));
        let road = [
            g.origin + Vec2::new(700.0, -50.0),
            g.origin + Vec2::new(700.0, 300.0),
        ];
        let edge = Edge::new(&chunks, [&road[..]]);
        assert_eq!(edge.barricades.len(), 1, "one line round the L");
        let line = &edge.barricades[0];
        assert!(line.len() > 50 && line[0].distance(line[line.len() - 1]) < 0.01);
        for p in line {
            let d = chunks.distance_out(*p);
            assert!((d - EDGE_BARRICADES).abs() < 1.0, "{p} is {d} m in");
        }
        assert_eq!(edge.rescue.len(), 1);
        // The road enters at the top and runs on into the arm: one crossing, 100 m in.
        assert_eq!(edge.marks.len(), 1);
        assert!((edge.marks[0] - (g.origin + Vec2::new(700.0, 100.0))).length() < 0.1);
    }

    /// Gerach's chunks give the barricades the game puts (`edge_barricades`).
    #[test]
    fn gerachs_chunks_have_the_games_barricades() {
        use crate::terrain::{RoadClass, Terrain};
        let terrain = Terrain::baked();
        let chunks = Chunks::baked(&terrain);
        let roads = (terrain.roads.iter())
            .filter(|r| r.for_cars() && r.class != RoadClass::Track)
            .map(|r| &r.points[..]);
        let edge = Edge::new(&chunks, roads);
        let game = terrain.edge_barricades();
        assert_eq!(edge.marks.len(), game.len());
        for mark in &edge.marks {
            assert!(game.iter().any(|b| b.at.distance(*mark) < 0.1), "{mark}");
        }
        assert_eq!((edge.barricades.len(), edge.rescue.len()), (1, 1));
    }

    /// The tool's edge is the game's: on a map with chunks taken away (an L with a hole),
    /// `Chunks::distance_out` of the same selection is `Terrain::edge_distance`
    /// everywhere, and the tool's barricade marks are the game's barricades.
    #[test]
    fn the_tools_edge_is_the_games_on_a_masked_map() {
        use crate::terrain::{RoadClass, Terrain};
        let gone = |c: IVec2| (c.x >= 50 && c.y < 44) || c == IVec2::new(20, 20);
        let terrain = Terrain::baked_whole().masked(|c| !gone(c));
        // The view reads the map's chunks (`Terrain::has_chunk`): those taken away are out.
        let chunks = Chunks::baked(&terrain);
        let (first, last) = terrain.grid_chunks();
        let hole = first + IVec2::new(20, 20);
        assert!(!chunks.has(hole) && !chunks.is_baked(hole));
        assert!(super::super::selection::rect(first, last).any(|c| chunks.has(c)));
        let (lo, hi) = terrain.bounds();
        for k in 0..20_000u32 {
            let t = Vec2::new(
                crate::terrain::hash(k * 2) * 1.1 - 0.05,
                crate::terrain::hash(k * 2 + 1) * 1.1 - 0.05,
            );
            let p = lo + (hi - lo) * t;
            assert_eq!(chunks.distance_out(p), terrain.edge_distance(p), "at {p}");
        }
        let roads = (terrain.roads.iter())
            .filter(|r| r.for_cars() && r.class != RoadClass::Track)
            .map(|r| &r.points[..]);
        let edge = Edge::new(&chunks, roads);
        let game = terrain.edge_barricades();
        assert_eq!(edge.marks.len(), game.len());
        for mark in &edge.marks {
            assert!(game.iter().any(|b| b.at.distance(*mark) < 0.1), "{mark}");
        }
    }
}
