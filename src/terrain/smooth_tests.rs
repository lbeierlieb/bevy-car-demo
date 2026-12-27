//! How smooth the roads are where they meet: the bend of the ground along the lanes of
//! every road running through a junction, along the sidewalks and round their corners, and
//! the drawn ribbons against the ground driven on. The printers (ignored) show how it is
//! over the whole map with the worst places (`SMOOTH_MAP=<file>` for another bake than the
//! repo's); the tests hold it.

use super::*;

/// 50 km/h, squared ((m/s)²): a bend of the ground (1/m) times this is the load it puts on a
/// car (m/s²).
const V2: f32 = (50.0 / 3.6) * (50.0 / 3.6);

/// The map measured: `SMOOTH_MAP`'s, else Gerach's.
fn map() -> Terrain {
    let mut terrain = match std::env::var("SMOOTH_MAP") {
        Ok(path) => Terrain::read(std::path::Path::new(&path)).unwrap(),
        Err(_) => Terrain::baked(),
    };
    // Without the surfaces' small unevenness and what's built into them: the shape alone.
    for road in terrain.roads.iter_mut() {
        road.waves = Waves::default();
        road.features.clear();
    }
    terrain
}

/// Per place where roads for cars share a point: (road, its point's number).
fn meetings(terrain: &Terrain) -> Vec<(Vec2, Vec<(usize, usize)>)> {
    let mut at: std::collections::BTreeMap<[i32; 2], Vec<(usize, usize)>> = Default::default();
    for (r, road) in terrain
        .roads
        .iter()
        .enumerate()
        .filter(|(_, r)| r.for_cars())
    {
        for i in 0..road.points.len() {
            let key = (road.node(i) * 100.0).round().as_ivec2().to_array();
            at.entry(key).or_default().push((r, i));
        }
    }
    (at.into_values().filter(|t| t.len() > 1))
        .map(|t| (terrain.roads[t[0].0].node(t[0].1), t))
        .collect()
}

/// Where a two-way road ends in one-way ones (a Y), with their widths and angles.
#[test]
#[ignore]
fn where_two_way_roads_split() {
    let terrain = map();
    for (p, there) in meetings(&terrain) {
        let ends: Vec<(usize, usize)> = (there.iter().copied())
            .filter(|&(r, i)| i == 0 || i + 1 == terrain.roads[r].points.len())
            .collect();
        let ways = |one: bool| {
            ends.iter()
                .filter(|e| (terrain.roads[e.0].oneway != 0) == one)
                .count()
        };
        if ways(false) == 0 || ways(true) == 0 || ways(true) + ways(false) < 3 {
            continue;
        }
        println!("Y at {:.1} {:.1}: {} roads there", p.x, p.y, there.len());
        for &(r, i) in &there {
            let road = &terrain.roads[r];
            let n = road.points.len();
            let q = road.points[if i == 0 {
                5.min(n - 1)
            } else {
                i.saturating_sub(5)
            }];
            println!(
                "   road {r} {:?} {:?} oneway {} width {:.2} at {}/{} length {:.0} lanes {} bridge {} heading {:.0}",
                road.kind,
                road.class,
                road.oneway,
                road.width,
                i,
                n - 1,
                road.along[n - 1],
                road.lanes,
                road.bridge,
                (q - p).to_angle().to_degrees()
            );
        }
    }
}

/// The roads near a point: `SMOOTH_AT="x,z,radius"`.
#[test]
#[ignore]
fn roads_near() {
    let terrain = map();
    let at: Vec<f32> = std::env::var("SMOOTH_AT")
        .unwrap()
        .split(',')
        .map(|v| v.parse().unwrap())
        .collect();
    let (p, reach) = (Vec2::new(at[0], at[1]), at[2]);
    for (r, road) in terrain.roads.iter().enumerate() {
        let Some(i) = (0..road.points.len())
            .filter(|&i| road.points[i].distance(p) < reach)
            .min_by(|&a, &b| {
                road.points[a]
                    .distance(p)
                    .total_cmp(&road.points[b].distance(p))
            })
        else {
            continue;
        };
        let near: Vec<usize> = (0..road.points.len())
            .filter(|&i| road.points[i].distance(p) < reach)
            .collect();
        println!(
            "road {r} {:?} {:?} oneway {} width {:.2} ends {:?} path {} raised {} aisle {} bridge {} points {}..{} of {} nearest {i} at {:.1} {:.1} height {:.2} joints {:?} into {:?}",
            road.kind,
            road.class,
            road.oneway,
            road.width,
            road.ends,
            road.path,
            road.raised,
            road.aisle,
            road.bridge,
            near[0],
            near[near.len() - 1],
            road.points.len(),
            road.points[i].x,
            road.points[i].y,
            road.heights[i],
            road.joints,
            road.runs_into
        );
    }
    for (l, lot) in terrain
        .lots
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains(p) || l.closest(p).distance(p) < reach)
    {
        println!("lot {l} {:?} {:?}", lot.kind, lot.bounds());
    }
}

/// The ground round a point from above, lit low from one side, into a picture
/// (`SMOOTH_PICTURE="x,z,radius,out.ppm"`, several `;` apart): every unevenness shows.
#[test]
#[ignore]
fn picture_of_the_ground() {
    let terrain = map();
    for spec in std::env::var("SMOOTH_PICTURE").unwrap().split(';') {
        let parts: Vec<&str> = spec.split(',').collect();
        let v = |k: usize| parts[k].parse::<f32>().unwrap();
        let (p, reach, side) = (Vec2::new(v(0), v(1)), v(2), 900);
        let mut out = format!("P6 {side} {side} 255\n").into_bytes();
        for j in 0..side {
            for i in 0..side {
                let at = |i: f32, j: f32| p + (Vec2::new(i, j) / side as f32 * 2.0 - 1.0) * reach;
                let q = at(i as f32, j as f32);
                let ground = |q: Vec2| terrain.ground(q.x, q.y, f32::INFINITY);
                let e = 0.1;
                let slope = Vec2::new(
                    ground(q + Vec2::X * e).height - ground(q - Vec2::X * e).height,
                    ground(q + Vec2::Y * e).height - ground(q - Vec2::Y * e).height,
                ) / (2.0 * e);
                let g = ground(q);
                let light = 0.5 + 2.5 * (slope.x * 0.7 + slope.y * 0.7);
                let base = match g.surface {
                    Surface::Asphalt => [0.75, 0.78, 0.85],
                    Surface::Cobbles => [0.95, 0.8, 0.7],
                    _ => [0.6, 0.8, 0.5],
                };
                // A contour every 5 cm.
                let line = (g.height / 0.05).rem_euclid(1.0) < 0.12;
                for c in base {
                    let v = c * light.clamp(0.05, 1.3) * if line { 0.75 } else { 1.0 };
                    out.push((v * 255.0).clamp(0.0, 255.0) as u8);
                }
            }
        }
        std::fs::write(parts[3], out).unwrap();
    }
}

/// One of a road's two arms at one of its points: the road, the point and which way.
#[derive(Clone, Copy)]
struct Arm {
    road: usize,
    at: usize,
    step: isize,
}

fn arms(terrain: &Terrain, there: &[(usize, usize)]) -> Vec<Arm> {
    (there.iter())
        .flat_map(|&(road, at)| {
            let n = terrain.roads[road].points.len();
            [
                (at > 0).then_some(Arm { road, at, step: -1 }),
                (at + 1 < n).then_some(Arm { road, at, step: 1 }),
            ]
        })
        .flatten()
        .collect()
}

/// An arm's points from the junction out, `reach` metres at most.
fn out_along(terrain: &Terrain, arm: Arm, reach: f32) -> Vec<Vec2> {
    let road = &terrain.roads[arm.road];
    let mut points = Vec::new();
    let mut i = arm.at as isize;
    while i >= 0 && (i as usize) < road.points.len() {
        let k = i as usize;
        if (road.along[k] - road.along[arm.at]).abs() > reach {
            break;
        }
        points.push(road.points[k]);
        i += arm.step;
    }
    points
}

/// The two arms the traffic passing a junction takes: of the best class two or more arms
/// have within a right angle or so of straight, the straightest pair.
fn through(terrain: &Terrain, arms: &[Arm]) -> Option<(usize, usize)> {
    let way = |a: Arm| {
        let p = out_along(terrain, a, 6.0);
        (p[p.len() - 1] - p[0]).normalize_or_zero()
    };
    let mut best: Option<((RoadClass, f32), (usize, usize))> = None;
    for i in 0..arms.len() {
        for j in i + 1..arms.len() {
            let class = terrain.roads[arms[i].road]
                .class
                .max(terrain.roads[arms[j].road].class);
            let bend = way(arms[i]).dot(way(arms[j]));
            if bend > -0.8 {
                continue;
            }
            if best.is_none_or(|(b, _)| (class, bend) < b) {
                best = Some(((class, bend), (i, j)));
            }
        }
    }
    best.map(|b| b.1)
}

/// A line through points resampled `STEP` apart.
fn resampled(points: &[Vec2], step: f32) -> Vec<Vec2> {
    let mut out = vec![points[0]];
    let mut left = step;
    for w in points.windows(2) {
        let (mut a, length) = (0.0, w[0].distance(w[1]));
        while a + left <= length {
            a += left;
            left = step;
            out.push(w[0].lerp(w[1], a / length));
        }
        left -= length - a;
    }
    out
}

/// How hard the ground bends along a line (1/m), over a wheelbase or so: the largest
/// change of slope between two pieces `SPAN` long, per metre.
const SPAN: f32 = 1.5;
fn bend(terrain: &Terrain, line: &[Vec2]) -> Vec<(Vec2, f32)> {
    let step = 0.25;
    let points = resampled(line, step);
    let heights: Vec<f32> = (points.iter())
        .map(|p| terrain.ground(p.x, p.y, f32::INFINITY).height)
        .collect();
    let k = (SPAN / step) as usize;
    (k..points.len().saturating_sub(k))
        .map(|i| {
            let bend = (heights[i - k] - 2.0 * heights[i] + heights[i + k]) / (SPAN * SPAN);
            (points[i], bend.abs())
        })
        .collect()
}

/// The line `off` metres to the right of `points`.
fn beside(points: &[Vec2], off: f32) -> Vec<Vec2> {
    let n = points.len();
    (0..n)
        .map(|i| {
            let ahead =
                (points[(i + 1).min(n - 1)] - points[i.saturating_sub(1)]).normalize_or_zero();
            points[i] + ahead.perp() * off
        })
        .collect()
}

fn shares(what: &str, mut of: Vec<f32>, unit: f32) {
    of.sort_by(f32::total_cmp);
    let at = |q: f32| of[((of.len() - 1) as f32 * q) as usize] * unit;
    println!(
        "{what}: {} | median {:.3} | 90 % {:.3} | 95 % {:.3} | 99 % {:.3} | 99.9 % {:.3} | most {:.3}",
        of.len(),
        at(0.5),
        at(0.9),
        at(0.95),
        at(0.99),
        at(0.999),
        at(1.0)
    );
}

/// Per junction with a road running through it: the most the ground bends along either of
/// that road's lanes within `NEAR` of it, and the same on the road's next stretch away.
const NEAR: f32 = 12.0;
struct Bump {
    at: Vec2,
    near: f32,
    away: f32,
    class: RoadClass,
    roads: Vec<usize>,
}

fn bumps(terrain: &Terrain) -> Vec<Bump> {
    let meetings = meetings(terrain);
    let mut found = Vec::new();
    for (p, there) in &meetings {
        let arms = arms(terrain, there);
        if arms.len() < 3 || there.iter().any(|t| terrain.roads[t.0].bridge) {
            continue;
        }
        let Some((a, b)) = through(terrain, &arms) else {
            continue;
        };
        let (a, b) = (arms[a], arms[b]);
        let most = |from: f32, to: f32| {
            let mut most = 0.0f32;
            for arms in [[a, b], [b, a]] {
                let mut line = out_along(terrain, arms[0], to + 3.0);
                line.reverse();
                line.extend(&out_along(terrain, arms[1], to + 3.0)[1..]);
                let width = terrain.roads[a.road].width.min(terrain.roads[b.road].width);
                for (q, bend) in bend(terrain, &beside(&line, width / 4.0)) {
                    let d = q.distance(*p);
                    if (from..to).contains(&d) {
                        most = most.max(bend);
                    }
                }
            }
            most
        };
        found.push(Bump {
            at: *p,
            near: most(0.0, NEAR),
            away: most(NEAR + 4.0, 2.0 * NEAR + 4.0),
            class: terrain.roads[a.road].class.max(terrain.roads[b.road].class),
            roads: there.iter().map(|t| t.0).collect(),
        });
    }
    found
}

/// How the roads running through junctions bend there, as the load on a car at 50 km/h
/// (m/s²), against the same roads away from them.
#[test]
#[ignore]
fn bumps_where_roads_join() {
    let terrain = map();
    let mut all = bumps(&terrain);
    shares("at junctions", all.iter().map(|b| b.near).collect(), V2);
    shares("away from them", all.iter().map(|b| b.away).collect(), V2);
    let main: Vec<&Bump> = all
        .iter()
        .filter(|b| b.class <= RoadClass::Tertiary)
        .collect();
    shares(
        "main roads at junctions",
        main.iter().map(|b| b.near).collect(),
        V2,
    );
    shares("main roads away", main.iter().map(|b| b.away).collect(), V2);
    let paved: Vec<&Bump> = all
        .iter()
        .filter(|b| b.class <= RoadClass::LivingStreet)
        .collect();
    shares(
        "streets at junctions",
        paved.iter().map(|b| b.near).collect(),
        V2,
    );
    shares("streets away", paved.iter().map(|b| b.away).collect(), V2);
    for spot in std::env::var("SMOOTH_SPOTS")
        .unwrap_or("-2909,-2222;387,2645".into())
        .split(';')
    {
        let v: Vec<f32> = spot.split(',').map(|v| v.parse().unwrap()).collect();
        let p = Vec2::new(v[0], v[1]);
        for b in all.iter().filter(|b| b.at.distance(p) < 40.0) {
            println!(
                "near {spot}: {:.1} {:.1} {:?} {:.2} (away {:.2}) roads {:?}",
                b.at.x,
                b.at.y,
                b.class,
                b.near * V2,
                b.away * V2,
                b.roads
            );
        }
    }
    all.sort_by(|a, b| b.near.total_cmp(&a.near));
    println!("the worst of streets and main roads:");
    for b in all
        .iter()
        .filter(|b| b.class <= RoadClass::LivingStreet)
        .take(40)
    {
        println!(
            "{:.1} {:.1} {:?} {:.2} (away {:.2}) roads {:?}",
            b.at.x,
            b.at.y,
            b.class,
            b.near * V2,
            b.away * V2,
            b.roads
        );
    }
}

/// How steep the ground is anywhere on the paved ground of junctions, against the slope of
/// the roads there: the most the ground's height differs from the plane through the points
/// a wheel's width round it, over the junction's paved ground.
#[test]
#[ignore]
fn roughness_of_junctions() {
    let terrain = map();
    let mut rough: Vec<(f32, Vec2, RoadClass, Vec2)> = Vec::new();
    for (p, there) in meetings(&terrain) {
        if arms(&terrain, &there).len() < 3 || there.iter().any(|t| terrain.roads[t.0].bridge) {
            continue;
        }
        let class = there
            .iter()
            .map(|t| terrain.roads[t.0].class)
            .max()
            .unwrap();
        let mut worst = (0.0f32, p);
        let (step, reach) = (0.5, 24);
        for j in -reach..=reach {
            for i in -reach..=reach {
                let q = p + Vec2::new(i as f32, j as f32) * step;
                let on = |q: Vec2| {
                    let (g, road) = terrain.ground_and_roads(q.x, q.y, f32::INFINITY, false);
                    road.is_some().then_some(g.height)
                };
                let d = 1.0;
                let around = [Vec2::X, Vec2::Y].map(|w| (on(q - w * d), on(q), on(q + w * d)));
                for (a, b, c) in around {
                    if let (Some(a), Some(b), Some(c)) = (a, b, c) {
                        let bend = ((a + c - 2.0 * b) / (d * d)).abs();
                        if bend > worst.0 {
                            worst = (bend, q);
                        }
                    }
                }
            }
        }
        rough.push((worst.0, p, class, worst.1));
    }
    shares(
        "junctions' roughest (1/m), all",
        rough.iter().map(|r| r.0).collect(),
        1.0,
    );
    shares(
        "of streets",
        rough
            .iter()
            .filter(|r| r.2 <= RoadClass::LivingStreet)
            .map(|r| r.0)
            .collect(),
        1.0,
    );
    rough.sort_by(|a, b| b.0.total_cmp(&a.0));
    let near = |p: Vec2| rough.iter().filter(move |r| r.1.distance(p) < 40.0);
    for p in [Vec2::new(387.0, 2645.0), Vec2::new(-2909.0, -2222.0)] {
        for r in near(p) {
            println!(
                "near {p}: {:.1} {:.1} {:?} {:.3} at {:.1} {:.1}",
                r.1.x, r.1.y, r.2, r.0, r.3.x, r.3.y
            );
        }
    }
    for r in rough
        .iter()
        .filter(|r| r.2 <= RoadClass::LivingStreet)
        .take(40)
    {
        println!(
            "{:.1} {:.1} {:?} {:.3} at {:.1} {:.1}",
            r.1.x, r.1.y, r.2, r.0, r.3.x, r.3.y
        );
    }
}

/// The sidewalks: along the middle of each, and on from its ends to the next one's within
/// a few metres (round a corner), how steep the ground gets against the road beside it and
/// how much it steps where one goes on into the next.
#[test]
#[ignore]
fn bumps_along_sidewalks() {
    let terrain = map();
    let (mut own, mut steps) = along_sidewalks(&terrain);
    shares(
        "change of slope point to point",
        own.iter().map(|o| o.0).collect(),
        1.0,
    );
    shares(
        "steps from one to the next (m)",
        steps.iter().map(|s| s.0).collect(),
        1.0,
    );
    shares(
        "gaps between them (m)",
        steps.iter().map(|s| s.1).collect(),
        1.0,
    );
    own.sort_by(|a, b| b.0.total_cmp(&a.0));
    steps.sort_by(|a, b| b.0.total_cmp(&a.0));
    for o in own.iter().take(25) {
        println!("turn {:.3} at {:.1} {:.1} strip {}", o.0, o.1.x, o.1.y, o.2);
    }
    for s in steps.iter().take(25) {
        println!(
            "step {:.3} over {:.2} at {:.1} {:.1} strips {} {}",
            s.0, s.1, s.2.x, s.2.y, s.3, s.4
        );
    }
    let p = Vec2::new(387.0, 2645.0);
    for s in steps.iter().filter(|s| s.2.distance(p) < 40.0) {
        println!(
            "near 387 2645: step {:.3} over {:.2} at {:.1} {:.1} strips {} {}",
            s.0, s.1, s.2.x, s.2.y, s.3, s.4
        );
    }
}

/// A sidewalk's change of slope at a point of it, where, and which.
type Turn = (f32, Vec2, usize);
/// From a sidewalk's end to the nearest other's within a few metres: how much higher or
/// lower, how far, where and which two.
type Step = (f32, f32, Vec2, usize, usize);

fn along_sidewalks(terrain: &Terrain) -> (Vec<Turn>, Vec<Step>) {
    let strips: Vec<usize> = (0..terrain.roads.len())
        .filter(|&r| terrain.roads[r].raised && terrain.roads[r].kind == RoadKind::Slabs)
        .collect();
    // The bend along each strip's own baked heights.
    let mut own = Vec::new();
    for &r in &strips {
        let road = &terrain.roads[r];
        for i in 1..road.points.len() - 1 {
            let (a, b) = (
                road.along[i] - road.along[i - 1],
                road.along[i + 1] - road.along[i],
            );
            let turn = (road.heights[i + 1] - road.heights[i]) / b.max(0.2)
                - (road.heights[i] - road.heights[i - 1]) / a.max(0.2);
            own.push((turn.abs(), road.points[i], r));
        }
    }
    // From end to end.
    let mut steps = Vec::new();
    for &r in &strips {
        let road = &terrain.roads[r];
        let n = road.points.len();
        for i in [0, n - 1] {
            let p = road.points[i];
            let near = (strips.iter().filter(|&&o| o != r))
                .flat_map(|&o| {
                    let other = &terrain.roads[o];
                    let m = other.points.len();
                    [(o, 0), (o, m - 1)]
                })
                .map(|(o, j)| (terrain.roads[o].points[j].distance(p), o, j))
                .filter(|e| e.0 < 4.0)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((gap, o, j)) = near else { continue };
            steps.push((
                (terrain.roads[o].heights[j] - road.heights[i]).abs(),
                gap,
                p,
                r,
                o,
            ));
        }
    }
    (own, steps)
}

/// The parking lots with roads in them: how much of which kind of road.
#[test]
#[ignore]
fn roads_in_lots() {
    let terrain = map();
    let mut found = Vec::new();
    for (l, lot) in terrain.lots.iter().enumerate() {
        let mut inside: std::collections::BTreeMap<String, f32> = Default::default();
        for road in terrain.roads.iter().filter(|r| r.kind != RoadKind::Water) {
            for (i, p) in road.points.iter().enumerate().skip(1) {
                if lot.contains(*p) {
                    let what = format!(
                        "{:?} {:?}{}{}",
                        road.kind,
                        road.class,
                        if road.aisle { " aisle" } else { "" },
                        if road.path { " path" } else { "" }
                    );
                    *inside.entry(what).or_default() += road.along[i] - road.along[i - 1];
                }
            }
        }
        let (lo, hi) = lot.bounds();
        let size = (hi - lo).x * (hi - lo).y;
        let village = terrain.village_class((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0);
        found.push((size, l, lot.kind, (lo + hi) / 2.0, inside, village));
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    for f in found {
        println!(
            "lot {} {:?} box {:.0} m² middle {:.0} {:.0} village {:?}: {:?}",
            f.1, f.2, f.0, f.3.x, f.3.y, f.5, f.4
        );
    }
}

/// How far what's drawn of the roads (ribbons, the corners and the lots) lies off the ground
/// driven on, round every junction (within `NEAR` of it), and the largest step between two
/// drawn triangles' heights there.
#[test]
#[ignore]
fn drawn_against_driven() {
    let terrain = map();
    let ribbons = RoadRibbons::new(&terrain);
    let mut near: std::collections::BTreeMap<usize, Vec<Vec2>> = Default::default();
    for (p, there) in meetings(&terrain) {
        if arms(&terrain, &there).len() >= 3 {
            near.entry(terrain.chunk_at(p)).or_default().push(p);
        }
    }
    let chunks: Vec<(usize, Vec<Vec2>)> = near.into_iter().collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let off = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((index, spots)) = chunks.get(k) else {
                        break;
                    };
                    let (mut ground, mut roads, mut bridges) = (
                        FlatMesh::default(),
                        FlatMesh::default(),
                        FlatMesh::default(),
                    );
                    ribbons.ground_mesh(&terrain, *index, false, &mut ground);
                    ground.take_paved(&mut roads);
                    ribbons.mesh(&terrain, *index, &mut roads, &mut bridges);
                    let mut found = Vec::new();
                    for tri in roads.positions.as_chunks::<3>().0 {
                        let [a, b, c] = tri.map(Vec3::from_array);
                        for q in [
                            (a + b + c) / 3.0,
                            (a + b) / 2.0,
                            (b + c) / 2.0,
                            (c + a) / 2.0,
                        ] {
                            let deck = (terrain.road_grid.near(q.xz())).any(|(r, _)| {
                                terrain.roads.get(r as usize).is_some_and(|r| r.bridge)
                            });
                            if !deck && spots.iter().any(|s| s.distance(q.xz()) < NEAR) {
                                let at = terrain.ground(q.x, q.z, q.y).height;
                                found.push(((q.y - at).abs(), q));
                            }
                        }
                    }
                    off.lock().unwrap().extend(found);
                }
            });
        }
    });
    let mut off = off.into_inner().unwrap();
    shares(
        "drawn off driven (m)",
        off.iter().map(|o| o.0).collect(),
        1.0,
    );
    off.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut shown: Vec<Vec3> = Vec::new();
    for (d, q) in off {
        if shown.len() < 25 && shown.iter().all(|s| s.distance(q) > 20.0) {
            println!("off {d:.3} at {:.1} {:.1}", q.x, q.z);
            shown.push(q);
        }
    }
}

/// A parking lot is all of one look and one surface: whatever road or path runs over it is
/// drawn in the lot's own colour, in the material the lot is drawn in, and drives as it.
#[test]
fn a_parking_lot_is_of_one_look() {
    let terrain = Terrain::baked();
    let ribbons = RoadRibbons::new(&terrain);
    let mut chunks: Vec<usize> = (terrain.lots.iter())
        .flat_map(|lot| {
            let (lo, hi) = lot.bounds();
            [
                lo,
                hi,
                Vec2::new(lo.x, hi.y),
                Vec2::new(hi.x, lo.y),
                (lo + hi) / 2.0,
            ]
        })
        .map(|p| terrain.chunk_at(p))
        .collect();
    chunks.sort_unstable();
    chunks.dedup();
    let raised = |p: Vec2| {
        (terrain.road_grid.near(p)).any(|(r, i)| {
            (terrain.roads.get(r as usize)).is_some_and(|road| {
                (road.raised || road.rail() || road.bridge) && {
                    let (on, along) = road.nearest_on(i as usize, p);
                    on.distance(p) < road.width_at(along) / 2.0 + 0.5
                }
            })
        })
    };
    let mut looked = 0;
    for index in chunks {
        let (mut ground, mut roads, mut bridges) = (
            FlatMesh::default(),
            FlatMesh::default(),
            FlatMesh::default(),
        );
        ribbons.ground_mesh(&terrain, index, false, &mut ground);
        ground.take_paved(&mut roads);
        ribbons.mesh(&terrain, index, &mut roads, &mut bridges);
        let middles = |mesh: &FlatMesh| -> Vec<(Vec2, [f32; 4])> {
            (mesh
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .zip(mesh.colors.as_chunks::<3>().0))
            .map(|([a, b, c], colors)| {
                let middle = (Vec3::from(*a) + Vec3::from(*b) + Vec3::from(*c)) / 3.0;
                (middle.xz(), colors[0])
            })
            .collect()
        };
        // (Well inside: a road's rows are of one look or the other.)
        let inside = |p: Vec2| (terrain.lot_at(p)).filter(|lot| lot.depth(p) > 6.0 && !raised(p));
        for (p, _) in middles(&ground) {
            assert!(
                inside(p).is_none() || terrain.drive_at(p).is_some(),
                "bare ground in the lot at {p}"
            );
        }
        for (p, color) in middles(&roads) {
            let Some(lot) = inside(p) else { continue };
            assert_eq!(color, lot.kind.color(), "a strip in the lot at {p}");
            assert_eq!(
                terrain.surface(p.x, p.y),
                lot.kind.surface(),
                "another surface in the lot at {p}"
            );
            looked += 1;
        }
    }
    assert!(looked > 10_000, "{looked}");
}

/// Where a two-way road splits into a one-way road leaving it and one coming in, those lie on
/// its lanes: each starts on the middle of the lane its way, half as wide, going the same way,
/// and the ground across the three is one road's all along the joint.
#[test]
fn ramps_at_a_y_lie_on_the_lanes() {
    let terrain = smooth_gerach();
    let mut found = 0;
    for (node, there) in meetings(&terrain) {
        let end = |&(r, i): &(usize, usize)| i == 0 || i + 1 == terrain.roads[r].points.len();
        if there.len() != 3 || !there.iter().all(end) {
            continue;
        }
        // Per end: its first point, and the way out of the node.
        let out = |&(r, i): &(usize, usize)| {
            let p = &terrain.roads[r].points;
            let next = if i == 0 { 1 } else { i - 1 };
            (p[i], (p[next] - p[i]).normalize())
        };
        // As driven: leaving the node (1), coming to it (−1), both (0).
        let way = |&(r, i): &(usize, usize)| terrain.roads[r].oneway * if i == 0 { 1 } else { -1 };
        let of = |w: i8| there.iter().find(|e| way(e) == w);
        let (Some(two), Some(leaving), Some(coming)) = (of(0), of(1), of(-1)) else {
            continue;
        };
        let road = &terrain.roads[two.0];
        let on = -out(two).1;
        // (The turns off it, some way on: an ordinary fork isn't a road splitting.)
        let far = |&(r, i): &(usize, usize)| {
            let road = &terrain.roads[r];
            let total = road.along[road.points.len() - 1];
            let at = road.point_at(if i == 0 {
                12.0f32.min(total)
            } else {
                (total - 12.0).max(0.0)
            });
            (at - node).normalize_or_zero().dot(on)
        };
        if road.width < 4.0 || far(leaving) < 0.55 || far(coming) < 0.55 {
            continue;
        }
        for (ramp, side) in [(leaving, 1.0), (coming, -1.0)] {
            let (start, ahead) = out(ramp);
            let want = node + on.perp() * side * road.width / 4.0;
            assert!(
                start.distance(want) < 0.02,
                "{node}: a ramp starts at {start}, its lane is at {want}"
            );
            assert!(
                ahead.dot(on) > 0.998,
                "{node}: a kink of {:.1}°",
                ahead.angle_to(on).to_degrees()
            );
            let ramp = &terrain.roads[ramp.0];
            let width = ramp.width_at(if ramp.points[0] == start {
                0.0
            } else {
                ramp.along[ramp.points.len() - 1]
            });
            assert!(
                (width - road.width / 2.0).abs() < 0.02,
                "{node}: {width} wide"
            );
        }
        // Their ribbons end on one line across: no wedge of grass between them.
        let edges = |&(r, i): &(usize, usize)| {
            let (segment, row) = if i == 0 { (0, false) } else { (i - 1, true) };
            let strip = ribbons::Strip::new(&terrain, r, segment);
            strip.row(if row { strip.fine } else { 0 }, 0..=strip.across)
        };
        for end in [two, leaving, coming] {
            for p in edges(end) {
                let off = (p.xz() - node).dot(on);
                assert!(
                    off.abs() < 0.005,
                    "{node}: a ribbon ends {off} m off the line"
                );
            }
        }
        // Lines along the joint, from the two-way road on: no step, no kink.
        for lane in [-0.42, -0.25, -0.05, 0.05, 0.25, 0.42] {
            let at = |s: f32| {
                let p = node + on * s + on.perp() * lane * road.width;
                terrain.ground(p.x, p.y, f32::INFINITY).height
            };
            let mut s = -1.5;
            while s <= 1.5 {
                let bend = at(s - 0.5) + at(s + 0.5) - 2.0 * at(s);
                assert!(
                    bend.abs() < 0.025,
                    "{node}: a bump of {bend} at {s} along, {lane} across"
                );
                s += 0.1;
            }
        }
        found += 1;
    }
    assert!(found >= 20, "{found} Ys");
}

/// What `share` of the values lie under.
fn at_share(mut of: Vec<f32>, share: f32) -> f32 {
    of.sort_by(f32::total_cmp);
    of[((of.len() - 1) as f32 * share) as usize]
}

/// A road running through a junction doesn't bump where another joins it: at 50 km/h the
/// ground lifts a car (m/s²) little more there than away from it, on the main roads all but
/// not at all.
#[test]
fn a_through_road_doesnt_bump_where_others_join() {
    let terrain = smooth_gerach();
    let all = bumps(&terrain);
    let of = |class: RoadClass, share: f32| {
        at_share(
            all.iter()
                .filter(|b| b.class <= class)
                .map(|b| b.near * V2)
                .collect(),
            share,
        )
    };
    for (class, median, most) in [
        (RoadClass::Tertiary, 0.5, 2.5),
        (RoadClass::LivingStreet, 0.6, 4.0),
        (RoadClass::Other, 0.8, 5.5),
    ] {
        let (middle, high) = (of(class, 0.5), of(class, 0.95));
        assert!(
            middle < median,
            "{class:?}: half of the junctions bump by {middle}"
        );
        assert!(
            high < most,
            "{class:?}: a twentieth of the junctions bump by {high}"
        );
    }
    for (p, most) in [
        (Vec2::new(383.5, 2647.3), 1.0),
        (Vec2::new(411.1, 2645.0), 1.0),
        (Vec2::new(-2908.9, -2222.9), 4.5),
    ] {
        let bump = all.iter().find(|b| b.at.distance(p) < 1.0).unwrap();
        assert!(bump.near * V2 < most, "{p}: {}", bump.near * V2);
    }
}

/// The sidewalks go on round the corners: no steps from one strip to the next, none sunk
/// into the ground or standing off it.
#[test]
fn sidewalks_go_on_smoothly_round_corners() {
    let terrain = smooth_gerach();
    let (own, steps) = along_sidewalks(&terrain);
    let turns: Vec<f32> = own.iter().map(|o| o.0).collect();
    assert!(at_share(turns, 0.999) < 0.15);
    let steps = |share: f32| at_share(steps.iter().map(|s| s.0).collect(), share);
    assert!(steps(0.9) < 0.04, "{}", steps(0.9));
    assert!(steps(0.95) < 0.08, "{}", steps(0.95));
}

/// Gerach without its surfaces' small unevenness.
fn smooth_gerach() -> Terrain {
    let mut terrain = Terrain::baked();
    for road in terrain.roads.iter_mut() {
        road.waves = Waves::default();
        road.features.clear();
    }
    terrain
}

/// The through road's middle and lanes metre by metre past the junctions near the places
/// (`SMOOTH_SPOTS="x,z;…"`): how high, how steep, and what the ground is made of there.
#[test]
#[ignore]
fn along_the_through_road() {
    let terrain = map();
    let meetings = meetings(&terrain);
    for spot in std::env::var("SMOOTH_SPOTS").unwrap().split(';') {
        let v: Vec<f32> = spot.split(',').map(|v| v.parse().unwrap()).collect();
        let p = Vec2::new(v[0], v[1]);
        let near = (meetings.iter()).filter(|(_, t)| arms(&terrain, t).len() >= 3);
        let (at, there) = near
            .min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)))
            .unwrap();
        let arms = arms(&terrain, there);
        println!("== {at}");
        for a in &arms {
            let road = &terrain.roads[a.road];
            let way = out_along(&terrain, *a, 8.0);
            println!(
                "  arm road {} from {} of {} step {} {:?} {:?} width {:.1} oneway {} bridge {} joints {:?} crown {:.3} heading {:.0}",
                a.road,
                a.at,
                road.points.len(),
                a.step,
                road.class,
                road.kind,
                road.width,
                road.oneway,
                road.bridge,
                road.joints,
                road.crown,
                (way[way.len() - 1] - way[0]).to_angle().to_degrees()
            );
        }
        for a in &arms {
            let road = &terrain.roads[a.road];
            print!("  road {} from {}:", a.road, a.at);
            let mut i = a.at as isize;
            while i >= 0
                && (i as usize) < road.points.len()
                && (road.along[i as usize] - road.along[a.at]).abs() < 16.0
            {
                let k = i as usize;
                let l = road.lies[k];
                print!(
                    " {:.2}/{:.2}/{}/{}/{}",
                    road.heights[k],
                    terrain
                        .ground(road.points[k].x, road.points[k].y, road.heights[k] + 0.3)
                        .height,
                    l.bank,
                    l.crown,
                    l.share
                );
                i += a.step;
            }
            println!();
        }
        let Some((a, b)) = through(&terrain, &arms) else {
            continue;
        };
        for (a, b) in [(arms[a], arms[b]), (arms[b], arms[a])] {
            let mut line = out_along(&terrain, a, 16.0);
            line.reverse();
            line.extend(&out_along(&terrain, b, 16.0)[1..]);
            let width = terrain.roads[a.road].width.min(terrain.roads[b.road].width);
            print!(
                "  lane {} to {} (bend m/s² at 50 km/h, signed distance; height):",
                a.road, b.road
            );
            for (k, (q, bend)) in bend(&terrain, &beside(&line, width / 4.0))
                .into_iter()
                .enumerate()
            {
                if k % 2 == 0 {
                    print!(
                        " {:.1}:{:.1}:{:.2}",
                        q.distance(*at),
                        bend * V2,
                        terrain.ground(q.x, q.y, f32::INFINITY).height
                    );
                }
            }
            println!();
        }
    }
}

/// The sidewalks' ends near the places (`SMOOTH_SPOTS`): each point's place, height, and the
/// height of the ground just off its kerb.
#[test]
#[ignore]
fn sidewalks_near() {
    let terrain = map();
    for spot in std::env::var("SMOOTH_SPOTS").unwrap().split(';') {
        let v: Vec<f32> = spot.split(',').map(|v| v.parse().unwrap()).collect();
        let p = Vec2::new(v[0], v[1]);
        println!("== {p}");
        for (r, road) in terrain.roads.iter().enumerate().filter(|(_, r)| r.raised) {
            let kerb = |i: usize| {
                let n = road.points.len();
                let ahead = (road.points[(i + 1).min(n - 1)] - road.points[i.saturating_sub(1)])
                    .normalize_or_zero();
                road.points[i] - ahead.perp() * (road.width / 2.0 + 0.15)
            };
            let near: Vec<String> = (0..road.points.len())
                .filter(|&i| road.points[i].distance(p) < 9.0)
                .map(|i| {
                    let k = kerb(i);
                    format!(
                        "{i}:({:.1},{:.1}):{:.2}/{:.2}",
                        road.points[i].x,
                        road.points[i].y,
                        road.heights[i],
                        terrain.ground(k.x, k.y, f32::INFINITY).height
                    )
                })
                .collect();
            if !near.is_empty() {
                println!(
                    "  strip {r} of {} width {:.1}: {}",
                    road.points.len(),
                    road.width,
                    near.join(" ")
                );
            }
        }
    }
}
