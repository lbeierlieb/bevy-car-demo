//! The ground's tests: the surfaces of roads and land, the roads' potholes and bumps, the
//! physics on the triangles that are drawn (full detail and coarse), and the measurement
//! of the land's creases.

use super::*;
use crate::maths;

#[test]
fn roads_have_their_surface_and_the_land_its_own() {
    let terrain = Terrain::baked();
    // At each road's middle, the road's own surface, but for a few crossings.
    let (mut seen, mut own, mut count) = (Vec::new(), 0, 0);
    for road in terrain.roads.iter().filter(|r| r.kind != RoadKind::Water) {
        let p = road.points[road.points.len() / 2];
        own += (terrain.surface(p.x, p.y) == road.kind.surface()) as usize;
        count += 1;
        if !seen.contains(&road.kind) {
            seen.push(road.kind);
        }
    }
    assert!(own as f32 > 0.97 * count as f32, "{own} of {count}");
    // Asphalt, gravel, dirt, cobbles, the sidewalks' slabs and cycle tracks, and the
    // railway's bed.
    assert_eq!(seen.len(), 7, "{seen:?}");
    // Away from the roads, the land use decides.
    let forest = (0..10_000)
        .map(|i| {
            Vec2::new(
                (i % 100) as f32 * 80.0 - 4000.0,
                (i / 100) as f32 * 80.0 - 4000.0,
            )
        })
        .find(|&p| {
            terrain.land_class(p.x, p.y) == format::class::FOREST
                && terrain.road_grid.near(p).next().is_none()
        })
        .unwrap();
    assert_eq!(terrain.surface(forest.x, forest.y), Surface::Forest);
}

#[test]
fn potholes_and_bumps_are_in_the_road() {
    let mut terrain = Terrain::baked();
    // The middle of a long asphalt road, away from others.
    let (r, i) = terrain
        .roads
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind == RoadKind::Asphalt && !r.bridge && r.points.len() > 100)
        .find_map(|(r, road)| {
            let i = road.points.len() / 2;
            let p = road.points[i];
            (terrain.road_grid.near(p).all(|(o, _)| o as usize == r)).then_some((r, i))
        })
        .unwrap();
    let (p, along) = (terrain.roads[r].points[i], terrain.roads[r].along[i]);
    let before = terrain.sample(p.x, p.y).0;
    let feature = |kind, along, size, height| Feature {
        kind,
        along,
        right: 0.0,
        size,
        height,
    };
    terrain.roads[r].features = vec![
        feature(crate::relief::FeatureKind::Pothole, along, 0.8, -0.06),
        feature(crate::relief::FeatureKind::Bump, along + 5.0, 0.6, 0.08),
    ];
    let dip = terrain.sample(p.x, p.y).0 - before;
    assert!((dip + 0.06).abs() < 0.002, "pothole {dip} m deep");
    // The bump goes right across, also near the edge.
    let ahead = (terrain.roads[r].points[i + 5] - p).normalize();
    let q = p + ahead * 5.0 + ahead.perp() * (terrain.roads[r].width / 2.0 - 0.3);
    let without = {
        let saved = std::mem::take(&mut terrain.roads[r].features);
        let h = terrain.sample(q.x, q.y).0;
        terrain.roads[r].features = saved;
        h
    };
    let rise = terrain.sample(q.x, q.y).0 - without;
    assert!(rise > 0.05, "bump {rise} m high");
}

#[test]
fn physics_matches_full_detail_render_triangles() {
    let terrain = Terrain::baked();
    let full: Vec<usize> = (0..terrain.chunk_count())
        .filter(|&c| terrain.has_chunk(c) && terrain.chunk_step(c) == 1)
        .step_by(97)
        .collect();
    assert!(full.len() > 10);
    let (mut b_to_c, mut triangles) = (0, 0);
    for index in full {
        let mut mesh = FlatMesh::default();
        terrain.ground_mesh(index, false, &mut mesh);
        for tri in mesh.positions.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from_array(tri[k]));
            let p = (a + b * 2.0 + c * 3.0) / 6.0;
            let normal = (b - a).cross(c - a);
            let plane_y = a.y - (normal.x * (p.x - a.x) + normal.z * (p.z - a.z)) / normal.y;
            let (y, up) = terrain.land(p.x, p.z);
            // (f32 at 5 km off the middle, on slopes up to 45°: a few mm.)
            assert!((y - plane_y).abs() < 5e-3, "{p}: {y} drawn at {plane_y}");
            assert!(up.dot(normal.normalize()) > 0.9999, "{p}");
            assert!((terrain.drawn_land(p.x, p.z) - plane_y).abs() < 5e-3, "{p}");
            // A triangle with corners at both low x and high x, low z and high z
            // isn't the b–c split's.
            triangles += 1;
            let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
            let corner = |v: Vec3| v.x == lo.x && v.z == lo.z || v.x == hi.x && v.z == hi.z;
            if !(corner(a) && corner(b) || corner(b) && corner(c) || corner(c) && corner(a)) {
                b_to_c += 1;
            }
        }
    }
    // Both diagonals are used.
    assert!(
        b_to_c * 5 > triangles && b_to_c * 5 < triangles * 4,
        "{b_to_c} of {triangles}"
    );
}

/// `flat` at full detail with its heights `height(x, z)`.
fn full_detail(height: impl Fn(f32, f32) -> f32) -> Terrain {
    let mut terrain = Terrain::flat();
    let m = terrain.chunk_cells;
    for chunk in terrain.chunks_mut() {
        let chunk = std::sync::Arc::make_mut(chunk);
        chunk.step = 1;
        chunk.classes = vec![PAVED; m * m];
    }
    terrain.set_heights(height);
    terrain
}

/// A ridge or valley along either of the cells' diagonals lies along the triangles'
/// edges: its crest is at its height all along, not cut by triangles zigzagging across.
#[test]
fn a_ridge_along_either_diagonal_is_an_edge() {
    for along_ad in [true, false] {
        for sign in [1.0, -1.0] {
            let across = |x: f32, z: f32| if along_ad { x - z } else { x + z };
            let terrain = full_detail(|x, z| 50.0 - sign * 0.4 * across(x, z).abs());
            for k in 0..300 {
                let t = k as f32 * 1.37 - 205.0;
                let p = if along_ad {
                    Vec2::new(t, t)
                } else {
                    Vec2::new(t, -t)
                };
                let (y, _) = terrain.land(p.x, p.y);
                assert!(
                    (y - 50.0).abs() < 1e-3,
                    "a–d {along_ad}, {sign}: {y} at {p}"
                );
                assert!((terrain.drawn_land(p.x, p.y) - 50.0).abs() < 1e-3);
            }
        }
    }
}

#[test]
fn physics_matches_coarse_render_triangles() {
    let terrain = Terrain::baked();
    let per_side = terrain.chunks_x();
    let mut coarse_chunks = 0;
    for chunk in terrain.chunks.iter().filter(|c| c.step > 1) {
        let index = chunk.index;
        coarse_chunks += 1;
        let s = chunk.step;
        let (ix, iz) = (
            (index % per_side) * terrain.chunk_cells,
            (index / per_side) * terrain.chunk_cells,
        );
        let (a, b) = (terrain.vertex(ix, iz), terrain.vertex(ix + s, iz));
        let (c, d) = (terrain.vertex(ix, iz + s), terrain.vertex(ix + s, iz + s));
        // Points inside each rendered coarse triangle lie on its plane.
        for tri in [[a, d, b], [a, c, d]] {
            let p = (tri[0] + tri[1] * 2.0 + tri[2] * 3.0) / 6.0;
            let normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
            let plane_y =
                tri[0].y - (normal.x * (p.x - tri[0].x) + normal.z * (p.z - tri[0].z)) / normal.y;
            assert!((terrain.land(p.x, p.z).0 - plane_y).abs() < 1e-3);
        }
    }
    assert!(coarse_chunks > 0);
}

/// The land's creases and breakovers (about 20 s): per kind of land, the creases (the
/// angle between the normals of the triangles either side of an edge) over 5°, 10°,
/// 15° and 20° per km², and near roads the breakover over a wheelbase (2.5 m: the
/// change in slope between its 1.25 m halves) along the grid (0°, 90°) and across it
/// (45° along the cells' a–d diagonals, 135° across them). Ground within 1.5 m of a
/// road's edge (the road's own surface, its cut edge) isn't counted.
#[test]
#[ignore]
fn land_creases() {
    let terrain = Terrain::baked();
    let (nx, nz, cell) = (terrain.cells_x, terrain.cells_z, terrain.cell);
    let half = -terrain.bounds().0;
    // Per cell: how far its middle is from the nearest road for cars' edge (up to
    // `NEAR` + 1) and from any road's on the ground (up to `CLEAR` + 1).
    const NEAR: f32 = 20.0;
    const CLEAR: f32 = 1.5;
    let mut to_car = vec![f32::INFINITY; nx * nz];
    let mut to_any = vec![f32::INFINITY; nx * nz];
    for road in terrain
        .roads
        .iter()
        .filter(|r| !r.bridge && r.kind != RoadKind::Water)
    {
        let reach = road.widest() / 2.0 + if road.for_cars() { NEAR } else { CLEAR } + 1.0;
        for (i, pair) in road.points.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let (lo, hi) = (a.min(b) - reach, a.max(b) + reach);
            let index =
                |v: f32, h: f32, n: usize| ((v + h) / cell).clamp(0.0, n as f32 - 1.0) as usize;
            let length = a.distance(b).max(1e-6);
            for iz in index(lo.y, half.y, nz)..=index(hi.y, half.y, nz) {
                for ix in index(lo.x, half.x, nx)..=index(hi.x, half.x, nx) {
                    let p = (Vec2::new(ix as f32, iz as f32) + 0.5) * cell - half;
                    let t = ((p - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
                    let off =
                        a.lerp(b, t).distance(p) - road.width_at(road.along[i] + t * length) / 2.0;
                    let k = iz * nx + ix;
                    to_any[k] = to_any[k].min(off);
                    if road.for_cars() {
                        to_car[k] = to_car[k].min(off);
                    }
                }
            }
        }
    }
    let cell_of = |p: Vec2| {
        let g = (p + half) / cell;
        (g.x >= 0.0 && g.y >= 0.0 && g.x < nx as f32 && g.y < nz as f32)
            .then(|| g.y as usize * nx + g.x as usize)
    };
    // 0: full detail near roads for cars, 1: other full detail, 2: coarse; None: by a
    // road (not counted).
    let kind = |k: usize| {
        let (ix, iz) = (k % nx, k / nx);
        let chunk = (iz / terrain.chunk_cells) * terrain.chunks_x() + ix / terrain.chunk_cells;
        if to_any[k] < CLEAR {
            None
        } else if terrain.chunk_step(chunk) > 1 {
            Some(2)
        } else if to_car[k] < NEAR {
            Some(0)
        } else {
            Some(1)
        }
    };
    let kinds: Vec<Option<usize>> = (0..nx * nz).map(kind).collect();
    let normal = |p: Vec2| terrain.land(p.x, p.y).1;
    let angle = |a: Vec3, b: Vec3| maths::acos(a.dot(b).clamp(-1.0, 1.0)).to_degrees();
    const OVER: [f32; 4] = [5.0, 10.0, 15.0, 20.0];
    let mut creases = [[0u64; 4]; 3];
    let mut cells = [0u64; 3];
    let e = 0.01 * cell;
    for iz in 0..nz {
        for ix in 0..nx {
            let k = iz * nx + ix;
            let Some(kind) = kinds[k] else { continue };
            cells[kind] += 1;
            let o = Vec2::new(ix as f32, iz as f32) * cell - half;
            let at = |x: f32, z: f32| o + Vec2::new(x, z) * cell;
            // Its own diagonal (whichever it is), its low-z and low-x sides.
            let mut pairs = vec![(at(0.25, 0.5), at(0.75, 0.5))];
            if iz > 0 && kinds[k - nx].is_some() {
                pairs.push((at(0.5, 0.0) + Vec2::Y * e, at(0.5, 0.0) - Vec2::Y * e));
            }
            if ix > 0 && kinds[k - 1].is_some() {
                pairs.push((at(0.0, 0.5) + Vec2::X * e, at(0.0, 0.5) - Vec2::X * e));
            }
            for (p, q) in pairs {
                let a = angle(normal(p), normal(q));
                for (n, over) in OVER.iter().enumerate() {
                    if a > *over {
                        creases[kind][n] += 1;
                    }
                }
            }
        }
    }
    println!("creases per km² (cells within {CLEAR} m of a road's edge left out)");
    println!(
        "{:<30} {:>9} {:>8} {:>8} {:>8} {:>8}",
        "", "km²", ">5°", ">10°", ">15°", ">20°"
    );
    for (kind, name) in [
        "full detail, ≤ 20 m of a road",
        "full detail, farther",
        "coarse (8 m)",
    ]
    .iter()
    .enumerate()
    {
        let km2 = cells[kind] as f64 * maths::powi(cell as f64, 2) / 1e6;
        let per = creases[kind].map(|c| c as f64 / km2);
        println!(
            "{name:<30} {km2:>9.2} {:>8.0} {:>8.0} {:>8.0} {:>8.0}",
            per[0], per[1], per[2], per[3]
        );
    }
    // Breakovers near roads: four starts per cell, hashed within it, each way.
    let hash = |k: u64| {
        let mut h = k.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        h ^= h >> 29;
        h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        (
            (h >> 40) as f32 / (1u64 << 24) as f32,
            ((h >> 16) & 0xff_ffff) as f32 / (1u64 << 24) as f32,
        )
    };
    let ways = [0.0f32, 45.0, 90.0, 135.0];
    let mut histograms = vec![vec![0u64; 901]; ways.len()];
    for k in (0..nx * nz).filter(|&k| kinds[k] == Some(0)) {
        let o = Vec2::new((k % nx) as f32, (k / nx) as f32) * cell - half;
        for s in 0..4u64 {
            let (u, v) = hash(k as u64 * 4 + s);
            let p = o + Vec2::new(u, v) * cell;
            for (w, way) in ways.iter().enumerate() {
                let d = Vec2::from_angle(way.to_radians());
                let ps = [p, p + d * 1.25, p + d * 2.5];
                if ps
                    .iter()
                    .any(|&q| cell_of(q).is_none_or(|c| kinds[c] != Some(0)))
                {
                    continue;
                }
                let h = ps.map(|q| terrain.land(q.x, q.y).0);
                let slope = |a: f32, b: f32| maths::atan((b - a) / 1.25).to_degrees();
                let change = (slope(h[1], h[2]) - slope(h[0], h[1])).abs();
                histograms[w][((change * 10.0) as usize).min(900)] += 1;
            }
        }
    }
    println!("breakover over 2.5 m near roads (degrees; share of samples over 5°, 10°, 15°)");
    println!(
        "{:<6} {:>9} {:>6} {:>6} {:>7} {:>6} {:>8} {:>8} {:>8}",
        "way", "samples", "p99", "p99.9", "p99.99", "max", ">5°", ">10°", ">15°"
    );
    for (w, way) in ways.iter().enumerate() {
        let histogram = &histograms[w];
        let total: u64 = histogram.iter().sum();
        let quantile = |q: f64| {
            let mut seen = 0;
            for (bin, &n) in histogram.iter().enumerate() {
                seen += n;
                if seen as f64 >= q * total as f64 {
                    return bin as f32 / 10.0;
                }
            }
            90.0
        };
        let over = |deg: usize| histogram[deg * 10..].iter().sum::<u64>() as f64 / total as f64;
        let max = histogram.iter().rposition(|&n| n > 0).unwrap_or(0) as f32 / 10.0;
        println!(
            "{:<6} {total:>9} {:>6.1} {:>6.1} {:>7.1} {max:>6.1} {:>7.3}% {:>7.3}% {:>7.4}%",
            format!("{way}°"),
            quantile(0.99),
            quantile(0.999),
            quantile(0.9999),
            over(5) * 100.0,
            over(10) * 100.0,
            over(15) * 100.0,
        );
    }
}

/// Where a road or path passes under the motorway without a bridge mapped over it (OSM
/// maps such underpasses with only the lower way, in a tunnel: the bake makes the
/// carriageway a bridge there), both carriageways keep their own level: at any crossing of
/// a carriageway's centreline by another road's (mapped bridges either way too), within
/// 30 m of it neither dips below the vertical curve its heights 30–50 m before and after
/// make. (Laid as mapped, they dipped 0.4–0.9 m below it, 1.4–1.6 m below the chord.)
#[test]
fn the_motorway_keeps_its_level_over_what_passes_under() {
    let terrain = Terrain::baked();
    let roads = &terrain.roads;
    let bounds = |r: &Road| {
        let lo = r.points.iter().fold(Vec2::MAX, |a, &p| a.min(p));
        let hi = r.points.iter().fold(Vec2::MIN, |a, &p| a.max(p));
        (lo - Vec2::splat(1.0), hi + Vec2::splat(1.0))
    };
    let boxes: Vec<(Vec2, Vec2)> = roads.iter().map(bounds).collect();
    let carriageways: Vec<usize> = (0..roads.len()).filter(|&r| roads[r].shoulder).collect();
    // Where another road's centreline crosses a carriageway's, sharing no point with it:
    // the point and the carriageway's direction there.
    let mut crossings: Vec<(Vec2, Vec2)> = Vec::new();
    for &a in &carriageways {
        let (lo, hi) = boxes[a];
        for (b, other) in roads.iter().enumerate() {
            let (olo, ohi) = boxes[b];
            if other.shoulder
                || other.raised
                || other.kind == RoadKind::Water
                || olo.cmpgt(hi).any()
                || ohi.cmplt(lo).any()
                || roads[a].points.iter().any(|p| other.points.contains(p))
            {
                continue;
            }
            for s in roads[a].points.windows(2) {
                for t in other.points.windows(2) {
                    let (r, q) = (s[1] - s[0], t[1] - t[0]);
                    let d = r.perp_dot(q);
                    if d.abs() < 1e-9 {
                        continue;
                    }
                    let u = (t[0] - s[0]).perp_dot(q) / d;
                    let v = (t[0] - s[0]).perp_dot(r) / d;
                    if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                        crossings.push((s[0] + r * u, r.normalize()));
                    }
                }
            }
        }
    }
    // The underpass of the report (an unclassified road under both carriageways).
    let reported = Vec2::new(11023.0, -8900.0);
    assert!(
        (crossings.iter()).any(|(c, _)| c.distance(reported) < 40.0),
        "no crossing found near {reported}"
    );
    let mut worst = (0.0f32, Vec2::ZERO);
    for &(at, direction) in &crossings {
        // The carriageway's centreline points (any road of it) near the line through the
        // crossing, as (along, height).
        let mut samples: Vec<(f32, f32)> = Vec::new();
        for &r in &carriageways {
            let road = &roads[r];
            for (i, &p) in road.points.iter().enumerate() {
                let (along, off) = ((p - at).dot(direction), direction.perp_dot(p - at));
                let j = (i + 1).min(road.points.len() - 1);
                let heading = (road.points[j] - road.points[j.saturating_sub(1)]).normalize();
                if along.abs() <= 50.0 && off.abs() < 3.0 && heading.dot(direction).abs() > 0.9 {
                    samples.push((along, road.heights[i]));
                }
            }
        }
        // The vertical curve its heights 30–50 m before and after make (a parabola,
        // least squares), and how far below it the carriageway lies between.
        let outer = || samples.iter().filter(|s| s.0.abs() >= 30.0);
        if outer().filter(|s| s.0 < 0.0).count() < 10 || outer().filter(|s| s.0 > 0.0).count() < 10
        {
            continue;
        }
        let mut m = [[0.0f64; 4]; 3];
        for &(along, height) in outer() {
            let s = along as f64 / 50.0;
            let row = [1.0, s, s * s];
            for i in 0..3 {
                for j in 0..3 {
                    m[i][j] += row[i] * row[j];
                }
                m[i][3] += row[i] * height as f64;
            }
        }
        for i in 0..3 {
            for k in i + 1..3 {
                let f = m[k][i] / m[i][i];
                for j in i..4 {
                    m[k][j] -= f * m[i][j];
                }
            }
        }
        let mut c = [0.0f64; 3];
        for i in (0..3).rev() {
            c[i] = (m[i][3] - (i + 1..3).map(|j| m[i][j] * c[j]).sum::<f64>()) / m[i][i];
        }
        for &(along, height) in &samples {
            let s = along as f64 / 50.0;
            let dip = (c[0] + c[1] * s + c[2] * s * s) as f32 - height;
            if dip > worst.0 {
                worst = (dip, at);
            }
        }
    }
    println!(
        "{} crossings of the carriageways; the deepest dip {:.2} m at {}",
        crossings.len(),
        worst.0,
        worst.1
    );
    assert!(
        worst.0 < 0.3,
        "a carriageway dips {:.2} m at {}",
        worst.0,
        worst.1
    );
}

/// No fence, wall or hedge stands on a drive, a path to a door or a road for cars (but a
/// few of the map's own barriers, each a conflict in the map file to fix by hand), and
/// every drive leads from a road's edge (or a sidewalk's) to its house's plot.
#[test]
fn fences_keep_off_drives_and_roads() {
    let terrain = Terrain::baked();
    assert!(
        terrain.drives.len() > 2000,
        "{} drives",
        terrain.drives.len()
    );
    assert!(terrain.gates.len() > 2000, "{} gates", terrain.gates.len());
    let (mut on_drives, mut on_roads) = (Vec::new(), Vec::new());
    for (k, fence) in terrain.fences.iter().enumerate() {
        let points = fence.points.windows(2).flat_map(|w| {
            let steps = (w[0].distance(w[1]) / 0.25).ceil().max(1.0) as usize;
            (0..=steps).map(move |i| w[0].lerp(w[1], i as f32 / steps as f32))
        });
        let (mut drive, mut road) = (None, false);
        for p in points {
            drive = drive.or(terrain.drive_at(p).map(|d| d.kind));
            road |= terrain.road_grid.near(p).any(|(r, i)| {
                // (The grid lists curbed corners after the roads.)
                let Some(road) = terrain.roads.get(r as usize) else {
                    return false;
                };
                let (a, b) = (road.points[i as usize], road.points[i as usize + 1]);
                let t = ((p - a).dot(b - a) / a.distance_squared(b).max(1e-9)).clamp(0.0, 1.0);
                road.for_cars() && !road.bridge && a.lerp(b, t).distance(p) < road.width / 2.0
            });
        }
        if let Some(kind) = drive {
            on_drives.push((k, kind, fence.points[0]));
        }
        if road {
            on_roads.push((k, fence.points[0]));
        }
    }
    println!(
        "{} drives, {} gates; fences on drives: {on_drives:?}; on roads: {on_roads:?}",
        terrain.drives.len(),
        terrain.gates.len()
    );
    assert!(on_drives.is_empty(), "{} fences on drives", on_drives.len());
    assert!(on_roads.len() <= 30, "{} fences on roads", on_roads.len());
    for drive in &terrain.drives {
        let along = (drive.end - drive.mouth).normalize();
        let near_road = terrain.road_clearance(drive.mouth + along * 0.1, 1.0) < 0.5;
        assert!(
            !drive.for_cars() || near_road,
            "a drive from {} to {} off the road",
            drive.mouth,
            drive.end
        );
    }
}

/// No two fences, walls or hedges run alongside each other nearer than `NEAR` over more
/// than `LONGEST` (a plot's front fence and the border of the plot beside, two plots'
/// fronts overlapping): one border per edge. (The bake's fences, against each other and
/// the map's: the map has walls and guard rails in pairs, mapped so.)
#[test]
fn no_two_fences_run_alongside_each_other() {
    const NEAR: f32 = 1.4;
    const LONGEST: f32 = 3.0;
    const STEP: f32 = 0.5;
    let terrain = Terrain::baked();
    // Points along every fence: (fence, place, way).
    // A point along a fence: the fence, the place, the way it runs.
    type Along = (usize, Vec2, Vec2);
    let mut cells: std::collections::HashMap<(i32, i32), Vec<Along>> = Default::default();
    let cell = |p: Vec2| ((p.x / 2.0).floor() as i32, (p.y / 2.0).floor() as i32);
    let mut points = Vec::new();
    for (k, fence) in terrain.fences.iter().enumerate() {
        let n = fence.points.len();
        for (i, w) in fence.points.windows(2).enumerate() {
            // (Over a few points: the bake's front fences step.)
            let way = (fence.points[(i + 3).min(n - 1)] - fence.points[i.saturating_sub(2)])
                .normalize_or_zero();
            let steps = (w[0].distance(w[1]) / STEP).ceil().max(1.0) as usize;
            for i in 0..steps {
                let p = w[0].lerp(w[1], i as f32 / steps as f32);
                cells.entry(cell(p)).or_default().push((k, p, way));
                points.push((k, p, way));
            }
        }
    }
    let mut alongside: std::collections::HashMap<(usize, usize), f32> = Default::default();
    for &(k, p, way) in &points {
        let c = cell(p);
        let mut others = std::collections::BTreeSet::new();
        for dx in -1..=1 {
            for dz in -1..=1 {
                for &(j, q, other) in cells.get(&(c.0 + dx, c.1 + dz)).into_iter().flatten() {
                    let made = terrain.fences[j].generated || terrain.fences[k].generated;
                    if j != k && made && q.distance(p) < NEAR && way.dot(other).abs() > 0.94 {
                        others.insert(j);
                    }
                }
            }
        }
        for j in others {
            *alongside.entry((k.min(j), k.max(j))).or_default() += STEP / 2.0;
        }
    }
    let mut long: Vec<_> = (alongside.into_iter())
        .filter(|&(_, length)| length > LONGEST)
        .map(|((a, b), length)| {
            let (a, b) = (&terrain.fences[a], &terrain.fences[b]);
            (a.kind, a.points[0], b.kind, b.points[0], length)
        })
        .collect();
    long.sort_by(|a, b| b.4.total_cmp(&a.4));
    println!(
        "{} pairs alongside: {:?}",
        long.len(),
        &long[..long.len().min(20)]
    );
    assert!(
        long.is_empty(),
        "{} pairs of fences alongside each other",
        long.len()
    );
}

/// No bridge the bake makes over an underpass ends where three or more roads or paths
/// meet (`underpass.rs`: a deck never reaches a junction; running on to one, two decks
/// started at a junction and parted, each one's parapets in the other's lane). Only bridges
/// mapped so in OSM do, listed here.
#[test]
fn no_bridge_ends_at_a_junction() {
    // Mapped bridges ending at a junction: a track (way 30695854) and two tertiaries
    // (45728905, 138205631).
    const MAPPED: [Vec2; 3] = [
        Vec2::new(-3558.65, 1054.41),
        Vec2::new(-4457.82, -7648.26),
        Vec2::new(2509.53, -958.73),
    ];
    let terrain = Terrain::baked();
    let roads = &terrain.roads;
    let counted = |r: &Road| !r.raised && r.kind != RoadKind::Water;
    let key = |p: Vec2| (p.x.to_bits(), p.y.to_bits());
    // How many roads have each point.
    let mut at: std::collections::HashMap<(u32, u32), usize> = Default::default();
    for road in roads.iter().filter(|r| counted(r)) {
        let mut points: Vec<(u32, u32)> = road.points.iter().map(|&p| key(p)).collect();
        points.sort();
        points.dedup();
        for k in points {
            *at.entry(k).or_default() += 1;
        }
    }
    let mut found = Vec::new();
    for road in roads.iter().filter(|r| r.bridge && counted(r)) {
        for end in [road.points[0], road.points[road.points.len() - 1]] {
            if at[&key(end)] >= 3 && !MAPPED.iter().any(|m| m.distance(end) < 1.0) {
                found.push(end);
            }
        }
    }
    assert!(found.is_empty(), "bridges end at junctions: {found:?}");
}

/// The aerial photo's field classes and tint on Gerach: every chunk has a tint of its
/// size, all four field classes are there and each drives as `Surface::Field` (the
/// classes are only seen), and most field cells are tinted.
#[test]
fn gerachs_fields_follow_the_photo_and_drive_as_fields() {
    use format::class::{FARMLAND, GREEN_CROP};
    let terrain = Terrain::baked();
    let (mut found, mut cells, mut tinted) = ([None; 4], 0, 0);
    for index in (0..terrain.chunk_count()).filter(|&i| terrain.has_chunk(i)) {
        let chunk = terrain.chunk(index).unwrap();
        let m = terrain.chunk_cells / chunk.step;
        assert_eq!(chunk.tint.len(), m * m);
        let (x0, z0) = terrain.chunk_corner(chunk);
        for (c, &class) in chunk.classes.iter().enumerate() {
            if !(FARMLAND..=GREEN_CROP).contains(&class) {
                continue;
            }
            cells += 1;
            tinted += usize::from(chunk.tint[c] != [0, 0]);
            let middle = |g: usize, o: usize| (o + g * chunk.step) as f32 + chunk.step as f32 / 2.0;
            let p =
                terrain.layout.lo + Vec2::new(middle(c % m, x0), middle(c / m, z0)) * terrain.cell;
            let slot = &mut found[usize::from(class - FARMLAND)];
            if slot.is_none()
                && terrain.road_grid.near(p).next().is_none()
                && terrain.land_class(p.x, p.y) == class
            {
                *slot = Some(p);
            }
        }
    }
    for (k, p) in found.iter().enumerate() {
        let p = p.unwrap_or_else(|| panic!("no field of class {}", k + 2));
        assert_eq!(
            terrain.surface(p.x, p.y),
            Surface::Field,
            "class {} at {p}",
            k + 2
        );
    }
    assert!(
        tinted * 10 > cells * 8,
        "{tinted} of {cells} field cells tinted"
    );
}

/// `metres` is the division it stands for, for every centimetre value.
#[test]
fn metres_are_exact() {
    for cm in 0..=u16::MAX {
        assert_eq!(
            metres(cm).to_bits(),
            (f32::from(cm) / 100.0).to_bits(),
            "{cm}"
        );
    }
}

/// The ground's lookups give what they gave before they were made quicker
/// (`ground_before`), to the bit: every lookup a car makes driving 60 s of the Baunach
/// drive (`sim::handling::baunach_drive`: town streets, junctions, kerbs, sidewalks), so
/// the drive is the old lookups' too, and points along every road and spread over the
/// map (as `ground_cost`'s), each with and without the surface, and its height without
/// the slope (`height_under`) too.
#[test]
fn the_ground_is_what_it_was_to_the_bit() {
    use crate::sim::handling::{baunach_drive, drive_step};
    let terrain = Terrain::baked();
    let (start, steps) = baunach_drive(&terrain, 60.0);
    let mut lookups = Terrain::lookups_in(|| {
        let mut car = start.clone();
        for step in &steps {
            drive_step(&mut car, &terrain, step);
        }
    });
    assert!(lookups.len() > 1_000_000, "{}", lookups.len());
    for road in terrain.roads.iter() {
        for p in road.points.iter().step_by(3) {
            for (dx, dz) in [(0.7, -0.4), (-2.1, 1.3), (3.9, 0.2)] {
                let at = Vec3::new(p.x + dx, 1000.0, p.y + dz);
                lookups.extend([(at, true, true), (at, false, true)]);
            }
        }
    }
    let (lo, hi) = terrain.bounds();
    for i in 0..200_000u32 {
        let h = |k: u32| (k.wrapping_mul(2_654_435_761) >> 8) as f32 / (1u32 << 24) as f32;
        let p = lo + (hi - lo) * Vec2::new(h(i), h(i ^ 0x5555_5555));
        lookups.extend([
            (p.extend(1000.0).xzy(), true, true),
            (p.extend(-1000.0).xzy(), false, true),
        ]);
    }
    let bits = |(g, roads): (Ground, Option<f32>)| {
        let n = g.normal.to_array().map(f32::to_bits);
        (g.height.to_bits(), n, g.surface, roads.map(f32::to_bits))
    };
    for &(p, surface, _) in &lookups {
        let before = bits(terrain.ground_and_roads_before(p.x, p.z, p.y, surface));
        assert_eq!(
            bits(terrain.ground_and_roads(p.x, p.z, p.y, surface)),
            before,
            "at {p} ({surface})"
        );
        // Without the surface (`ground_under`, `height_under`: the ribs and the body's
        // box) the same height and normal as with it (the wheels' lookups had it).
        let without = bits(terrain.ground_and_roads(p.x, p.z, p.y, false));
        assert_eq!((without.0, without.1), (before.0, before.1), "at {p}");
        let height = terrain
            .ground_look::<false>(None, p.x, p.z, p.y, surface)
            .0
            .height;
        assert_eq!(height.to_bits(), before.0, "at {p}: the height alone");
        // (What the remote cars' seats look up: `client::clearances`.)
        let under = terrain.height_under(p);
        assert_eq!(under.to_bits(), before.0, "at {p}: `height_under`");
    }
}

/// The wheels' lookups among their `GroundNear`s (`Terrain::ground_near`: a box a wheel's
/// chassis step) are the road grid's to the bit, and every one is in its box: each of the
/// whole Baunach drive's checked (`Terrain::checking_near`).
#[test]
fn the_wheels_ground_near_is_the_grids() {
    use crate::sim::handling::{baunach_drive, drive_step};
    let terrain = Terrain::baked();
    let (start, steps) = baunach_drive(&terrain, 1000.0);
    assert!(steps.len() > 20_000, "{}", steps.len());
    Terrain::checking_near(|| {
        let mut car = start.clone();
        for step in &steps {
            drive_step(&mut car, &terrain, step);
        }
    });
}

#[test]
fn chunks_near_has_every_chunk_whose_middle_is_within_reach() {
    let terrain = Terrain::baked();
    let (lo, hi) = terrain.bounds();
    let side = terrain.chunk_side();
    // Inside, on a chunk's corner, at the rectangle's edges and off it.
    let points = [
        Vec2::new(120.0, -300.0),
        lo + Vec2::splat(side * 3.0),
        lo + Vec2::new(5.0, 7.0),
        hi - Vec2::new(3.0, 11.0),
        lo - Vec2::splat(500.0),
        hi + Vec2::new(700.0, -900.0),
        lo - Vec2::splat(5000.0),
    ];
    for p in points {
        for reach in [0.0, 300.0, 1550.0, 2400.0] {
            let near: Vec<usize> = terrain.chunks_near(p, reach).collect();
            assert!(near.windows(2).all(|w| w[0] < w[1]), "{p} {reach}");
            for index in 0..terrain.chunk_count() {
                let (a, b) = terrain.chunk_bounds(index);
                if ((a + b) / 2.0).distance(p) < reach {
                    assert!(near.contains(&index), "{p} {reach}: chunk {index}");
                }
            }
            // No more than the square's chunks (and a row and column round it).
            let most = ((2.0 * reach / side).floor() as usize + 2).pow(2);
            assert!(near.len() <= most, "{p} {reach}: {}", near.len());
        }
    }
}
