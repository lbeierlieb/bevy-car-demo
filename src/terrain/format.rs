//! What the bake (`tools/bake`) and the game must agree on, defined once: the bake
//! includes this file by `#[path]` (as `src/osm.rs`), so it depends on nothing (no
//! crate, no other file of the game). Lengths are `f64` as the bake computes; the game's
//! constants are these as `f32` (`lanes.rs`, `water.rs`).

/// Land use classes, a byte per cell of the terrain file (0 is unmapped, drawn as grass).
pub mod class {
    pub const RESIDENTIAL: u8 = 1;
    /// Four colours of fields (2..=5), chosen per field: ripe grain, stubble, ploughed,
    /// green crop.
    pub const FARMLAND: u8 = 2;
    pub const STUBBLE: u8 = 3;
    pub const PLOUGHED: u8 = 4;
    pub const GREEN_CROP: u8 = 5;
    pub const MEADOW: u8 = 6;
    pub const SCRUB: u8 = 7;
    pub const FOREST: u8 = 8;
    /// Lakes.
    pub const WATER: u8 = 9;
    pub const PAVED: u8 = 10;
    /// A front garden's lawn, and a farm's gravel yard (the bake's `gardens.rs`).
    pub const LAWN: u8 = 11;
    pub const YARD: u8 = 12;
}

/// The motorway's cross-section (m): the bake sets the carriageways' widths by it, the
/// game lays its lanes out by it (`lanes.rs`).
pub mod motorway {
    /// The left edge strip, beside the left lane.
    pub const STRIP: f64 = 0.75;
    /// The left lane's width, and the others'.
    pub const FIRST_LANE: f64 = 3.5;
    pub const LANE: f64 = 3.75;
    /// The hard shoulder.
    pub const SHOULDER: f64 = 2.5;
}

/// Waterways' beds, as the bake carves them and the game finds the water over them
/// (`water.rs`).
pub mod water {
    /// The deepest any water gets (m).
    pub const MAX_DEPTH: f64 = 0.5;
    /// A ditch's depth (m), the least a waterway has.
    pub const LEAST_DEPTH: f64 = 0.25;
    /// Banks rise this much per metre at most (a car crawling out in first climbs it).
    pub const BANK: f64 = 0.12;

    /// A waterway's bed by its mapped width, the same sums in the bake's `f64`
    /// (`bed_f64`) and the game's `f32` (`bed_f32`).
    macro_rules! bed {
        ($module:ident, $t:ty) => {
            pub mod $module {
                use super::{BANK, LEAST_DEPTH, MAX_DEPTH};

                /// A waterway's depth from its mapped width: a ditch (0.8 m)
                /// `LEAST_DEPTH`, a river (6 m) `MAX_DEPTH`.
                pub fn depth(width: $t) -> $t {
                    let (least, most) = (LEAST_DEPTH as $t, MAX_DEPTH as $t);
                    (least + (width - 0.8) / (6.0 - 0.8) * (most - least)).clamp(least, most)
                }

                /// Half the width of a waterway's flat bottom (m).
                pub fn bottom(width: $t) -> $t {
                    (width / 2.0).max(0.5)
                }

                /// How far from its centre line a waterway's bed reaches (m): its bottom,
                /// then its bank.
                pub fn reach(width: $t) -> $t {
                    bottom(width) + depth(width) / BANK as $t
                }
            }
        };
    }
    bed!(bed_f64, f64);
    bed!(bed_f32, f32);
}

/// How far the distance to the map's edge looks, in chunks (the game's
/// `grid::distance_out`, the bake's `Chunks::distance_out`).
pub const LOOK: i32 = 2;

/// The things in the gardens (the bake's `things.rs` places them, the game's `things.rs`
/// draws them and makes them solid): their kinds as the file numbers them, and each
/// kind's solid box and the room it takes (m).
pub mod thing {
    /// A patio table with chairs and a parasol.
    pub const PATIO: u8 = 0;
    pub const SHED: u8 = 1;
    /// A garden trampoline, 3.2 m across.
    pub const TRAMPOLINE: u8 = 2;
    pub const SWING: u8 = 3;
    /// A raised vegetable bed.
    pub const BED: u8 = 4;
    /// A rotary washing line.
    pub const WASHING_LINE: u8 = 5;
    pub const FIREWOOD: u8 = 6;
    /// A bush along a hedge.
    pub const BUSH: u8 = 7;
    /// Two wheelie bins (each 0.6 wide, 0.75 deep, 1.05 high).
    pub const BINS: u8 = 8;
    pub const LETTERBOX: u8 = 9;
    /// A round hay bale.
    pub const HAY: u8 = 10;
    pub const TRAILER: u8 = 11;
    pub const MANURE: u8 = 12;
    pub const KINDS: usize = 13;
    /// Per kind, its solid box: half its length (along its axis), half its width, its
    /// height.
    pub const BOX: [[f64; 3]; KINDS] = [
        [1.1, 1.1, 2.3],
        [1.3, 1.0, 2.3],
        [1.6, 1.6, 0.9],
        [1.6, 0.9, 2.0],
        [1.2, 0.6, 0.35],
        [0.1, 0.1, 1.8],
        [1.2, 0.35, 1.2],
        [0.7, 0.7, 1.3],
        [0.63, 0.38, 1.05],
        [0.2, 0.2, 1.2],
        [0.75, 0.75, 1.3],
        [2.2, 1.1, 1.4],
        [2.0, 1.5, 1.1],
    ];
    /// Per kind, how far what's drawn reaches from its middle (m): the room it keeps.
    pub const REACH: [f64; KINDS] = [
        1.6, 1.7, 1.7, 1.9, 1.4, 1.5, 1.3, 1.0, 0.75, 0.3, 0.8, 2.5, 2.5,
    ];
}
