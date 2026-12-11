//! The railway: rails and the lines trains run on.
//!
//! - **Rails** are `railway=rail` ways (not in tunnels): roads of their own kind
//!   (`RoadKind::Ballast`, the track bed, `BED` wide), paths to everything that looks for
//!   a road for cars (the game's `Road::for_cars`), so the profile, the cut and fill, the
//!   ground's cut and bridges are the roads'. A road outranks a path it overlaps, so at a
//!   level crossing the road is drawn and driven over the bed (no barriers: the user's
//!   decision); the game lays the sleepers and rails on the bed, flush in the road.
//!   Unlike paths' bridges, a rail's bridge is always a bridge.
//! - **Lines**: each `type=route` + `route=train` relation in the map file whose tracks
//!   are on the map: its member ways (role empty) chained in order through the nodes
//!   they share, the longest run of them that hangs together, with its stops (member
//!   nodes whose role starts with `stop`) as distances along it. The game runs a train on
//!   each (`src/rail/`).
//! - `bake route` adds a route relation, its tracks on the map's chunks and their nodes
//!   to the map file from OpenStreetMap (`route`).

use std::collections::{BTreeMap, HashMap};

use crate::Error;
use crate::osm::{Osm, Tags};
use crate::roads::Road;

/// The track bed's width (m): a single track's ballast.
pub const BED: f64 = 4.4;

/// Whether a way is a rail the bake lays (a track on the ground or a bridge).
pub fn is_rail(tags: &Tags) -> bool {
    tags.get("railway").is_some_and(|r| r == "rail")
}

/// A line a train runs on: its points (x, z) with the bed's height under each (m, as the
/// roads' heights), and its stops as distances along it.
pub struct Line {
    pub points: Vec<(f64, f64, f64)>,
    pub stops: Vec<f64>,
}

/// The lines of the map file's train routes (see the header), from the rail roads as
/// they lie now (`road_ways`: each road's way).
pub fn lines(osm: &Osm, roads: &[Road], road_ways: &[i64]) -> Vec<Line> {
    let mut lines = Vec::new();
    for relation in osm.relations.values().filter(|r| !r.meta.deleted()) {
        let tags = &relation.meta.tags;
        let tag = |k: &str| tags.get(k).map(String::as_str);
        if tag("type") != Some("route") || tag("route") != Some("train") {
            continue;
        }
        // The rail roads of the member ways, in the relation's order (a way clipped at
        // the map's edge is several).
        let pieces: Vec<usize> = (relation.members.iter())
            .filter(|m| m.kind == "way" && m.role.is_empty())
            .flat_map(|m| {
                (0..roads.len()).filter(move |&r| {
                    road_ways[r] == m.id && roads[r].kind == crate::roads::RoadKind::Ballast
                })
            })
            .collect();
        let stops: Vec<i64> = (relation.members.iter())
            .filter(|m| m.kind == "node" && m.role.starts_with("stop"))
            .map(|m| m.id)
            .collect();
        if let Some(line) = chain(roads, &pieces, &stops) {
            lines.push(line);
        }
    }
    lines
}

/// The longest run of `pieces` (roads, in order) where each meets the next end to end at
/// a node, as one line with the `stops` (node ids) on it.
fn chain(roads: &[Road], pieces: &[usize], stops: &[i64]) -> Option<Line> {
    // Runs of (road, reversed): each piece's end meets the next one's start.
    let at = |r: usize, reversed: bool, end: bool| {
        let nodes = &roads[r].nodes;
        if end != reversed {
            nodes[nodes.len() - 1]
        } else {
            nodes[0]
        }
    };
    let mut runs: Vec<Vec<(usize, bool)>> = Vec::new();
    let mut run: Vec<(usize, bool)> = Vec::new();
    for &r in pieces {
        let meets = |node: Option<i64>| {
            [false, true]
                .into_iter()
                .find(|&reversed| node.is_some() && at(r, reversed, false) == node)
        };
        let Some(&(before, reversed)) = run.last() else {
            run.push((r, false));
            continue;
        };
        if let Some(way) = meets(at(before, reversed, true)) {
            run.push((r, way));
        } else if let (1, Some(way)) = (run.len(), meets(at(before, reversed, false))) {
            // The first piece was the other way round.
            run[0].1 = !reversed;
            run.push((r, way));
        } else {
            runs.push(std::mem::replace(&mut run, vec![(r, false)]));
        }
    }
    runs.push(run);
    let length = |run: &Vec<(usize, bool)>| -> f64 {
        (run.iter().flat_map(|&(r, _)| roads[r].points.windows(2)))
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum()
    };
    let best = runs
        .into_iter()
        .filter(|run| !run.is_empty())
        .max_by(|a, b| length(a).total_cmp(&length(b)))?;
    let mut points: Vec<(f64, f64, f64)> = Vec::new();
    let mut nodes: Vec<Option<i64>> = Vec::new();
    for (r, reversed) in best {
        let road = &roads[r];
        let mut order: Vec<usize> = (0..road.points.len()).collect();
        if reversed {
            order.reverse();
        }
        for i in order {
            let (x, z) = road.points[i];
            let p = (x, z, road.heights.get(i).copied().unwrap_or(0.0));
            // The joint is both pieces' point: once.
            if points
                .last()
                .is_some_and(|q| (q.0 - x).hypot(q.1 - z) < 0.01)
            {
                continue;
            }
            points.push(p);
            nodes.push(road.nodes[i]);
        }
    }
    if points.len() < 2 {
        return None;
    }
    let mut along = vec![0.0];
    for w in points.windows(2) {
        along.push(along[along.len() - 1] + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
    }
    let mut at: Vec<f64> = (stops.iter())
        .filter_map(|s| nodes.iter().position(|n| *n == Some(*s)).map(|i| along[i]))
        .collect();
    at.sort_by(f64::total_cmp);
    at.dedup();
    Some(Line { points, stops: at })
}

/// Adds the train route relation `id` to the map file `map`, with its tracks (member
/// ways tagged `railway=rail`) of which a node is on the map (`on_map`) and their nodes,
/// from OpenStreetMap (Overpass, cached). Elements already in the file stay as they are;
/// the relation keeps all its members (those not in the file are left out of the bake).
pub fn route(map: &str, id: i64, on_map: impl Fn(f64, f64) -> bool) -> Result<(), Error> {
    let mut osm = Osm::parse(&std::fs::read_to_string(map)?)?;
    let query = format!(
        "[out:xml][timeout:300];relation({id})->.r;.r out body;\
         way(r.r)[\"railway\"=\"rail\"]->.w;.w out body;node(w.w);out body;"
    );
    let hash = query.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    let xml = crate::cached(&format!("route_{id}_{hash:016x}.xml"), || {
        crate::overpass(&query, &format!("route {id}"))
    })?;
    let mut fresh = Osm::parse(&String::from_utf8(xml)?)?;
    fresh.strip_tags();
    let Some(relation) = fresh.relations.remove(&id) else {
        return Err(format!("no relation {id}").into());
    };
    let wanted: BTreeMap<i64, _> = (fresh.ways.iter())
        .filter(|(_, w)| is_rail(&w.meta.tags))
        .filter(|(_, w)| {
            (w.refs.iter())
                .filter_map(|r| fresh.nodes.get(r))
                .any(|n| on_map(n.lat, n.lon))
        })
        .map(|(&id, w)| (id, w.clone()))
        .collect();
    let mut add = Osm::default();
    let nodes: HashMap<i64, _> = fresh.nodes.into_iter().collect();
    for way in wanted.values() {
        for r in &way.refs {
            if let Some(node) = nodes.get(r) {
                add.nodes.insert(*r, node.clone());
            }
        }
    }
    let ways = wanted.len();
    add.ways = wanted;
    add.relations.insert(id, relation);
    let added = osm.merge(add);
    std::fs::write(map, osm.write())?;
    eprintln!("{map}: route {id}: {ways} tracks on the map, added {added} elements");
    Ok(())
}
