//! A streamed map against the whole one: Gerach split, every chunk answering as the whole
//! map with its group and those round it here; damaged files; sizes and memory.

use std::sync::LazyLock;

use super::*;

/// Gerach with its obstacles, and split (once for the tests).
pub(crate) fn gerach() -> &'static (Terrain, Split) {
    static GERACH: LazyLock<(Terrain, Split)> = LazyLock::new(|| {
        let mut terrain = Terrain::baked();
        terrain.obstacles = crate::obstacles::build(&terrain);
        let split = terrain.split().expect("Gerach splits");
        (terrain, split)
    });
    &GERACH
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
            let (sin, cos) = b.angle.sin_cos();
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
        assert!(a.splits == b.splits && a.classes == b.classes && a.tint == b.tint);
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
    let tiny = Terrain::parse(&file).unwrap();
    let split = tiny.split().unwrap();
    let mut part = Terrain::from_layer(&split.layer).unwrap();
    assert!(part.split().is_err());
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
    let split = Terrain::parse(&file).unwrap().split().unwrap();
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
    let whole = Terrain::baked();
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
    // margin, "The first sketch of streaming" in `docs/world-detail.md`).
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
    println!("  {} obstacles", part.obstacles.boxes.len());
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
    let (whole, took) = measure(|| {
        let mut whole = Terrain::parse(BAKED).unwrap();
        whole.obstacles = crate::obstacles::build(&whole);
        whole
    });
    line("the whole map: parse and obstacles", &took);
    println!("  {} obstacles", whole.obstacles.boxes.len());
}
