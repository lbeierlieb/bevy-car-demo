//! Chunks that can't be taken away: those holding something placed (a shop or its spot,
//! an event's marker, a race's grid, checkpoints and the road between them, a drag
//! strip, the spawn point and the join spots around it), and those within the edge's
//! barricades and `SET_DOWN_IN` of it, so it stays inside them.

use std::collections::HashMap;

use bevy::prelude::*;

use super::selection::Grid;
use crate::events;
use crate::terrain::{EDGE_BARRICADES, SET_DOWN_IN, Spawn, Terrain};

/// A place must stay this far inside the map's edge (m): inside the barricades, where
/// cars are set down.
pub const KEEP_IN: f32 = EDGE_BARRICADES + SET_DOWN_IN;

/// Something placed: what it is (for the reason), its points (a line if more than
/// one), and how far round them the map must reach (m).
#[derive(Clone, Debug)]
pub struct Place {
    pub what: String,
    pub points: Vec<Vec2>,
    pub reach: f32,
}

/// The chunks that can't go, each with what holds it (the first found).
#[derive(Default, Clone)]
pub struct Protected {
    why: HashMap<IVec2, String>,
}

impl Protected {
    pub fn new(grid: &Grid, places: &[Place]) -> Protected {
        let mut why = HashMap::new();
        for place in places {
            // A line is sampled every few metres; each sample holds the chunks within
            // its reach.
            let mut samples = vec![place.points[0]];
            for pair in place.points.windows(2) {
                let steps = (pair[0].distance(pair[1]) / 8.0).ceil().max(1.0) as usize;
                samples.extend((1..=steps).map(|k| pair[0].lerp(pair[1], k as f32 / steps as f32)));
            }
            for p in samples {
                let (lo, hi) = (
                    grid.chunk_at(p - place.reach),
                    grid.chunk_at(p + place.reach),
                );
                for c in super::selection::rect(lo, hi) {
                    let (a, b) = grid.rect(c);
                    if (a - p).max(p - b).max(Vec2::ZERO).length() <= place.reach {
                        why.entry(c).or_insert_with(|| place.what.clone());
                    }
                }
            }
        }
        Protected { why }
    }

    /// What holds chunk `c`, if anything.
    pub fn why(&self, c: IVec2) -> Option<&str> {
        self.why.get(&c).map(String::as_str)
    }

    pub fn chunks(&self) -> impl Iterator<Item = IVec2> + '_ {
        self.why.keys().copied()
    }
}

/// The places of the shops' and the events' lists (their text, as in `assets/`) and the
/// spawn point on this map. A route the server would refuse still holds its grid and
/// checkpoints.
pub fn places(terrain: &Terrain, shops: &str, events_list: &str, spawn: &Spawn) -> Vec<Place> {
    let mut places = Vec::new();
    let mut place = |what: String, points: Vec<Vec2>, reach: f32| {
        if !points.is_empty() {
            places.push(Place {
                what,
                points,
                reach,
            });
        }
    };
    match crate::shops::parse(shops) {
        Ok(shops) => {
            for shop in shops {
                let (spot, _) = crate::shops::kerb(terrain, shop.at);
                place(format!("the shop {}", shop.name), vec![shop.at], KEEP_IN);
                place(format!("the spot of {}", shop.name), vec![spot], KEEP_IN);
            }
        }
        Err(e) => warn!("Chunks: the shops' list: {e}"),
    }
    match events::parse(events_list) {
        Ok(mut list) => {
            let roads = events::routes::Roads::new(terrain);
            for event in &mut list {
                place(format!("the event {}", event.name), vec![event.at], KEEP_IN);
                if events::resolve_strip(event, terrain).is_ok()
                    && let Some(strip) = &event.strip
                {
                    place(
                        format!("{}'s strip", event.name),
                        strip.line.clone(),
                        KEEP_IN,
                    );
                }
                for route in &mut event.routes {
                    let grid = route.grid.iter().map(|spot| spot.at);
                    for at in grid.collect::<Vec<_>>() {
                        place(format!("the grid of {}", route.name), vec![at], KEEP_IN);
                    }
                    for &at in &route.checkpoints {
                        place(format!("a checkpoint of {}", route.name), vec![at], KEEP_IN);
                    }
                    if events::resolve_route(&roads, route).is_ok() {
                        let mut line = route.line.clone();
                        if route.looped
                            && let Some(&first) = line.first()
                        {
                            line.push(first);
                        }
                        place(format!("the route {}", route.name), line, KEEP_IN);
                    }
                }
            }
        }
        Err(e) => warn!("Chunks: the events' list: {e}"),
    }
    place("the spawn point".into(), vec![spawn.at], KEEP_IN);
    // Joining cars are put in the lanes within `SPOT_RANGE` of the road by the spawn.
    let start = (terrain.road_spawns(spawn, 1, 0.0).first()).map_or(spawn.at, |s| s.0);
    place(
        "the join spots by the spawn".into(),
        vec![start],
        crate::net::spots::SPOT_RANGE + KEEP_IN,
    );
    places
}

#[cfg(test)]
mod tests {
    use super::super::selection::Chunks;
    use super::*;

    /// Gerach's shops, events, routes and spawn hold their chunks (and those round them
    /// within `KEEP_IN`); the forest in the far north holds nothing; taking a rectangle
    /// away keeps what's held and says why.
    #[test]
    fn placed_things_hold_their_chunks() {
        let terrain = Terrain::baked();
        let grid = Grid::of(&terrain);
        let places = places(
            &terrain,
            crate::shops::LIST,
            events::LIST,
            &Spawn::for_map(&terrain),
        );
        let protected = Protected::new(&grid, &places);
        let at = |x: f32, z: f32| grid.chunk_at(Vec2::new(x, z));
        assert_eq!(
            protected.why(at(-2603.0, -1736.0)),
            Some("the shop Tankstelle Gerach")
        );
        // Within `KEEP_IN` of it, still held; farther, not.
        assert!(protected.why(at(-2603.0 + 100.0, -1736.0)).is_some());
        assert!(protected.why(at(-87.0, 2286.0)).is_some(), "the car hunt");
        // A checkpoint of the hillclimb, and its route between checkpoints.
        assert!(protected.why(at(-2941.2, -2718.0)).is_some());
        assert!(
            protected
                .why(at(-2979.8, -2600.0))
                .is_some_and(|w| w.contains("Hillclimb"))
        );
        assert!(protected.why(at(-2984.5, -2007.2)).is_some(), "the spawn");
        assert_eq!(protected.why(IVec2::new(50, 0)), None);

        let mut chunks = Chunks::baked(&terrain);
        let shop = at(-2603.0, -1736.0);
        let err = chunks.toggle(shop, &protected).unwrap_err();
        assert!(err.contains("Tankstelle Gerach"), "{err}");
        assert!(chunks.has(shop) && !chunks.can_undo());
        let (gone, kept) = chunks.take_away(shop - 3, shop + 3, &protected);
        assert!(kept.is_some() && chunks.has(shop));
        assert!(gone < 49);
        let (gone, kept) = chunks.take_away(IVec2::new(40, 0), IVec2::new(42, 1), &protected);
        assert_eq!((gone, kept), (6, None));
    }
}
