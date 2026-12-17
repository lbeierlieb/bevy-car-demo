//! Counting the heap's allocations (the `allocs` feature, which `profile` brings; never
//! in a packaged build): a global allocator over the system's that counts allocations,
//! frees and bytes, and `AllocsPlugin` (the game only), which takes the counts a frame
//! and logs every `WINDOW` frames the allocations and bytes a frame (mean, median, p99,
//! most) and the bytes held ("ALLOCS …" warning lines; on the web in the browser's
//! console). With `profile` they're also Tracy plots a frame, and
//! `CAR_SIM_TRACY_ALLOCS=depth` hands every allocation with its call stack (that many
//! frames deep) to Tracy (its Memory window: where they come from; slow). Every thread counts (the render world's, the
//! tasks'), in the frame it falls in; a `realloc` counts as a free and an allocation.
//!
//! Recipe: "Measuring a drive" in the `screenshots` skill's `recipes.md`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use bevy::prelude::*;

/// The counter (not in tests: `terrain::memory` has its own there).
struct Counting;

static ALLOCS: AtomicU64 = AtomicU64::new(0);
static FREES: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static FREED: AtomicU64 = AtomicU64::new(0);

fn alloc_counted(size: usize) {
    ALLOCS.fetch_add(1, Relaxed);
    BYTES.fetch_add(size as u64, Relaxed);
}

fn free_counted(size: usize) {
    FREES.fetch_add(1, Relaxed);
    FREED.fetch_add(size as u64, Relaxed);
}

/// Tracy's allocation events with call stacks, if `CAR_SIM_TRACY_ALLOCS` says how deep
/// (read with the C library's `getenv` at the first allocation: reading it the standard
/// library's way allocates).
#[cfg(feature = "profile")]
mod tracy {
    use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

    /// -1: not read yet; 0: off; else the call stacks' depth.
    static DEPTH: AtomicI32 = AtomicI32::new(-1);

    unsafe extern "C" {
        fn getenv(name: *const std::ffi::c_char) -> *const std::ffi::c_char;
    }

    fn depth() -> i32 {
        let depth = DEPTH.load(Relaxed);
        if depth >= 0 {
            return depth;
        }
        // SAFETY: a C string, and nothing sets the environment while the game runs.
        let value = unsafe { getenv(c"CAR_SIM_TRACY_ALLOCS".as_ptr()) };
        let depth = if value.is_null() {
            0
        } else {
            // SAFETY: `getenv` gives a C string.
            let value = unsafe { std::ffi::CStr::from_ptr(value) };
            value
                .to_str()
                .ok()
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0)
                .clamp(0, 62)
        };
        DEPTH.store(depth, Relaxed);
        depth
    }

    pub fn alloc(p: *mut u8, size: usize) {
        let depth = depth();
        if depth > 0 {
            // SAFETY: Tracy takes any pointer and size.
            unsafe { tracy_client_sys::___tracy_emit_memory_alloc_callstack(p.cast(), size, depth) }
        }
    }

    pub fn free(p: *mut u8) {
        let depth = depth();
        if depth > 0 {
            // SAFETY: as `alloc`.
            unsafe { tracy_client_sys::___tracy_emit_memory_free_callstack(p.cast(), depth) }
        }
    }
}

// SAFETY: every call goes on to the system's allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            alloc_counted(layout.size());
            #[cfg(feature = "profile")]
            tracy::alloc(p, layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            alloc_counted(layout.size());
            #[cfg(feature = "profile")]
            tracy::alloc(p, layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        #[cfg(feature = "profile")]
        tracy::free(p);
        unsafe { System.dealloc(p, layout) };
        free_counted(layout.size());
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        #[cfg(feature = "profile")]
        tracy::free(p);
        let q = unsafe { System.realloc(p, layout, size) };
        if q.is_null() {
            #[cfg(feature = "profile")]
            tracy::alloc(p, layout.size());
        } else {
            // A move: the old block freed, a new one allocated.
            free_counted(layout.size());
            alloc_counted(size);
            #[cfg(feature = "profile")]
            tracy::alloc(q, size);
        }
        q
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The counts so far: allocations, frees, bytes allocated, bytes freed.
fn counts() -> [u64; 4] {
    [
        ALLOCS.load(Relaxed),
        FREES.load(Relaxed),
        BYTES.load(Relaxed),
        FREED.load(Relaxed),
    ]
}

/// Frames a log line covers.
const WINDOW: usize = 120;

/// Takes the counts a frame and logs them (see the module's head).
pub struct AllocsPlugin;

impl Plugin for AllocsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Last, count_frame);
    }
}

/// The frames of the current window: the counts where the last frame ended, then each
/// frame's allocations and bytes (kept, so counting allocates nothing).
#[derive(Default)]
struct Window {
    last: Option<[u64; 4]>,
    first: u32,
    allocs: Vec<u64>,
    bytes: Vec<u64>,
}

fn count_frame(mut window: Local<Window>, frames: Res<bevy::diagnostic::FrameCount>) {
    let now = counts();
    let Some(last) = window.last.replace(now) else {
        window.first = frames.0;
        window.allocs.reserve(WINDOW);
        window.bytes.reserve(WINDOW);
        return;
    };
    let allocs = now[0] - last[0];
    let bytes = now[2] - last[2];
    let live = now[2].saturating_sub(now[3]);
    #[cfg(feature = "profile")]
    plot(allocs, now[1] - last[1], bytes, live);
    window.allocs.push(allocs);
    window.bytes.push(bytes);
    if window.allocs.len() < WINDOW {
        return;
    }
    let first = window.first;
    let Window { allocs, bytes, .. } = &mut *window;
    let (a_mean, a_median, a_p99, a_most) = spread(allocs);
    let (b_mean, b_median, b_p99, b_most) = spread(bytes);
    // (A warning: the screenshots pass on only those.)
    warn!(
        "ALLOCS frames {first}-{}: allocations a frame mean {a_mean:.0} median {a_median} p99 \
         {a_p99} most {a_most}; KiB a frame mean {:.1} median {:.1} p99 {:.1} most {:.1}; \
         held {:.1} MiB",
        frames.0,
        b_mean / 1024.0,
        b_median as f64 / 1024.0,
        b_p99 as f64 / 1024.0,
        b_most as f64 / 1024.0,
        live as f64 / (1 << 20) as f64,
    );
    allocs.clear();
    bytes.clear();
    window.first = frames.0 + 1;
}

/// The mean, median, p99 and most of a window's values (sorts them).
fn spread(values: &mut [u64]) -> (f64, u64, u64, u64) {
    let mean = values.iter().sum::<u64>() as f64 / values.len() as f64;
    values.sort_unstable();
    let at = |share: usize| values[(values.len() * share / 100).min(values.len() - 1)];
    (mean, at(50), at(99), values[values.len() - 1])
}

/// Tracy's plots of a frame's counts.
#[cfg(feature = "profile")]
fn plot(allocs: u64, frees: u64, bytes: u64, live: u64) {
    use std::ffi::CStr;
    use tracy_client_sys::*;
    const PLOTS: [(&CStr, i32); 4] = [
        (c"allocations a frame", 0),
        (c"frees a frame", 0),
        (c"bytes allocated a frame", 1),
        (c"bytes held", 1),
    ];
    static CONFIGURED: std::sync::Once = std::sync::Once::new();
    // SAFETY: static C strings; the formats are Tracy's (number, memory).
    unsafe {
        CONFIGURED.call_once(|| {
            for (name, format) in PLOTS {
                ___tracy_emit_plot_config(name.as_ptr(), format, 1, 0, 0);
            }
        });
        for ((name, _), value) in PLOTS.iter().zip([allocs, frees, bytes, live]) {
            ___tracy_emit_plot(name.as_ptr(), value as f64);
        }
    }
}
