//! What the map takes in memory, measured (tests only): a counting allocator over the
//! system's (counting only while a measurement runs, so other tests pay one load per
//! allocation; also how many allocations and their bytes, a `realloc` one of its new size), and the ignored `map_memory`, which prints what reading Gerach's file and
//! what's built from it hold and their peaks, and how long each takes. Run it alone:
//! `cargo test --profile release-dev map_memory -- --ignored --nocapture`.

use std::alloc::{GlobalAlloc, Layout as Alloc, System};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};

use super::*;

struct Counting;

static ON: AtomicBool = AtomicBool::new(false);
static NOW: AtomicIsize = AtomicIsize::new(0);
static PEAK: AtomicIsize = AtomicIsize::new(0);
static ALLOCS: AtomicIsize = AtomicIsize::new(0);
static ALLOCATED: AtomicIsize = AtomicIsize::new(0);

fn count(change: isize) {
    if ON.load(Relaxed) {
        let now = NOW.fetch_add(change, Relaxed) + change;
        PEAK.fetch_max(now, Relaxed);
    }
}

/// An allocation (or a `realloc`) of `size` bytes.
fn allocated(size: usize) {
    if ON.load(Relaxed) {
        ALLOCS.fetch_add(1, Relaxed);
        ALLOCATED.fetch_add(size as isize, Relaxed);
    }
}

// SAFETY: every call goes on to the system's allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Alloc) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            count(layout.size() as isize);
            allocated(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Alloc) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            count(layout.size() as isize);
            allocated(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Alloc) {
        unsafe { System.dealloc(p, layout) };
        count(-(layout.size() as isize));
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Alloc, size: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, layout, size) };
        if !q.is_null() {
            count(size as isize - layout.size() as isize);
            allocated(size);
        }
        q
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// What a measured call took: the heap it left held, its peak over where it began
/// (bytes), its allocations and their bytes, and its time (s).
pub(crate) struct Took {
    pub held: isize,
    pub peak: isize,
    pub allocs: isize,
    pub allocated: isize,
    pub seconds: f64,
}

/// Runs `f`, counting what it allocates (only one measurement at a time; other threads'
/// allocations meanwhile count too).
pub(crate) fn measure<T>(f: impl FnOnce() -> T) -> (T, Took) {
    NOW.store(0, Relaxed);
    PEAK.store(0, Relaxed);
    ALLOCS.store(0, Relaxed);
    ALLOCATED.store(0, Relaxed);
    ON.store(true, Relaxed);
    let start = std::time::Instant::now();
    let value = f();
    let seconds = start.elapsed().as_secs_f64();
    ON.store(false, Relaxed);
    let took = Took {
        held: NOW.load(Relaxed),
        peak: PEAK.load(Relaxed),
        allocs: ALLOCS.load(Relaxed),
        allocated: ALLOCATED.load(Relaxed),
        seconds,
    };
    (value, took)
}

pub(crate) fn mib(bytes: isize) -> f64 {
    bytes as f64 / (1 << 20) as f64
}

/// One line of the table: what, its heap held and peak (MiB), its time.
pub(crate) fn line(what: &str, took: &Took) {
    println!(
        "{what:<40} {:>8.1} MiB held {:>8.1} MiB peak {:>8.3} s",
        mib(took.held),
        mib(took.peak),
        took.seconds
    );
}

/// The heap a terrain's parts hold (bytes, by their capacities).
fn parts(terrain: &Terrain) -> Vec<(&'static str, usize)> {
    use std::mem::size_of_val as size;
    let chunks = &terrain.chunks;
    let sum = |f: &dyn Fn(&Chunk) -> usize| chunks.iter().map(|c| f(c)).sum::<usize>();
    let lakes = terrain.lakes.iter().flatten();
    vec![
        ("chunks: heights", sum(&|c| c.heights.memory())),
        ("chunks: classes", sum(&|c| c.classes.capacity())),
        ("chunks: tint", sum(&|c| c.tint.capacity() * 2)),
        ("chunks: splits", sum(&|c| c.splits.capacity() * 8)),
        (
            "chunks: the list",
            chunks.capacity() * size_of::<std::sync::Arc<Chunk>>()
                + chunks.len() * (size_of::<Chunk>() + 16),
        ),
        (
            "lakes",
            lakes
                .map(|l| l.levels.capacity() * 4 + l.shore.capacity() + 48)
                .sum::<usize>()
                + size(&terrain.lakes[..]),
        ),
        ("road grid", terrain.road_grid.memory()),
    ]
}

/// Prints what Gerach's map takes in memory: reading the file whole (held, the peak, by
/// part), putting it into its groups (`Terrain::parse` is both: the groups' things and
/// obstacles' tiles by part), then what the game builds from it (the road network, the
/// scenery's parts, the map view's image).
#[test]
#[ignore]
fn map_memory() {
    let (inflated, took) = measure(|| {
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(BAKED, usize::MAX).unwrap()
    });
    line("the file inflated whole (parse never is)", &took);
    drop(inflated);
    let (terrain, took) = measure(|| Terrain::parse_whole(BAKED).unwrap());
    line("Terrain::parse_whole", &took);
    let mut rest = took.held;
    for (what, bytes) in parts(&terrain) {
        println!("  {what:<38} {:>8.1} MiB", mib(bytes as isize));
        rest -= bytes as isize;
    }
    println!(
        "  {:<38} {:>8.1} MiB",
        "the rest (roads, buildings …)",
        mib(rest)
    );
    let mut total = took.held;
    let (grid, took) = measure(|| RoadGrid::new(&terrain.roads, &terrain.corners, &terrain.layout));
    line("  the road grid alone", &took);
    drop(grid);
    let (obstacles, took) = measure(|| crate::obstacles::build(&terrain));
    line("  (obstacles::build, all in one tile)", &took);
    drop(obstacles);
    let (terrain, took) = measure(|| terrain.into_groups().unwrap());
    line("into_groups (Terrain::parse's rest)", &took);
    total += took.held;
    let (tiles, boxes, groups) = terrain.tiles_memory();
    println!(
        "  of it the obstacles' tiles             {:>8.1} MiB ({boxes} boxes in {groups} \
         tiles, {} once each)",
        mib(tiles as isize),
        terrain.obstacles.keyed().len()
    );
    println!(
        "  of it the road grid                    {:>8.1} MiB; the lists' places {:.1} MiB",
        mib(terrain.road_grid.memory() as isize),
        mib(terrain.ids_memory() as isize)
    );
    let (network, took) = measure(|| crate::traffic::network::Network::new(&terrain));
    line("Network::new", &took);
    total += took.held;
    drop(network);
    total += crate::scenery::parts_memory(&terrain);
    total += crate::map::image_memory(&terrain);
    println!(
        "{:<40} {:>8.1} MiB",
        "the map's data in the running game",
        mib(total)
    );
    // The dedicated server drops the tint once the map is loaded.
    let mut terrain = terrain;
    let ((), took) = measure(|| terrain.drop_tint());
    line("the server's Terrain::drop_tint", &took);
}

/// Prints how long `Terrain::ground` takes along the roads and over the map, and a sum of
/// its answers (unchanged by a change that keeps every answer).
#[test]
#[ignore]
fn ground_cost() {
    let t = Terrain::parse(BAKED).unwrap();
    // Points along the roads (where cars drive) and spread over the map.
    let mut pts = Vec::new();
    for road in t.roads.iter() {
        for p in road.points.iter().step_by(3) {
            pts.push(*p + Vec2::new(0.7, -0.4));
        }
    }
    let (lo, hi) = t.bounds();
    for i in 0..400_000u32 {
        let h = |k: u32| (k.wrapping_mul(2_654_435_761) >> 8) as f32 / (1u32 << 24) as f32;
        pts.push(lo + (hi - lo) * Vec2::new(h(i), h(i ^ 0x5555_5555)));
    }
    let mut best = f64::MAX;
    let mut sum = 0.0f64;
    for _ in 0..5 {
        let start = std::time::Instant::now();
        for p in &pts {
            let g = t.ground(p.x, p.y, 1000.0);
            sum += g.height as f64 + g.normal.y as f64;
        }
        best = best.min(start.elapsed().as_secs_f64());
    }
    println!(
        "ground: {} points, best {:.3} s, {:.0} ns each (sum {sum})",
        pts.len(),
        best,
        best * 1e9 / pts.len() as f64
    );
}
