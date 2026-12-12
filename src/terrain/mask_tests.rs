//! Maps of chunks chosen (not a whole rectangle): the format, `has`, the edge distance,
//! and the edge's barricades, rescue line, skirt and traffic's end on such a map.

use super::*;
use crate::traffic::network::Network;

/// A file of a map of 5 × 2 chunks (32 cells of 4 m), its grid's origin at (−384, −128)
/// and the rectangle from its chunk (1, 0): two groups of chunks, the first (the left
/// 2 × 2) flat at 5 m, the second (right column and the chunk left of its top) at 9 m;
/// the middle column and the rest out. `lake` adds a lake in chunk `lake`.
fn two_groups(lake: Option<u32>) -> Vec<u8> {
    let (chunks_x, chunks_z, n) = (5u32, 2u32, 32u32);
    let group = |c: u32| match (c % chunks_x, c / chunks_x) {
        (0 | 1, _) => Some(500u16),
        (4, _) | (3, 0) => Some(900),
        _ => None,
    };
    let mut out = Vec::new();
    out.extend_from_slice(b"CSTR");
    out.extend_from_slice(&39u32.to_le_bytes());
    out.extend_from_slice(&4f32.to_le_bytes());
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&0f32.to_le_bytes());
    out.extend_from_slice(&50.0f64.to_le_bytes());
    out.extend_from_slice(&10.8f64.to_le_bytes());
    out.push(32);
    for v in [-96i32, -32, 1, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&chunks_x.to_le_bytes());
    out.extend_from_slice(&chunks_z.to_le_bytes());
    let mut mask = vec![0u8; (chunks_x * chunks_z).div_ceil(8) as usize];
    for c in 0..chunks_x * chunks_z {
        if group(c).is_some() {
            mask[c as usize / 8] |= 1 << (c % 8);
        }
    }
    out.extend_from_slice(&mask);
    for c in 0..chunks_x * chunks_z {
        if let Some(cm) = group(c) {
            // One step across: 2 × 2 heights predicted from the one before (the first
            // its height, the rest nought), low bytes then high bytes; one class.
            out.push(n as u8);
            let [low, high] = cm.to_le_bytes();
            out.extend_from_slice(&[low, 0, 0, 0, high, 0, 0, 0]);
            out.push(PAVED);
        }
    }
    // No roads, features, junction lines, zebras, buildings, fences, corners or plants.
    out.extend_from_slice(&[0; 32]);
    match lake {
        None => out.extend_from_slice(&0u32.to_le_bytes()),
        Some(c) => {
            out.extend_from_slice(&1u32.to_le_bytes());
            out.extend_from_slice(&c.to_le_bytes());
            out.extend(std::iter::repeat_n(0u8, 3 * (n as usize + 1).pow(2)));
        }
    }
    // No parking lots, railway lines, drives, gates, things in gardens or lanterns.
    out.extend_from_slice(&[0; 24]);
    miniz_oxide::deflate::compress_to_vec_zlib(&out, 6)
}

/// A map of two separate groups of chunks reads as written: its rectangle and grid, which
/// chunks are on it, their heights; past the edge the ground goes on as the nearest
/// chunk's; a chunk that's out stores nothing and can't hold a lake.
#[test]
fn a_map_of_two_groups_of_chunks_reads_as_written() {
    let terrain = Terrain::parse(&two_groups(None)).unwrap();
    assert_eq!(
        terrain.bounds(),
        (Vec2::new(-256.0, -128.0), Vec2::new(384.0, 128.0))
    );
    assert_eq!(terrain.grid_origin(), Vec2::new(-384.0, -128.0));
    assert_eq!(terrain.grid_chunks(), (IVec2::new(1, 0), IVec2::new(5, 1)));
    assert_eq!(terrain.chunk_count(), 10);
    let on: Vec<usize> = (0..10).filter(|&c| terrain.has_chunk(c)).collect();
    assert_eq!(on, vec![0, 1, 3, 4, 5, 6, 9]);
    // Each chunk's middle: on the map or not, and its height.
    for c in 0..10 {
        let (lo, hi) = terrain.chunk_bounds(c);
        let p = (lo + hi) / 2.0;
        assert_eq!(terrain.has(p.x, p.y), terrain.has_chunk(c), "chunk {c}");
        assert_eq!(terrain.chunk_at(p), c);
        let height = terrain.land(p.x, p.y).0;
        let want = match c % 5 {
            0 | 1 => 5.0,
            2 if c == 2 => 5.0,
            3 | 4 => 9.0,
            _ => height,
        };
        assert!((height - want).abs() < 1e-4, "chunk {c}: {height}");
    }
    // The middle column is out (its ground the nearest chunk's), off the rectangle too.
    assert!(!terrain.has(64.0, 0.0) && !terrain.has(-300.0, 0.0) && !terrain.has(0.0, 200.0));
    assert!((terrain.land(-300.0, 0.0).0 - 5.0).abs() < 1e-4);
    assert_eq!(terrain.edge_distance(Vec2::new(64.0, 0.0)), 0.0);
    // 10 m inside the first group's right side, by the middle column.
    assert!((terrain.edge_distance(Vec2::new(-10.0, 64.0)) - 10.0).abs() < 1e-4);
    // Chunks out take no bytes but their bit.
    let whole = miniz_oxide::inflate::decompress_to_vec_zlib(&two_groups(None)).unwrap();
    assert_eq!(whole.len(), 37 + 24 + 2 + 7 * 10 + 60);
    // A lake in a chunk out (or a coarse one) is an error.
    assert_eq!(
        Terrain::parse(&two_groups(Some(2))).err().as_deref(),
        Some("a lake in chunk 2")
    );
    assert!(Terrain::parse(&two_groups(Some(1))).is_err());
}

/// Gerach's first rectangle (chunks (0, 0) to (99, 87) of its grid) without its
/// north-east quarter (an L) and with a hole of one chunk in the south-west: the
/// chunk-grid coordinates of the hole, and where grid chunk (0, 0) is in the map's
/// rectangle (for chunk indices).
fn l_with_a_hole() -> (Terrain, IVec2, IVec2) {
    let hole = IVec2::new(20, 20);
    let baked = Terrain::baked();
    let first = baked.grid_chunks().0;
    let terrain = baked.masked(|c| {
        let g = c + first;
        let old = g.cmpge(IVec2::ZERO).all() && g.cmple(IVec2::new(99, 87)).all();
        old && !(g.x >= 50 && g.y < 44) && g != hole
    });
    (terrain, hole, -first)
}

/// The old rectangle's corners (m).
fn old_rectangle(terrain: &Terrain) -> (Vec2, Vec2) {
    let lo = terrain.grid_origin();
    (lo, lo + Vec2::new(100.0, 88.0) * terrain.chunk_side())
}

/// On the L-shaped map with a hole, `has` is false in the chunks taken away; the distance
/// to the edge is to the nearest chunk out, round the L's inner corner and the hole too.
#[test]
fn the_edge_distance_follows_an_l_and_a_hole() {
    let (terrain, hole, _) = l_with_a_hole();
    let (lo, hi) = old_rectangle(&terrain);
    let side = terrain.chunk_side();
    let at = |x: f32, z: f32| lo + Vec2::new(x, z) * side;
    assert!(terrain.has(lo.x + 10.0, lo.y + 10.0));
    assert!(
        !terrain.has(hi.x - 10.0, lo.y + 10.0),
        "the quarter taken away"
    );
    assert!(!terrain.has(at(20.5, 20.5).x, at(20.5, 20.5).y), "the hole");
    // The inner corner at chunk (50, 44): inside the L, 30 m in each way, diagonally.
    let p = at(50.0, 44.0) + Vec2::new(-30.0, 30.0);
    assert!((terrain.edge_distance(p) - 30.0 * 2f32.sqrt()).abs() < 1e-3);
    // Below the quarter taken away, 40 m from it; beside it, 25 m.
    assert!((terrain.edge_distance(at(70.0, 44.0) + Vec2::new(0.0, 40.0)) - 40.0).abs() < 1e-3);
    assert!((terrain.edge_distance(at(50.0, 20.0) - Vec2::new(25.0, 0.0)) - 25.0).abs() < 1e-3);
    // Round the hole: 50 m off its side, 12 m off its corner diagonally.
    let (h_lo, h_hi) = (
        at(hole.x as f32, hole.y as f32),
        at(hole.x as f32 + 1.0, hole.y as f32 + 1.0),
    );
    let off_side = Vec2::new(h_hi.x + 50.0, (h_lo.y + h_hi.y) / 2.0);
    assert!((terrain.edge_distance(off_side) - 50.0).abs() < 1e-3);
    let off_corner = h_hi + Vec2::splat(12.0);
    assert!((terrain.edge_distance(off_corner) - 12.0 * 2f32.sqrt()).abs() < 1e-3);
    // Far from every edge: the most it says.
    assert_eq!(
        terrain.edge_distance(at(30.0, 60.0)),
        grid::LOOK as f32 * side
    );
    // The rescue line and where cars are set down follow it.
    assert!(!terrain.inside(off_side.x - 40.0, off_side.y));
    assert!(terrain.inside(off_side.x, off_side.y));
    assert!(!terrain.set_down_inside(off_side));
}

/// On the L with a hole the barricades stand on the line 100 m in from the outline
/// (across every road for cars but tracks that crosses it, facing out), the ground ends
/// in its face of earth along every outer chunk side (the hole's facing into it), and the
/// traffic network ends short of the barricades.
#[test]
fn a_masked_maps_edge_has_barricades_a_skirt_and_traffics_end() {
    let (terrain, hole, at_grid) = l_with_a_hole();
    let barricades = terrain.edge_barricades();
    for b in &barricades {
        let off = terrain.edge_distance(b.at) - EDGE_BARRICADES;
        assert!(off.abs() < 0.01, "{b:?} is {off} m off the line");
        assert!(
            !terrain.within(b.at + b.out, EDGE_BARRICADES),
            "{b:?} faces in"
        );
    }
    let whole = Terrain::baked().edge_barricades().len();
    println!("{} barricades on the L (Gerach: {whole})", barricades.len());
    // The new edge along the quarter taken away crosses roads the rectangle's didn't.
    let side = terrain.chunk_side();
    let (lo, _) = old_rectangle(&terrain);
    let corner = lo + Vec2::new(50.0, 44.0) * side;
    let new_edge = (barricades.iter())
        .filter(|b| b.at.x > corner.x - 101.0 && b.at.y < corner.y + 101.0)
        .count();
    assert!(new_edge >= 5, "{new_edge} barricades along the new edge");
    for road in (terrain.roads.iter()).filter(|r| r.for_cars() && r.class != RoadClass::Track) {
        let crossings = (road.points.windows(2))
            .filter(|w| {
                terrain.within(w[0], EDGE_BARRICADES) != terrain.within(w[1], EDGE_BARRICADES)
            })
            .count();
        let closed = (barricades.iter())
            .filter(|b| road.points.iter().any(|p| p.distance(b.at) < 1.5))
            .count();
        assert!(
            closed >= crossings,
            "a road at {} isn't closed",
            road.points[0]
        );
    }
    // The skirt: on the hole's sides, facing into it, and along the L's inner sides; none
    // inside or on chunks that are out.
    let index = |c: IVec2| {
        let c = c + at_grid;
        c.y as usize * terrain.chunks_x() + c.x as usize
    };
    let mut mesh = FlatMesh::default();
    terrain.edge_skirt(index(hole + IVec2::X), &mut mesh);
    assert!(mesh.triangles() > 0);
    let normals = mesh.positions.chunks(3).map(|t| {
        let [a, b, c] = [0, 1, 2].map(|k| Vec3::from_array(t[k]));
        (b - a).cross(c - a).normalize()
    });
    for normal in normals {
        assert!(
            normal.dot(Vec3::NEG_X) > 0.99,
            "the hole's face points {normal}"
        );
    }
    for (c, faces) in [
        (IVec2::new(49, 10), true),
        (IVec2::new(70, 44), true),
        (IVec2::new(30, 60), false),
        (IVec2::new(70, 10), false),
        (hole, false),
    ] {
        let mut mesh = FlatMesh::default();
        terrain.edge_skirt(index(c), &mut mesh);
        assert_eq!(mesh.triangles() > 0, faces, "chunk {c}");
    }
    let mut ground = FlatMesh::default();
    terrain.ground_mesh(index(hole), false, &mut ground);
    assert!(ground.is_empty(), "a chunk out has no ground");
    // Traffic: every lane well inside the barricades.
    let network = Network::new(&terrain);
    for edge in &network.edges {
        for lane in (edge.lanes.iter()).chain(edge.turns.iter().flatten().flatten()) {
            for &p in &lane.points {
                assert!(terrain.within(p, EDGE_BARRICADES + 14.0), "a lane at {p}");
            }
        }
    }
}

/// What a map's terrain holds in memory, roughly (bytes): the chunks' heights, classes
/// and splits, the road grid (its index and entries), the per-chunk tables; and what the
/// same took when the heights were one grid over the rectangle (and the road grid's
/// index too).
fn memory(terrain: &Terrain) -> [usize; 4] {
    let heights: usize = terrain.chunks.iter().map(|c| c.heights.len() * 4).sum();
    let rest: usize = (terrain.chunks.iter())
        .map(|c| c.classes.len() + c.splits.len() * 8 + 80)
        .sum();
    let grid = &terrain.road_grid;
    let index = grid.starts.len() * 4 + grid.blocks.len() * 4;
    let entries = grid.entries.len() * 8;
    let tables = terrain.layout.edge.len() * (1 + 4) + terrain.lakes.len() * 8;
    let now = heights + rest + index + entries + tables;
    let (cx, cz) = (terrain.cells_x, terrain.cells_z);
    let classes: usize = terrain.chunks.iter().map(|c| c.classes.len() + 32).sum();
    let before = (cx + 1) * (cz + 1) * 4 + cx * cz / 8 + classes + (cx / 2 * cz / 2) * 4 + entries;
    [now, heights, entries, before]
}

/// Prints what Gerach's terrain takes in memory, whole and with a fifth of its chunks
/// (the north) taken away, and how long reading the file takes.
#[test]
#[ignore]
fn terrain_memory() {
    let file = BAKED;
    let start = std::time::Instant::now();
    let terrain = Terrain::parse(file).unwrap();
    let read = start.elapsed();
    let rows = terrain.chunks_z();
    let masked = terrain.masked(|c| (c.y as usize) >= rows / 5);
    let on = |t: &Terrain| (0..t.chunk_count()).filter(|&c| t.has_chunk(c)).count();
    let mb = |b: usize| b as f64 / 1e6;
    for (name, t) in [("Gerach", &terrain), ("Gerach, north fifth away", &masked)] {
        let [now, heights, entries, before] = memory(t);
        println!(
            "{name}: {} chunks, {:.1} MB (heights {:.1}, road grid entries {:.1}); \
             as one grid over the rectangle {:.1} MB",
            on(t),
            mb(now),
            mb(heights),
            mb(entries),
            mb(before)
        );
    }
    println!("read in {:.2} s", read.as_secs_f64());
}
