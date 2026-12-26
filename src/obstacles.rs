//! The map's houses, tree trunks, fences, bridge parapets, foot bridges' piers and edge
//! barricades as boxes for collisions: made per group of chunks as the map's groups come
//! (`terrain::stream`, a map read whole too), each group's in a tile of its own
//! (`Obstacles::tiled`); a made-up map's (`build`) at startup, in one tile.

use bevy::prelude::*;

use crate::buildings::Shell;
use crate::fences;
use crate::physics::collision::{Obstacles, Tile, Upright};
use crate::terrain::{DECK_DEPTH, PARAPET_HEIGHT, PARAPET_WIDTH, RoadKind, Terrain};
use crate::trees::Forest;

/// Grid cell (m): about the trees' spacing, so a cell holds one or two.
const CELL: f32 = 8.0;

pub struct ObstaclesPlugin;

impl Plugin for ObstaclesPlugin {
    fn build(&self, app: &mut App) {
        // (A map read or streamed comes with its own.)
        app.add_systems(Startup, |mut terrain: ResMut<Terrain>| {
            if terrain.obstacles.is_empty() {
                terrain.obstacles = build(&terrain);
            }
        });
    }
}

/// Every house (walls up to the ridge: its fitted box, or boxes covering the survey's
/// footprint, `buildings::cover`), every tree trunk (a square as wide as it), the
/// fences (in pieces), the placed things (the gardens', crosses, shrines, bus stops, hunting
/// stands …), the street lanterns' poles, the parapets along bridges (in pieces a couple of
/// metres long, down to the slab's bottom, so nothing slips under them) and the foot bridges'
/// piers: all the map's in one tile (a made-up map's, the tests'; a map in groups has a tile a
/// group).
pub fn build(terrain: &Terrain) -> Obstacles {
    let mut boxes = Vec::new();
    each(terrain, &Which::All, &mut |key, b| boxes.push((key, b)));
    Obstacles::tiled(vec![std::sync::Arc::new(tile(boxes))])
}

/// A tile of a streamed map's obstacles (`Obstacles::tiled`) from boxes with their keys
/// (ascending, each once: the whole map's boxes in `build`'s order, some of those here).
pub(crate) fn tile(boxes: Vec<(Key, Upright)>) -> Tile {
    Tile::new(boxes, CELL)
}

/// A box's place in `build`'s order: what made it (houses, trees, parapets, piers, fences,
/// lanterns, things, barricades), which of those on the whole map (a chunk for trees),
/// which of its boxes.
pub(crate) use crate::physics::collision::Key;

/// Which of the map's obstacles `each` makes: all (a made-up map), or those of what group
/// `group` brought (by their places in the terrain's lists, and its chunks' trees; of a
/// fence only the pieces reaching its chunks, `Terrain::reaches_group`), or those of the
/// whole-map layer (parapets, piers, barricades).
pub(crate) enum Which<'a> {
    All,
    Group {
        group: UVec2,
        buildings: &'a [usize],
        fences: &'a [usize],
        lanterns: &'a [usize],
        things: &'a [usize],
        chunks: &'a [usize],
        /// The trees round the group's chunks (`group_forest`), if made already.
        forest: Option<&'a Forest>,
    },
    Layer,
}

/// The trees round a group's chunks `chunks` (its trees' boxes, `Which::Group`), to be
/// made (`MakingForest::more`).
pub(crate) fn group_forest(terrain: &Terrain, chunks: &[usize]) -> crate::trees::MakingForest {
    let (lo, hi) = (chunks.iter())
        .map(|&c| terrain.chunk_bounds(c))
        .fold((Vec2::MAX, Vec2::MIN), |(lo, hi), (a, b)| {
            (lo.min(a), hi.max(b))
        });
    Forest::making(terrain, lo, hi)
}

/// The obstacles `which` says, each with its key (ascending), into `out`. One whose
/// making needed ground that isn't here is left out (made again once that's here,
/// `stream`), so every box made is the whole map's. Returns whether none was left out.
pub(crate) fn each(terrain: &Terrain, which: &Which, out: &mut dyn FnMut(Key, Upright)) -> bool {
    use crate::terrain::List;
    // Makes one thing's boxes, only if no ground it needed is missing. (Its boxes are
    // numbered on from the key's third part.)
    let mut made = Vec::new();
    let mut complete = true;
    let mut item = |key: Key, make: &mut dyn FnMut(&mut Vec<Upright>)| {
        made.clear();
        let ((), missed) = crate::terrain::watch_missing(|| make(&mut made));
        if missed {
            complete = false;
            return;
        }
        for (k, b) in made.drain(..).enumerate() {
            out((key.0, key.1, key.2 + k as u32), b);
        }
    };
    let all = |n: usize| (0..n).collect::<Vec<usize>>();
    let (buildings, fences, lanterns, things, chunks, layer) = match which {
        Which::All => (
            all(terrain.buildings.len()),
            all(terrain.fences.len()),
            all(terrain.lanterns.len()),
            all(terrain.things.len()),
            (0..terrain.chunk_count()).collect(),
            true,
        ),
        Which::Group {
            buildings,
            fences,
            lanterns,
            things,
            chunks,
            ..
        } => (
            buildings.to_vec(),
            fences.to_vec(),
            lanterns.to_vec(),
            things.to_vec(),
            chunks.to_vec(),
            false,
        ),
        Which::Layer => Default::default(),
    };
    let layer = layer || matches!(which, Which::Layer);
    for i in buildings {
        let building = &terrain.buildings[i];
        let key = (0, terrain.id(List::Buildings, i) as u32, 0);
        // A building of the survey's shape: boxes following its footprint (once, by the
        // building whose looks it takes).
        if let Some(s) = building.shape {
            let shape = &terrain.shapes[s as usize];
            if shape.building == i {
                item(key, &mut |made| {
                    made.extend(crate::buildings::solids(terrain, shape));
                });
            }
            continue;
        }
        item(key, &mut |made| {
            if let Some(shell) = Shell::of(terrain, building) {
                let f = &shell.footprint;
                made.push(Upright {
                    center: f.center,
                    half: Vec2::new(f.length, f.width) / 2.0,
                    bottom: shell.bottom,
                    top: shell.top + shell.roof_rise(),
                    angle: f.axis.to_angle(),
                });
            }
        });
    }
    if !chunks.is_empty() {
        let made;
        let forest = match which {
            Which::Group {
                forest: Some(forest),
                ..
            } => *forest,
            Which::All => {
                made = Forest::new(terrain);
                &made
            }
            _ => {
                let mut making = group_forest(terrain, &chunks);
                while !making.more(terrain, f32::INFINITY) {}
                made = making.done();
                &made
            }
        };
        for chunk in chunks {
            item((1, chunk as u32, 0), &mut |made| {
                for tree in forest.trees(terrain, chunk) {
                    if let Some((radius, height)) = tree.trunk() {
                        made.push(Upright {
                            center: tree.ground.xz(),
                            half: Vec2::splat(radius),
                            bottom: tree.ground.y - 0.5,
                            top: tree.ground.y + height,
                            angle: 0.0,
                        });
                    }
                }
            });
        }
    }
    if layer {
        for (r, road) in terrain.roads.iter().enumerate() {
            if !road.bridge || road.kind == RoadKind::Water {
                continue;
            }
            item((2, r as u32, 0), &mut |made| {
                let edge = |i: usize| road.heights[i] - road.crown * road.width / 2.0;
                let n = road.points.len();
                for i in (0..n - 1).step_by(2) {
                    let j = (i + 2).min(n - 1);
                    let (a, b) = (road.points[i], road.points[j]);
                    let axis = (b - a).normalize_or_zero();
                    let (low, high) = (edge(i).min(edge(j)), edge(i).max(edge(j)));
                    for out in [axis.perp(), -axis.perp()] {
                        made.push(Upright {
                            center: (a + b) / 2.0 + out * (road.width + PARAPET_WIDTH) / 2.0,
                            half: Vec2::new(a.distance(b) / 2.0, PARAPET_WIDTH / 2.0),
                            bottom: low - DECK_DEPTH,
                            top: high + PARAPET_HEIGHT,
                            angle: axis.to_angle(),
                        });
                    }
                }
            });
        }
        let places: Vec<(usize, usize)> = terrain.pier_places().collect();
        for (k, (r, at)) in places.into_iter().enumerate() {
            item((3, k as u32, 0), &mut |made| {
                made.extend(terrain.pier(r, at).map(|pier| pier.solid()));
            });
        }
    }
    for i in fences {
        let fence = &terrain.fences[i];
        let id = terrain.id(List::Fences, i) as u32;
        let pieces = fences::pieces(fence, i);
        // Each post's ground found once: a run mostly starts where the one before ended
        // (kept only if that one was made with all it needed here).
        let mut last: Option<(Vec2, f32)> = None;
        for run in fences::runs(fence, pieces.len()) {
            let run_pieces = &pieces[run.clone()];
            // (A fence's runs each on their own: a long one's reach far. A group makes
            // those with a piece reaching its chunks: each run is made by every group
            // under it, the same boxes, the same keys.)
            if let Which::Group { group, .. } = which {
                let wide = fence.thickness().max(fences::SOLID);
                let reaches = run_pieces.iter().any(|piece| {
                    let (lo, hi) = (piece.a.min(piece.b) - wide, piece.a.max(piece.b) + wide);
                    terrain.reaches_group(lo, hi, *group)
                });
                if !reaches {
                    continue;
                }
            }
            // (Its boxes numbered on from its first piece's: a run makes at most as many
            // as it has pieces.)
            item((4, id, run.start as u32), &mut |made| {
                let (end, missed) = crate::terrain::watch_missing(|| {
                    fences::solids(terrain, fence, run_pieces, last, made)
                });
                last = end.filter(|_| !missed);
            });
        }
    }
    // The street lanterns' poles.
    for i in lanterns {
        let lantern = &terrain.lanterns[i];
        if !lantern.wall {
            item((5, terrain.id(List::Lanterns, i) as u32, 0), &mut |made| {
                made.push(crate::lanterns::solid(terrain, lantern));
            });
        }
    }
    // The placed things.
    for i in things {
        item((6, terrain.id(List::Things, i) as u32, 0), &mut |made| {
            made.push(crate::things::solid(terrain, &terrain.things[i]));
        });
    }
    // The barricades closing the roads near the map's edge, solid for every car.
    if layer {
        for (k, barricade) in terrain.edge_barricades().iter().enumerate() {
            item((7, k as u32, 0), &mut |made| {
                made.push(barricade.solid(terrain))
            });
        }
    }
    complete
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn houses_and_trees_become_obstacles() {
        let terrain = Terrain::baked();
        let start = std::time::Instant::now();
        let obstacles = build(&terrain);
        let houses = terrain.buildings.len();
        println!(
            "{} obstacles ({houses} buildings) in {:?}",
            obstacles.len(),
            start.elapsed()
        );
        assert!(obstacles.len() > houses);
    }
}
