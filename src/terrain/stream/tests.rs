//! A streamed map against the whole one: Gerach split, every chunk answering as the whole
//! map with its group and those round it here; damaged files; sizes and memory.

use crate::maths;
use std::sync::LazyLock;

use super::*;

/// Gerach as the server reads it (`Terrain::baked`: every group here, its obstacles
/// made), and split (once for the tests).
pub(crate) fn gerach() -> &'static (Terrain, Split) {
    static GERACH: LazyLock<(Terrain, Split)> = LazyLock::new(|| {
        let terrain = Terrain::baked();
        let split = (Terrain::baked_whole().split()).expect("Gerach splits");
        (terrain, split)
    });
    &GERACH
}

/// The road for cars from Baunach's middle to Breitengüßbach's (map x, z, each put on the
/// nearest road for cars), a point a metre or so: the streamed drive's route and the
/// car step's cost drive's (`sim::handling`).
pub(crate) fn baunach_to_breitengussbach(terrain: &Terrain) -> Vec<Vec2> {
    let snap = |p: Vec2| {
        (terrain.roads.iter())
            .filter(|road| road.for_cars())
            .flat_map(|road| road.points.iter().copied())
            .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
            .unwrap()
    };
    let via = [
        snap(Vec2::new(645.0, 2572.0)),
        snap(Vec2::new(2600.0, 4360.0)),
    ];
    let line = (crate::events::routes::Roads::new(terrain).route(&via, false, &[]))
        .unwrap()
        .line;
    // A point a metre or so, for the test's driver.
    let mut path = vec![line[0]];
    for pair in line.windows(2) {
        let steps = (pair[0].distance(pair[1]).ceil() as usize).max(1);
        path.extend((1..=steps).map(|k| pair[0].lerp(pair[1], k as f32 / steps as f32)));
    }
    path
}

/// Gerach read whole (`Terrain::parse_whole`) with its obstacles (`obstacles::build`): what
/// every map was before maps were read into groups, which the map in groups must answer as.
fn gerach_whole() -> &'static Terrain {
    static WHOLE: LazyLock<Terrain> = LazyLock::new(|| {
        let mut whole = Terrain::baked_whole();
        whole.obstacles = crate::obstacles::build(&whole);
        whole
    });
    &WHOLE
}

/// Gerach's groups' files by group.
fn files(split: &Split) -> BTreeMap<(u32, u32), &[u8]> {
    (split.groups.iter())
        .map(|(g, file)| ((g.x, g.y), file.as_slice()))
        .collect()
}

/// A streamed Gerach with the groups `want` says here (from its files).
pub(crate) fn streamed(want: impl Fn(UVec2) -> bool) -> Terrain {
    let (_, split) = gerach();
    let mut terrain = Terrain::from_layer(&split.layer).expect("the layer reads");
    let files: Vec<&[u8]> = (split.groups.iter())
        .filter(|(g, _)| want(*g))
        .map(|(_, file)| file.as_slice())
        .collect();
    terrain.add_groups(&files).expect("the groups read");
    terrain
}

/// A batch of groups: those that came, those that went.
pub(crate) type Batch = (Vec<UVec2>, Vec<UVec2>);

/// Groups of `pool` coming and going in a made-up order (`seed`), from none here: per
/// batch some of those not here come (now and then one here comes again, replaced) and
/// some here go. The batches (what came, what went) and the groups here at the end.
pub(crate) fn comings_and_goings(
    pool: &[UVec2],
    batches: usize,
    seed: u64,
) -> (Vec<Batch>, Vec<UVec2>) {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut roll = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n.max(1)
    };
    let mut here: Vec<UVec2> = Vec::new();
    let mut out = Vec::new();
    for _ in 0..batches {
        let mut came: Vec<UVec2> = (pool.iter())
            .filter(|g| !here.contains(g))
            .filter(|_| roll(3) != 0)
            .copied()
            .collect();
        let went: Vec<UVec2> = (here.iter()).filter(|_| roll(3) == 0).copied().collect();
        if let Some(&again) = here.iter().find(|g| !went.contains(g) && roll(4) == 0) {
            came.push(again);
        }
        here.retain(|g| !went.contains(g));
        for g in &came {
            if !here.contains(g) {
                here.push(*g);
            }
        }
        out.push((came, went));
    }
    here.sort_unstable_by_key(|g| (g.y, g.x));
    (out, here)
}

/// Gerach's files of `groups`.
pub(crate) fn group_files(groups: &[UVec2]) -> Vec<&'static [u8]> {
    let (_, split) = gerach();
    (groups.iter())
        .map(|g| {
            let (_, file) = (split.groups.iter())
                .find(|(h, _)| h == g)
                .expect("a group");
            file.as_slice()
        })
        .collect()
}

/// Whether two grounds are the same to the bit.
fn same_ground(a: Ground, b: Ground) -> bool {
    a.height.to_bits() == b.height.to_bits()
        && a.normal.to_array().map(f32::to_bits) == b.normal.to_array().map(f32::to_bits)
        && a.surface == b.surface
}

fn bits(b: &Upright) -> [u32; 7] {
    [
        b.center.x, b.center.y, b.half.x, b.half.y, b.bottom, b.top, b.angle,
    ]
    .map(f32::to_bits)
}

/// The obstacles reaching within `reach` of `p`, in order, as bits.
fn obstacles_near(terrain: &Terrain, p: Vec2, reach: f32) -> Vec<[u32; 7]> {
    (terrain.obstacles.near(p, reach))
        .filter(|b| {
            let (sin, cos) = maths::sin_cos(b.angle);
            let r = Vec2::new(
                b.half.x * cos.abs() + b.half.y * sin.abs(),
                b.half.x * sin.abs() + b.half.y * cos.abs(),
            );
            (b.center - p).abs().cmple(r + reach).all()
        })
        .map(bits)
        .collect()
}

/// Checks chunk `index` of `part` against `whole`: its heights, splits, classes, tint and
/// lake; the ground, surface, roads, water and obstacles at points all over it; the road
/// grid's cells. None of it may need a chunk that isn't here.
fn check_chunk(whole: &Terrain, part: &Terrain, index: usize) {
    let ((), missed) = watch_missing(|| {
        let (a, b) = (whole.chunk(index).unwrap(), part.chunk(index).unwrap());
        let n = whole.chunk_cells;
        assert_eq!((a.index, a.step), (b.index, b.step));
        for lz in 0..=n {
            for lx in 0..=n {
                let (ha, hb) = (a.height(lx, lz, n), b.height(lx, lz, n));
                assert_eq!(ha.to_bits(), hb.to_bits(), "chunk {index} at ({lx}, {lz})");
            }
        }
        assert!(
            a.splits == b.splits
                && a.classes == b.classes
                && a.tint == b.tint
                && a.village == b.village
                && a.borders == b.borders
                && a.edgings == b.edgings
        );
        match (whole.lakes[index].as_deref(), part.lakes[index].as_deref()) {
            (None, None) => {}
            (Some(a), Some(b)) => {
                let bits =
                    |l: &water::LakeChunk| l.levels.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
                assert!(
                    bits(a) == bits(b) && a.shore == b.shore,
                    "chunk {index}'s lake"
                );
            }
            _ => panic!("chunk {index}'s lake"),
        }
        // The road grid's cells over it.
        let grid = (&whole.road_grid, &part.road_grid);
        let (lo, hi) = whole.chunk_bounds(index);
        let (c0, c1) = (grid.0.cell(lo + 0.01), grid.0.cell(hi - 0.01));
        for cz in c0.1..=c1.1 {
            for cx in c0.0..=c1.0 {
                assert!(
                    grid.0.at(cx, cz).eq(grid.1.at(cx, cz)),
                    "chunk {index}'s road grid"
                );
            }
        }
        // Points all over it (a lattice not aligned with the grid's cells).
        let mut seed = index as u32;
        let mut jitter = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32
        };
        let step = 3.7;
        let steps = ((hi.x - lo.x) / step) as usize;
        for j in 0..steps {
            for i in 0..steps {
                let p = lo + Vec2::new(i as f32 + jitter(), j as f32 + jitter()) * step;
                let g = whole.ground(p.x, p.y, f32::NEG_INFINITY);
                for y in [
                    f32::NEG_INFINITY,
                    f32::INFINITY,
                    g.height + 0.4,
                    g.height + 6.0,
                ] {
                    assert!(
                        same_ground(whole.ground(p.x, p.y, y), part.ground(p.x, p.y, y)),
                        "the ground at {p} for {y}"
                    );
                }
                let (sa, sb) = (whole.sample(p.x, p.y), part.sample(p.x, p.y));
                assert_eq!(sa.0.to_bits(), sb.0.to_bits(), "sample at {p}");
                assert_eq!(whole.land_class(p.x, p.y), part.land_class(p.x, p.y));
                assert_eq!(
                    whole.drawn_land(p.x, p.y).to_bits(),
                    part.drawn_land(p.x, p.y).to_bits()
                );
                assert_eq!(
                    whole.road_clearance(p, 2.0).to_bits(),
                    part.road_clearance(p, 2.0).to_bits()
                );
                let (ea, eb) = (whole.road_edge(p, 6.0), part.road_edge(p, 6.0));
                assert!(
                    ea.0.to_bits() == eb.0.to_bits() && ea.1 == eb.1,
                    "road edge at {p}"
                );
                assert_eq!(
                    whole.wading(p.x, p.y, g.height).to_bits(),
                    part.wading(p.x, p.y, g.height).to_bits(),
                    "wading at {p}"
                );
                if (i + j) % 3 == 0 {
                    assert_eq!(
                        obstacles_near(whole, p, 4.0),
                        obstacles_near(part, p, 4.0),
                        "obstacles near {p} (chunk {index})"
                    );
                }
            }
        }
    });
    assert!(!missed, "chunk {index} needed a chunk that isn't here");
}

/// A map read whole (`Terrain::parse`: split in memory, every group here) is its split's
/// groups all read from their files: the same chunks, lists, road grid, obstacles' tiles,
/// edge barricades and the rest of the streamed state. And it answers as the map read
/// whole did before maps were read into groups (`parse_whole`, its obstacles in one tile):
/// every chunk to the bit (`check_chunk`), every obstacle the same in the same order, the
/// same things in its lists, parked cars' spots and edge barricades.
#[test]
fn a_map_read_whole_is_its_groups_all_here() {
    let (groups, split) = gerach();
    let whole = gerach_whole();
    // As its split's files, all here.
    let mut files = Terrain::from_layer(&split.layer).unwrap();
    let all: Vec<&[u8]> = split.groups.iter().map(|(_, f)| f.as_slice()).collect();
    files.add_groups(&all).unwrap();
    assert_eq!(files.groups_here(), groups.groups_here());
    assert_eq!(files.layout.table, groups.layout.table);
    let indices = |t: &Terrain| t.chunks.iter().map(|c| c.index).collect::<Vec<_>>();
    assert_eq!(indices(&files), indices(groups));
    let (a, b) = (
        files.stream.as_ref().unwrap(),
        groups.stream.as_ref().unwrap(),
    );
    assert_eq!(a.ids, b.ids);
    assert!(a.steps == b.steps && a.nearest == b.nearest && a.totals == b.totals);
    assert_eq!(a.edge_low.to_bits(), b.edge_low.to_bits());
    assert_eq!(a.reach.to_bits(), b.reach.to_bits());
    assert!(a.road_bounds == b.road_bounds && a.barricades == b.barricades);
    assert!((a.groups.keys()).eq(b.groups.keys()));
    for ((index, ga), gb) in a.groups.iter().zip(b.groups.values()) {
        let boxes = |b: &Boxed| {
            b.tile
                .boxes()
                .map(|(k, b)| (k, bits(b)))
                .collect::<Vec<_>>()
        };
        let (ba, bb) = (&a.boxes[index], &b.boxes[index]);
        assert!(boxes(ba) == boxes(bb), "group {index}'s obstacles");
        assert_eq!(ba.partial, bb.partial);
        assert_eq!(ga.lakes.len(), gb.lakes.len());
    }
    assert!((a.boxes.keys()).eq(b.boxes.keys()));
    assert!(*files.road_grid == *groups.road_grid, "the road grid");
    assert_eq!(files.power.supports, groups.power.supports);
    // As the map read whole: its lists' things in the same places, every chunk, the
    // obstacles, the parked cars' spots, the barricades.
    let counts = |t: &Terrain| {
        [
            t.buildings.len(),
            t.shapes.len(),
            t.fences.len(),
            t.plants.len(),
            t.things.len(),
            t.lanterns.len(),
            t.drives.len(),
            t.gates.len(),
        ]
    };
    assert_eq!(counts(groups), counts(whole));
    assert!(
        b.ids
            .iter()
            .all(|ids| (ids.iter()).enumerate().all(|(k, &id)| id as usize == k))
    );
    assert!(
        (groups.buildings.iter().zip(whole.buildings.iter()))
            .all(|(a, b)| a.id == b.id && a.outline == b.outline && a.shape == b.shape)
    );
    assert!((groups.plants.iter().zip(whole.plants.iter())).all(|(a, b)| a.at == b.at));
    assert!(*groups.things == *whole.things && *groups.lanterns == *whole.lanterns);
    assert!(*groups.gates == *whole.gates);
    assert_eq!(groups.power.supports, whole.power.supports);
    for index in (0..whole.chunk_count()).filter(|&i| whole.has_chunk(i)) {
        check_chunk(whole, groups, index);
    }
    let keyed = |t: &Terrain| {
        (t.obstacles.keyed().into_iter())
            .map(|(k, b)| (k, bits(b)))
            .collect::<Vec<_>>()
    };
    assert!(keyed(groups) == keyed(whole), "the obstacles");
    assert_eq!(groups.edge_barricades(), whole.edge_barricades());
    assert_eq!(
        crate::traffic::parked::spots(groups, &groups.obstacles),
        crate::traffic::parked::spots(whole, &whole.obstacles)
    );
}

/// Every chunk of Gerach answers on the streamed map as on the whole one, with its group
/// and the groups round it here: the map is taken in windows of 6 × 6 groups, each
/// window's inner 4 × 4 checked (so every group is inner in one window; the windows'
/// groups are added and evicted as they move, which checks eviction too).
#[test]
fn every_chunk_of_gerach_answers_as_on_the_whole_map() {
    let (whole, split) = gerach();
    let files = files(split);
    let size = whole.group_count();
    let mut part = Terrain::from_layer(&split.layer).unwrap();
    let mut checked = 0;
    for wz in (0..size.y).step_by(4) {
        for wx in (0..size.x).step_by(4) {
            // The window: the inner groups and one round them.
            let window = |g: UVec2| {
                let (x, z) = (g.x as i64 - wx as i64, g.y as i64 - wz as i64);
                (-1..=4).contains(&x) && (-1..=4).contains(&z)
            };
            for g in part.groups_here() {
                if !window(g) {
                    part.evict_group(g);
                }
            }
            let here: Vec<UVec2> = part.groups_here();
            let new: Vec<&[u8]> = (files.iter())
                .filter(|((x, z), _)| {
                    window(UVec2::new(*x, *z)) && !here.contains(&UVec2::new(*x, *z))
                })
                .map(|(_, f)| *f)
                .collect();
            if new.is_empty() && here.is_empty() {
                continue;
            }
            part.add_groups(&new).unwrap();
            for gz in wz..(wz + 4).min(size.y) {
                for gx in wx..(wx + 4).min(size.x) {
                    for index in part.group_chunks(UVec2::new(gx, gz)) {
                        check_chunk(whole, &part, index);
                        checked += 1;
                    }
                }
            }
        }
    }
    let on_map = (0..whole.chunk_count())
        .filter(|&i| whole.has_chunk(i))
        .count();
    assert_eq!(checked, on_map);
}

/// Groups coming and going in any order, a few at a time and some evicted on the way
/// (each change only puts together what changed: the groups' road grid blocks and
/// obstacle tiles), leave the map as the same groups all at once: the chunks, lists,
/// road grid and obstacles the same, and the chunks inside answering as the whole map's
/// (`check_chunk`). Round a few spots of every kind (the village, the motorway, the
/// map's edge).
#[test]
fn groups_coming_and_going_in_any_order_are_as_all_at_once() {
    let (whole, split) = gerach();
    let files = files(split);
    let mut seed = 0x2545_f491_u32;
    let mut random = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % n
    };
    let spots = [
        whole.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0,
        Vec2::new(11000.0, -8900.0),
        Vec2::new(3489.0, -76.0),
    ];
    for spot in spots {
        let mut wanted: Vec<UVec2> = (whole.groups_near(spot, 500.0).into_iter())
            .filter(|g| files.contains_key(&(g.x, g.y)))
            .collect();
        let mut part = Terrain::from_layer(&split.layer).unwrap();
        // In a random order, up to three at a time; now and then one here evicted (and
        // wanted again later).
        while !wanted.is_empty() {
            let mut batch = Vec::new();
            for _ in 0..=random(3) {
                if !wanted.is_empty() {
                    batch.push(wanted.swap_remove(random(wanted.len())));
                }
            }
            let here = part.groups_here();
            let evict: Vec<UVec2> = match random(3) {
                0 if !here.is_empty() => vec![here[random(here.len())]],
                _ => Vec::new(),
            };
            wanted.extend(&evict);
            let add: Vec<&[u8]> = batch.iter().map(|g| files[&(g.x, g.y)]).collect();
            part.change_groups(&add, &evict).unwrap();
        }
        let here = part.groups_here();
        let all: Vec<&[u8]> = here.iter().map(|g| files[&(g.x, g.y)]).collect();
        let mut once = Terrain::from_layer(&split.layer).unwrap();
        once.add_groups(&all).unwrap();
        assert_eq!(once.groups_here(), here);
        assert_eq!(part.layout.table, once.layout.table);
        let indices = |t: &Terrain| t.chunks.iter().map(|c| c.index).collect::<Vec<_>>();
        assert_eq!(indices(&part), indices(&once));
        let (a, b) = (part.stream.as_ref().unwrap(), once.stream.as_ref().unwrap());
        assert_eq!(a.ids, b.ids, "the lists round {spot}");
        assert!(
            *part.road_grid == *once.road_grid,
            "the road grid round {spot}"
        );
        let boxes = |t: &Terrain| {
            let mut all: Vec<(Key, [u32; 7])> = (t.obstacles.tiles().iter())
                .flat_map(|tile| tile.boxes().map(|(k, b)| (k, bits(b))))
                .collect();
            all.sort_unstable();
            all.dedup();
            all
        };
        assert_eq!(boxes(&part), boxes(&once), "the obstacles round {spot}");
        // The chunks whose groups round them are here answer as the whole map's.
        let mut checked = 0;
        for &g in &here {
            let round = (g.x.saturating_sub(1)..=g.x + 1)
                .flat_map(|x| (g.y.saturating_sub(1)..=g.y + 1).map(move |z| UVec2::new(x, z)))
                .all(|h| part.group_here(h) || whole.group_chunks(h).is_empty());
            if round {
                for index in whole.group_chunks(g) {
                    check_chunk(whole, &part, index);
                    checked += 1;
                }
            }
        }
        assert!(checked > 0, "round {spot}");
    }
}

/// The game's way with collision boxes (`net::map_stream`): groups go into the map
/// without them (`Changing::elsewhere`), the chunks' builder makes them on its own copy of
/// the map (told the same files, asked through the same messages, `ToWorker::Boxes`,
/// handed back as arrays) and they're put in (`Terrain::put_boxes`). Each tile the
/// builder makes is the one the main thread makes of the same groups (`group_boxes`), to
/// the bit, its grid too; with every group's put in, the map's boxes are those of the
/// groups all made here (`Changing::new`, what this replaced), by key and to the bit,
/// and the boxes near any point come in the same order. Groups come and go in a random
/// order round a few spots, as in `groups_coming_and_going_in_any_order_are_as_all_at_once`.
#[test]
fn the_builders_collision_boxes_are_the_maps_own() {
    use crate::scenery::worker::{BoxesMade, Builders, Reply, ToWorker};
    let (whole, split) = gerach();
    let files = files(split);
    let mut seed = 0x1b87_3593_u32;
    let mut random = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % n
    };
    let spots = [
        whole.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0,
        Vec2::new(3489.0, -76.0),
    ];
    let parts = |tile: &Tile| {
        let p = tile.parts();
        let floats = [
            p.origin.x, p.origin.y, p.cell, p.lo.x, p.lo.y, p.hi.x, p.hi.y,
        ];
        (
            p.keys,
            p.boxes.iter().map(bits).collect::<Vec<_>>(),
            floats.map(f32::to_bits),
            (p.columns, p.rows, p.starts, p.items),
        )
    };
    let union = |t: &Terrain| {
        (t.obstacles.keyed().into_iter())
            .map(|(k, b)| (k, bits(b)))
            .collect::<Vec<_>>()
    };
    for spot in spots {
        let builders = Builders::in_place();
        builders.tell(&ToWorker::Layer(split.layer.clone()));
        let mut wanted: Vec<UVec2> = (whole.groups_near(spot, 500.0).into_iter())
            .filter(|g| files.contains_key(&(g.x, g.y)))
            .collect();
        let mut here = Terrain::from_layer(&split.layer).unwrap();
        let mut game = Terrain::from_layer(&split.layer).unwrap();
        let mut batches = 0;
        while !wanted.is_empty() {
            let mut batch = Vec::new();
            for _ in 0..=random(3) {
                if !wanted.is_empty() {
                    batch.push(wanted.swap_remove(random(wanted.len())));
                }
            }
            let now = game.groups_here();
            let evict: Vec<UVec2> = match random(3) {
                0 if !now.is_empty() => vec![now[random(now.len())]],
                _ => Vec::new(),
            };
            wanted.extend(&evict);
            let add: Vec<&[u8]> = batch.iter().map(|g| files[&(g.x, g.y)]).collect();
            here.change_groups(&add, &evict).unwrap();
            // The game's: a copy changed, the boxes kept of the map as it was.
            let mut changed = game.clone();
            let mut changing = Changing::elsewhere(&evict);
            while changing.step(&mut changed, &add).is_none() {}
            changed.keep_boxes_of(&game);
            game = changed;
            builders.tell(&ToWorker::Groups {
                revision: game.revision(),
                files: add.iter().map(|f| f.to_vec()).collect(),
                evict,
            });
            // Asked for every group not current (now and then only some: the rest
            // stay partial or missing until a later batch).
            let ask: Vec<UVec2> = (game.groups_here().into_iter())
                .filter(|&g| !game.boxes_current(g) && random(4) != 0)
                .collect();
            builders.tell(&ToWorker::Boxes {
                revision: game.revision(),
                groups: ask.clone(),
            });
            let Some(Ok(Some(BoxesMade {
                revision,
                made,
                missed,
            }))) = builders.reply(Reply::Boxes).map(|b| BoxesMade::read(&b))
            else {
                panic!("no boxes from the builder");
            };
            assert!(missed.is_empty() && made.len() == ask.len());
            assert_eq!(revision, game.revision());
            for (g, partial, tile) in made {
                let tile = Tile::from_parts(tile).unwrap();
                let (own, own_partial) = here.group_boxes(g).unwrap();
                assert!(parts(&tile) == parts(&own), "group {g}'s tile round {spot}");
                assert_eq!(partial, own_partial);
                assert!(game.put_boxes(g, Arc::new(tile), partial, revision));
            }
            game.gather_obstacles();
            batches += 1;
        }
        // Every group's made: the boxes are the map's own made here.
        let ask: Vec<UVec2> = (game.groups_here().into_iter())
            .filter(|&g| !game.boxes_current(g))
            .collect();
        builders.tell(&ToWorker::Boxes {
            revision: game.revision(),
            groups: ask,
        });
        if let Some(Ok(Some(BoxesMade { revision, made, .. }))) =
            builders.reply(Reply::Boxes).map(|b| BoxesMade::read(&b))
        {
            for (g, partial, tile) in made {
                let tile = Arc::new(Tile::from_parts(tile).unwrap());
                assert!(game.put_boxes(g, tile, partial, revision));
            }
        }
        game.gather_obstacles();
        assert!(game.groups_here().iter().all(|&g| game.boxes_current(g)));
        assert!(union(&game) == union(&here), "the obstacles round {spot}");
        for k in 0..200 {
            let p = spot + Vec2::from_angle(k as f32 * 2.4) * (k as f32 * 2.0);
            assert_eq!(obstacles_near(&game, p, 6.0), obstacles_near(&here, p, 6.0));
        }
        assert!(batches > 3, "{batches} batches round {spot}");
    }
}

/// The layer carries what the game needs of the whole map beyond the chunks here, as the
/// whole map has it (`Overview`): with no group here, the map view's image and houses,
/// the tall things, the churches, the traffic lights and the parking spots are the whole
/// map's, and so are the power lines' wires, to the bit.
#[test]
fn the_layer_carries_what_the_game_needs_of_the_whole_map() {
    let (whole, split) = gerach();
    let part = Terrain::from_layer(&split.layer).unwrap();
    let overview = part.overview().unwrap();
    let of_whole = Overview::of(whole);
    assert!(overview.image == of_whole.image, "the map view's image");
    assert_eq!(overview.image, crate::map::image_bytes(whole));
    assert_eq!(crate::map::houses(&part), crate::map::houses(whole));
    assert_eq!(
        crate::things::tall::list(&part),
        crate::things::tall::list(whole)
    );
    assert_eq!(
        crate::audio::ambience::churches(&part),
        crate::audio::ambience::churches(whole)
    );
    assert_eq!(overview.signals, of_whole.signals);
    assert_eq!(overview.spots, of_whole.spots);
    for span in whole.power.spans.iter() {
        let bits = |t: &Terrain| {
            (crate::things::wires::wires(t, span).iter())
                .map(|w| [w.a.to_array(), w.b.to_array()].map(|p| p.map(f32::to_bits)))
                .collect::<Vec<_>>()
        };
        assert_eq!(bits(&part), bits(whole), "{span:?}'s wires");
    }
    let o = &of_whole;
    println!(
        "{} houses, {} tall things, {} churches, {} light heads ({} signalled junctions), {} \
         parking spots",
        o.houses.len(),
        o.tall.len(),
        o.churches.len(),
        o.signals.heads.len(),
        o.signals.lights.len(),
        o.spots.len()
    );
    assert!(o.tall.len() > 10 && o.churches.len() > 3 && o.spots.len() > 100);
    assert!(o.signals.heads.iter().any(|h| h.of.is_some()));
}

/// A map's split is its own: the split of a streamed map is refused, and a group of
/// another map isn't taken.
#[test]
fn a_group_of_another_map_is_refused() {
    let file = miniz_oxide::deflate::compress_to_vec_zlib(
        &crate::terrain::file::tests::tiny_map_with_everything(),
        1,
    );
    let tiny = Terrain::parse_whole(&file).unwrap();
    let split = tiny.split().unwrap();
    let mut part = Terrain::from_layer(&split.layer).unwrap();
    assert!(part.split().is_err());
    assert!(Terrain::parse(&file).unwrap().split().is_err());
    let (_, gerach) = gerach();
    assert!(part.add_group(&gerach.groups[0].1).is_err());
    assert!(part.groups_here().is_empty());
    assert_eq!(part.add_group(&split.groups[0].1).unwrap(), UVec2::ZERO);
}

/// Reads a layer's content (inflated) and the groups' as a game would: the layer, the
/// groups, a query at every chunk's middle.
fn read_streamed(layer: &[u8], groups: &[Vec<u8>]) -> Result<(), String> {
    let compress = |c: &[u8]| miniz_oxide::deflate::compress_to_vec_zlib(c, 1);
    let mut terrain = Terrain::from_layer(&compress(layer))?;
    for group in groups {
        terrain.add_group(&compress(group))?;
    }
    for index in 0..terrain.chunk_count() {
        let (lo, hi) = terrain.chunk_bounds(index);
        let p = (lo + hi) / 2.0;
        terrain.ground(p.x, p.y, 0.0);
        terrain.obstacles.near(p, 10.0).count();
    }
    Ok(())
}

/// Damaged in every byte in turn (and cut short anywhere), a layer or a group is an
/// error or reads (a value changed within reason), never a panic.
#[test]
fn damaged_layer_and_group_files_are_errors() {
    let file = miniz_oxide::deflate::compress_to_vec_zlib(
        &crate::terrain::file::tests::tiny_map_with_everything(),
        1,
    );
    let split = Terrain::parse_whole(&file).unwrap().split().unwrap();
    let inflate = |f: &[u8]| miniz_oxide::inflate::decompress_to_vec_zlib(f).unwrap();
    let layer = inflate(&split.layer);
    let group = inflate(&split.groups[0].1);
    read_streamed(&layer, std::slice::from_ref(&group)).unwrap();
    // Damaged as files: cut short, or not zlib at all.
    for length in 0..split.layer.len() {
        assert!(Terrain::from_layer(&split.layer[..length]).is_err());
    }
    let mut part = Terrain::from_layer(&split.layer).unwrap();
    for length in 0..split.groups[0].1.len() {
        assert!(part.add_group(&split.groups[0].1[..length]).is_err());
    }
    assert!(part.groups_here().is_empty());
    let damage = |content: &[u8]| -> Vec<Vec<u8>> {
        let mut tries: Vec<Vec<u8>> = (0..content.len()).map(|n| content[..n].to_vec()).collect();
        for i in 0..content.len() {
            for value in [0, 1, 0x7f, 0x80, 0xff, content[i] ^ 1, content[i] ^ 0x40] {
                let mut damaged = content.to_vec();
                damaged[i] = value;
                tries.push(damaged);
            }
        }
        tries
    };
    let mut panics = Vec::new();
    let mut errors = 0;
    for (k, layer) in damage(&layer).iter().enumerate() {
        match std::panic::catch_unwind(|| read_streamed(layer, std::slice::from_ref(&group))) {
            Ok(Ok(())) => {}
            Ok(Err(_)) => errors += 1,
            Err(_) => panics.push(("layer", k)),
        }
    }
    for (k, group) in damage(&group).iter().enumerate() {
        match std::panic::catch_unwind(|| read_streamed(&layer, std::slice::from_ref(group))) {
            Ok(Ok(())) => {}
            Ok(Err(_)) => errors += 1,
            Err(_) => panics.push(("group", k)),
        }
    }
    assert!(panics.is_empty(), "{} panicked: {panics:?}", panics.len());
    assert!(errors > 1000, "{errors} errors");
}

/// Gerach's split's files and what a streamed Gerach holds: the groups' sizes (count,
/// median, largest, all together), the layer's, and the memory with the groups round a
/// spot here (about 220 chunks) against the whole map's, and their times. Run alone:
/// `cargo test --profile release-dev stream_sizes -- --ignored --nocapture`.
#[test]
#[ignore]
fn stream_sizes() {
    use crate::terrain::memory::{line, measure, mib};
    let whole = Terrain::baked_whole();
    let (split, took) = measure(|| whole.split().unwrap());
    line("Terrain::split", &took);
    let mut sizes: Vec<usize> = split.groups.iter().map(|(_, f)| f.len()).collect();
    sizes.sort_unstable();
    let total: usize = sizes.iter().sum();
    let kb = |b: usize| b as f64 / 1000.0;
    println!(
        "groups: {}, median {:.1} KB, largest {:.1} KB, together {:.2} MiB; the layer {:.2} MiB",
        sizes.len(),
        kb(sizes[sizes.len() / 2]),
        kb(sizes[sizes.len() - 1]),
        mib(total as isize),
        mib(split.layer.len() as isize),
    );
    let inflated = |f: &[u8]| {
        miniz_oxide::inflate::decompress_to_vec_zlib(f)
            .unwrap()
            .len()
    };
    println!(
        "inflated: the layer {:.2} MiB, the groups {:.2} MiB",
        mib(inflated(&split.layer) as isize),
        mib(split.groups.iter().map(|(_, f)| inflated(f)).sum::<usize>() as isize)
    );
    let mut out = write::Out::default();
    let mut on = whole.clone();
    on.obstacles = crate::obstacles::build(&on);
    Overview::of(&on).write(&mut out, crate::map::image_size(&on));
    println!(
        "  of the layer the overview: {:.2} MiB inflated, {:.2} MiB compressed alone",
        mib(out.0.len() as isize),
        mib(miniz_oxide::deflate::compress_to_vec_zlib(&out.0, 8).len() as isize)
    );
    // The groups round the default spawn: at least 220 chunks (the view's reach and a
    // margin).
    let spawn = whole.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
    let chunks_of = |near: &[UVec2]| {
        near.iter()
            .map(|&g| whole.group_chunks(g).len())
            .sum::<usize>()
    };
    let radius = (1..)
        .map(|k| k as f32 * 25.0)
        .find(|&r| chunks_of(&whole.groups_near(spawn, r)) >= 220)
        .unwrap();
    let near = whole.groups_near(spawn, radius);
    let chunks = chunks_of(&near);
    let (layer, took) = measure(|| Terrain::from_layer(&split.layer).unwrap());
    line("Terrain::from_layer (no group)", &took);
    drop(layer);
    let files: Vec<&[u8]> = (split.groups.iter())
        .filter(|(g, _)| near.contains(g))
        .map(|(_, f)| f.as_slice())
        .collect();
    let (mut part, took) = measure(|| {
        let mut part = Terrain::from_layer(&split.layer).unwrap();
        part.add_groups(&files).unwrap();
        part
    });
    line(
        &format!("streamed, {} groups ({chunks} chunks) here", files.len()),
        &took,
    );
    println!("  {} obstacles", part.obstacles.len());
    let one = (split.groups.iter())
        .find(|(g, _)| !near.contains(g))
        .map(|(_, f)| f.as_slice())
        .unwrap();
    let (_, took) = measure(|| part.add_group(one).unwrap());
    line("add_group (one more)", &took);
    let g = part.groups_here()[0];
    let (_, took) = measure(|| part.evict_group(g));
    line("evict_group", &took);
    drop(part);
    drop(split);
    let (whole, took) = measure(|| Terrain::parse(BAKED).unwrap());
    line(
        "the whole map: parse (into its groups, obstacles made)",
        &took,
    );
    println!("  {} obstacles", whole.obstacles.len());
}

/// What groups coming and going cost, step by step (`Changing`; the web takes them a few
/// a frame, natively they run on a thread one after another): with the groups within the
/// eviction ring of the spawn here (the most there are), ten more come one at a time while
/// as many go, and each
/// step's mean and longest are printed (one thread, natively; the web's about 1.5–2.5
/// times). Run alone: `cargo test --profile release-dev change_costs -- --ignored
/// --nocapture`.
#[test]
#[ignore]
fn change_costs() {
    let (whole, split) = gerach();
    let spawn = whole.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0].0;
    let load = crate::net::map_stream::EVICT;
    let near = whole.groups_near(spawn, load);
    let file = |g: UVec2| {
        (split.groups.iter())
            .find(|(h, _)| *h == g)
            .map(|(_, f)| f.as_slice())
    };
    let files: Vec<&[u8]> = near.iter().filter_map(|&g| file(g)).collect();
    let mut part = Terrain::from_layer(&split.layer).unwrap();
    part.add_groups(&files).unwrap();
    println!(
        "{} groups here, {} obstacles",
        near.len(),
        part.obstacles.len()
    );
    // Along a line away from the spawn: a group comes, the farthest goes.
    let mut times: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    let mut batches = Vec::new();
    for g in ring_again(whole, spawn, load, &near, &file) {
        let here = part.groups_here();
        let far = (here.iter())
            .copied()
            .max_by(|a, b| {
                let d = |h: UVec2| part.group_bounds(h).0.distance(spawn);
                d(*a).total_cmp(&d(*b))
            })
            .unwrap();
        let mut changing = Changing::new(&[far]);
        let files = [file(g).unwrap()];
        let start = std::time::Instant::now();
        loop {
            let stage = format!("{:?}", changing.stage);
            let name = stage.split('(').next().unwrap().to_string();
            let t = std::time::Instant::now();
            let done = changing.step(&mut part, &files);
            times
                .entry(name)
                .or_default()
                .push(t.elapsed().as_secs_f32());
            if let Some(done) = done {
                done.unwrap();
                break;
            }
        }
        batches.push(start.elapsed().as_secs_f32());
    }
    for (stage, t) in &times {
        let mean = t.iter().sum::<f32>() / t.len() as f32;
        let most = t.iter().copied().fold(0.0, f32::max);
        println!(
            "{stage:<10} {:>5.2} ms mean, {:>5.2} ms the longest",
            mean * 1e3,
            most * 1e3
        );
    }
    let mean = batches.iter().sum::<f32>() / batches.len() as f32;
    println!(
        "a batch of one group (and one gone): {:.1} ms together",
        mean * 1e3
    );
    // The game's (`Changing::elsewhere`): the same batches without the boxes, then each
    // group's boxes made (the builder's work), handed over (a tile's parts out and back)
    // and put in (`put_boxes`, `gather_obstacles`: the main thread's).
    let mut game = Terrain::from_layer(&split.layer).unwrap();
    game.add_groups(&files).unwrap();
    let (mut steps, mut batches) = (Vec::new(), Vec::new());
    let (mut made, mut handed, mut put) = (Vec::new(), Vec::new(), Vec::new());
    for g in ring_again(whole, spawn, load, &near, &file) {
        let here = game.groups_here();
        let far = (here.iter())
            .copied()
            .max_by(|a, b| {
                let d = |h: UVec2| game.group_bounds(h).0.distance(spawn);
                d(*a).total_cmp(&d(*b))
            })
            .unwrap();
        let mut changing = Changing::elsewhere(&[far]);
        let files = [file(g).unwrap()];
        let start = std::time::Instant::now();
        loop {
            let t = std::time::Instant::now();
            let done = changing.step(&mut game, &files);
            steps.push(t.elapsed().as_secs_f32());
            if let Some(done) = done {
                done.unwrap();
                break;
            }
        }
        batches.push(start.elapsed().as_secs_f32());
        let t = std::time::Instant::now();
        let (tile, partial) = game.group_boxes(g).unwrap();
        made.push(t.elapsed().as_secs_f32());
        let t = std::time::Instant::now();
        let tile = Tile::from_parts(tile.parts()).unwrap();
        handed.push(t.elapsed().as_secs_f32());
        let t = std::time::Instant::now();
        let revision = game.revision();
        game.put_boxes(g, Arc::new(tile), partial, revision);
        game.gather_obstacles();
        put.push(t.elapsed().as_secs_f32());
    }
    let ms = |t: &[f32]| {
        let mean = t.iter().sum::<f32>() / t.len() as f32;
        let most = t.iter().copied().fold(0.0, f32::max);
        format!("{:.2} ms mean, {:.2} the longest", mean * 1e3, most * 1e3)
    };
    println!(
        "the game's (boxes made elsewhere): a batch of one {}; a step {}; a group's boxes \
         made {}, handed over {}, put in {}",
        ms(&batches),
        ms(&steps),
        ms(&made),
        ms(&handed),
        ms(&put)
    );
}

/// The groups `change_costs` brings, one by one: the next ring out from `spawn`.
fn ring_again<'a>(
    whole: &Terrain,
    spawn: Vec2,
    load: f32,
    near: &[UVec2],
    file: &impl Fn(UVec2) -> Option<&'a [u8]>,
) -> Vec<UVec2> {
    (whole.groups_near(spawn, load + 800.0).into_iter())
        .filter(|g| !near.contains(g) && file(*g).is_some())
        .take(10)
        .collect()
}

/// Where a group's obstacles' time goes where guard rails are many (the groups with the
/// most guard rail pieces, each streamed with those round it): all of them
/// (`Making::more`), the fences' alone (`obstacles::each`), of those the pieces cut and
/// kept for the group, the ground at their ends, and the tile made of the group's boxes.
#[test]
#[ignore]
fn guard_rail_costs() {
    use crate::fences::FenceKind;
    use crate::obstacles::Which;
    use std::time::Instant;
    let whole = Terrain::baked();
    let mut count: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for (i, fence) in whole.fences.iter().enumerate() {
        if fence.kind == FenceKind::GuardRail {
            for piece in crate::fences::pieces(fence, i) {
                let g = whole.group_of_chunk(whole.chunk_at((piece.a + piece.b) / 2.0));
                *count.entry((g.x, g.y)).or_default() += 1;
            }
        }
    }
    let mut ranked: Vec<(usize, (u32, u32))> = count.into_iter().map(|(g, n)| (n, g)).collect();
    ranked.sort_unstable_by(|a, b| b.cmp(a));
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
    for &(rails, (gx, gy)) in ranked.iter().take(5) {
        let g = UVec2::new(gx, gy);
        let terrain = streamed(|h| h.x.abs_diff(g.x) <= 1 && h.y.abs_diff(g.y) <= 1);
        let index = g.y * terrain.group_count().x + g.x;
        let making = terrain.making(index);
        let fences = making.fences.clone();
        let t = Instant::now();
        let mut all = terrain.making(index);
        while !all.more(&terrain, f32::INFINITY) {}
        let (boxes, _) = all.boxes();
        let t_all = ms(t);
        let which = Which::Group {
            group: g,
            buildings: &[],
            fences: &fences,
            lanterns: &[],
            things: &[],
            chunks: &[],
            forest: None,
        };
        let t = Instant::now();
        let mut fence_boxes = 0;
        crate::obstacles::each(&terrain, &which, &mut |_, _| fence_boxes += 1);
        let t_fences = ms(t);
        let t = Instant::now();
        let mut pieces = Vec::new();
        for &i in &fences {
            let fence = &terrain.fences[i];
            for piece in crate::fences::pieces(fence, i) {
                let wide = fence.thickness().max(crate::fences::SOLID);
                let (lo, hi) = (piece.a.min(piece.b) - wide, piece.a.max(piece.b) + wide);
                if terrain.reaches_group(lo, hi, g) {
                    pieces.push(piece);
                }
            }
        }
        let t_pieces = ms(t);
        let t = Instant::now();
        let mut sum = 0.0;
        for piece in &pieces {
            sum += terrain.sample(piece.a.x, piece.a.y).0 + terrain.sample(piece.b.x, piece.b.y).0;
        }
        let t_ground = ms(t);
        // Of a lookup, what finding the land's triangle and the road grid's segments
        // near takes (the rest is working out each segment's road there).
        let t = Instant::now();
        let mut near = 0;
        for piece in &pieces {
            sum += terrain.land(piece.a.x, piece.a.y).0 + terrain.land(piece.b.x, piece.b.y).0;
            near +=
                terrain.road_grid.near(piece.a).count() + terrain.road_grid.near(piece.b).count();
        }
        let t_land = ms(t);
        let n = boxes.len();
        let t = Instant::now();
        let tile = crate::obstacles::tile(boxes);
        let t_tile = ms(t);
        std::hint::black_box(tile);
        let lookups = (2 * pieces.len()).max(1) as f64;
        println!(
            "group {g}: {rails} guard rail pieces, {} fences; all {n} boxes {t_all:.2} ms; \
             fences {fence_boxes} boxes {t_fences:.2} ms (pieces cut and kept {t_pieces:.2}, \
             the ground at both ends of each {t_ground:.2}, {:.0} ns a lookup, of it the land \
             and the road grid {t_land:.2}, {:.1} segments near); tile {t_tile:.2} ms \
             ({sum:.0})",
            fences.len(),
            t_ground * 1e6 / lookups,
            near as f64 / lookups,
        );
    }
}
