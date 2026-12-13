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

/// The map's placed things, one list for every kind (the bake places them, the game's
/// `things.rs` draws them and makes them solid): the things in the gardens (the bake's
/// `things.rs`) and the objects from OSM by the roads and in the country (the bake's
/// `wayside.rs`). Their kinds as the file numbers them, each kind's solid box, the room
/// it takes (m) and how many looks (variants) it has. A later kind is added at the end:
/// a number, a line in `BOX`, `REACH` and `VARIANTS` each, its drawing in the game.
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
    /// The kinds below this are the gardens'.
    pub const GARDEN: usize = 13;
    /// A wayside cross (`historic=wayside_cross`, `man_made=cross`): variants 0 sandstone
    /// with a Corpus, 1 wood under a small roof, 2 an iron cross on a sandstone base.
    pub const CROSS: u8 = 13;
    /// A wayside shrine (`historic=wayside_shrine`): variants 0 a sandstone Bildstock (a
    /// pillar with a niche), 1 a wooden Marterl (a post with a roofed box).
    pub const SHRINE: u8 = 14;
    /// A small chapel-like shrine (a hashed share of the shrines, where it fits).
    pub const CHAPEL: u8 = 15;
    /// A memorial (`historic=memorial`): variants 0 a stone, 1 a stele, 2 an obelisk,
    /// 3 a statue on a plinth.
    pub const MEMORIAL: u8 = 16;
    /// A war memorial: a stepped plinth with a stele; variants 0 a cross on it, 1 a
    /// statue.
    pub const WAR_MEMORIAL: u8 = 17;
    /// A bus stop's sign: the "H" on a pole with a timetable box.
    pub const BUS_SIGN: u8 = 18;
    /// A bus shelter: variants by bits, 1 wooden (else glass and steel), 2 a bench in it.
    pub const BUS_SHELTER: u8 = 19;
    /// A bench by a bus stop without a shelter.
    pub const BENCH: u8 = 20;
    /// A hunting stand (`amenity=hunting_stand`), its height the seat's: variants 0 an
    /// open high seat, 1 a covered one (a cabin).
    pub const HUNTING_STAND: u8 = 21;
    /// The kinds from this on are the tall things and the power's (the bake's `tall.rs`).
    pub const TALL: usize = 22;
    /// A free-standing square steel lattice mast or tower (`man_made=mast|tower`, of
    /// lattice construction).
    pub const LATTICE_MAST: u8 = 22;
    /// A tubular mast: variants 0 a radio mast (antennas at its top), 1 an advertising
    /// pylon (a panel at its top).
    pub const MAST: u8 = 23;
    /// A concrete telecommunication tower: a shaft with antenna platforms.
    pub const TELECOM_TOWER: u8 = 24;
    /// An observation tower: a timber frame with stairs and a roofed platform.
    pub const OBSERVATION_TOWER: u8 = 25;
    /// A free-standing bell tower.
    pub const BELL_TOWER: u8 = 26;
    /// A flagpole: variants by its flag, 0 Bavaria's, 1 Germany's, 2 Franconia's.
    pub const FLAGPOLE: u8 = 27;
    /// A small transformer station (`power=substation`): a kiosk, variants 0 concrete
    /// with a flat roof, 1 rendered with a gabled roof.
    pub const KIOSK: u8 = 28;
    /// An old transformer tower ("Turmstation"): variants 0 brick, 1 rendered.
    pub const TRANSFORMER_TOWER: u8 = 29;
    /// A substation yard's transformer.
    pub const TRANSFORMER: u8 = 30;
    /// A substation yard's gantry: a steel portal across its axis.
    pub const GANTRY: u8 = 31;
    /// A wind turbine, its height the hub's; its variant is its rotor's diameter in
    /// units of `ROTOR_STEP` (m).
    pub const TURBINE: u8 = 32;
    pub const KINDS: usize = 33;
    /// A turbine's variant counts its rotor's diameter in steps of this (m).
    pub const ROTOR_STEP: f64 = 2.0;
    /// Per kind, its solid box: half its length (along its axis), half its width, its
    /// height (the height the file gives each thing may differ: a hunting stand's).
    /// Things with a front (crosses, shrines, memorials, bus stops' pieces, hunting
    /// stands) face their axis's perpendicular to the left (the game's `perp`, towards
    /// +z for an axis along +x).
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
        [0.3, 0.25, 3.0],
        [0.3, 0.3, 2.6],
        [1.2, 1.0, 3.6],
        [0.45, 0.35, 1.6],
        [1.1, 0.8, 3.0],
        [0.08, 0.08, 2.7],
        [1.7, 0.75, 2.5],
        [0.9, 0.3, 0.85],
        [0.9, 0.9, 4.0],
        [1.6, 1.6, 40.0],
        [0.5, 0.5, 30.0],
        [2.6, 2.6, 60.0],
        [2.5, 2.5, 20.0],
        [1.6, 1.6, 12.0],
        [0.12, 0.12, 8.0],
        [1.5, 1.2, 2.8],
        [1.6, 1.6, 10.0],
        [2.2, 1.6, 4.0],
        [5.0, 0.5, 10.0],
        [3.2, 3.2, 140.0],
    ];
    /// Per kind, how far what's drawn reaches from its middle (m): the room it keeps.
    pub const REACH: [f64; KINDS] = [
        1.6, 1.7, 1.7, 1.9, 1.4, 1.5, 1.3, 1.0, 0.75, 0.3, 0.8, 2.5, 2.5, 0.6, 0.6, 1.8, 0.7, 1.5,
        0.3, 2.0, 1.0, 1.6, 2.4, 1.5, 4.0, 3.0, 2.2, 1.5, 2.0, 2.2, 3.0, 5.5, 4.5,
    ];
    /// Per kind, how many looks it has: a thing's variant is below this.
    pub const VARIANTS: [u8; KINDS] = [
        1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 3, 2, 1, 4, 2, 1, 4, 1, 2, 1, 2, 1, 1, 1, 3, 2, 2,
        1, 1, 128,
    ];
    /// The tallest any thing may be (m): a file's heights are checked against it.
    pub const TALLEST: f64 = 300.0;
}
