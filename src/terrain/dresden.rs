//! Dresden (`assets/dresden.terrain`, read from disk: it isn't built in), checked as a
//! server running it (`server --map`) needs it. The other tests stay on Gerach.

use std::collections::HashMap;
use std::sync::LazyLock;

use bevy::prelude::*;

use super::{RoadKind, Spawn, Terrain};

static DRESDEN: LazyLock<Terrain> = LazyLock::new(|| {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dresden.terrain");
    Terrain::read(&path).expect("assets/dresden.terrain")
});

#[test]
fn dresden_is_framed_in_zone_33_and_bakes_as_it_was() {
    let frame = DRESDEN.frame.expect("a frame");
    assert_eq!(frame.zone, 33);
    assert_eq!(frame.center, (51.0493, 13.742));
    assert_eq!(DRESDEN.bake_size(), "5760x4512");
    assert_eq!(DRESDEN.about(), super::ABOUT_DRESDEN);
}

/// Without `--spawn`, players start on the paved road nearest the map's centre.
#[test]
fn dresden_starts_near_its_centre() {
    let spawn = Spawn::for_map(&DRESDEN);
    assert_eq!(spawn.at, Vec2::ZERO);
    let (at, _) = DRESDEN.road_spawns(&spawn, 1, 0.0)[0];
    println!("starts at {at}");
    assert!(at.length() < 300.0, "starts at {at}");
}

/// Roads meet where they share a point: the drivable roads that hang together with the
/// biggest network hold nearly all the length (cut-off bits at the rim, car parks and
/// tracks mapped apart are the rest).
#[test]
fn dresden_roads_are_mostly_connected() {
    let roads: Vec<_> = DRESDEN
        .roads
        .iter()
        .filter(|r| r.kind != RoadKind::Water)
        .collect();
    let mut parent: Vec<usize> = (0..roads.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut at: HashMap<(i32, i32), usize> = HashMap::new();
    for (r, road) in roads.iter().enumerate() {
        for p in &road.points {
            let key = ((p.x * 100.0).round() as i32, (p.y * 100.0).round() as i32);
            let other = *at.entry(key).or_insert(r);
            let (a, b) = (root(&mut parent, r), root(&mut parent, other));
            parent[a] = b;
        }
    }
    let mut length: HashMap<usize, f32> = HashMap::new();
    let mut total = 0.0;
    for (r, road) in roads.iter().enumerate() {
        let metres = *road.along.last().unwrap();
        *length.entry(root(&mut parent, r)).or_default() += metres;
        total += metres;
    }
    let biggest = length.values().copied().fold(0.0, f32::max);
    println!(
        "{} roads, {:.0} km, {} networks, the biggest {:.1} %",
        roads.len(),
        total / 1000.0,
        length.len(),
        biggest / total * 100.0
    );
    assert!(
        biggest > 0.9 * total,
        "the biggest network is {biggest} of {total} m"
    );
}
