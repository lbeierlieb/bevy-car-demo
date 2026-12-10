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
}

/// How far the distance to the map's edge looks, in chunks (the game's
/// `grid::distance_out`, the bake's `Chunks::distance_out`).
pub const LOOK: i32 = 2;
