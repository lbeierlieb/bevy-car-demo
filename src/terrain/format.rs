//! What the bake (`tools/bake`) and the game must agree on, defined once: the bake
//! includes this file by `#[path]` (as `src/osm.rs`), so it depends on nothing (no
//! crate, no other file of the game). Lengths are `f64` as the bake computes; the game's
//! constants are these as `f32` (`lanes.rs`, `water.rs`).

/// The map file's version: the bake writes it, the game reads no other. It goes up with any
/// change to the format (described in the bake's `main.rs`).
pub const VERSION: u32 = 57;

/// A road's cross slope at a point is stored in these (rise per metre).
pub const BANK: f64 = 1e-4;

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
    /// A cemetery (`landuse=cemetery`, `amenity=grave_yard`): kept lawn between the graves
    /// (the bake's `cemetery.rs`).
    pub const CEMETERY: u8 = 13;
}

/// The ground's tint from the aerial photo (the bake's `ground.rs` writes it, the game's
/// `mesh::tinted` draws it): per cell, its brightness over its class's mean in the photo
/// in `LIGHT`ths of a stop, and its greenness ((g − r) / (r + g + b), linear) over its
/// class's mean in `GREEN`ths.
pub mod tint {
    pub const LIGHT: f64 = 16.0;
    pub const GREEN: f64 = 128.0;
}

/// The villages' ground at half a metre (the bake's `surfaces.rs` writes it from the aerial
/// photo, the game drives on it: `terrain::village::village_surface`): a full-detail chunk with
/// village land on it has a layer of `SUB` × `SUB` cells per grid cell, a class each (a
/// nibble, two a byte: the even x in the low one; rows along x).
pub mod village {
    /// Layer cells per grid cell side (0.5 m on a 2 m grid).
    pub const SUB: usize = 4;
    /// Not the villages' ground: the grid cell's land use decides.
    pub const NONE: u8 = 0;
    /// Asphalt or concrete: yards, forecourts.
    pub const ASPHALT: u8 = 1;
    /// Paving stones, setts, slabs.
    pub const PAVERS: u8 = 2;
    pub const GRAVEL: u8 = 3;
    /// Lawn and what grows low (beds' plants, under the trees).
    pub const LAWN: u8 = 4;
    /// Bare earth: beds, vegetable gardens, trodden yards.
    pub const SOIL: u8 = 5;
    /// How many classes there are (`NONE` included).
    pub const COUNT: u8 = 6;
    /// Where the parcel map is traced, a layer's cells on a border between two classes have
    /// the line it takes through them: from one point of the cell's rim to another, the
    /// cell's own class on the side towards +z of a line towards +x. A point is told by how
    /// many of these steps a side it is round the rim: along the side towards -z from its -x
    /// end, along the +x side, back along the +z and the -x side.
    pub const RIM: u32 = 64;
    /// A border's bytes: its cell in the layer (u16), the class beyond its line, from where
    /// to where on the rim.
    pub const BORDER: usize = 5;

    /// A layer's borders as the files have them: each byte of all of them
    /// together, the cells (in order) as the steps between them. Alike bytes side by side
    /// pack to two thirds.
    pub fn packed(borders: &[[u8; BORDER]]) -> Vec<u8> {
        let mut out = vec![0; borders.len() * BORDER];
        let mut before = 0;
        for (i, border) in borders.iter().enumerate() {
            let cell = u16::from_le_bytes([border[0], border[1]]);
            let [low, high] = cell.wrapping_sub(before).to_le_bytes();
            before = cell;
            for (k, byte) in [low, high, border[2], border[3], border[4]]
                .into_iter()
                .enumerate()
            {
                out[k * borders.len() + i] = byte;
            }
        }
        out
    }

    /// The borders `packed` made these bytes of.
    pub fn unpacked(bytes: &[u8]) -> Vec<[u8; BORDER]> {
        let count = bytes.len() / BORDER;
        let mut cell = 0u16;
        (0..count)
            .map(|i| {
                let [low, high, other, from, to] = std::array::from_fn(|k| bytes[k * count + i]);
                cell = cell.wrapping_add(u16::from_le_bytes([low, high]));
                let [low, high] = cell.to_le_bytes();
                [low, high, other, from, to]
            })
            .collect()
    }
}

/// The edgings of the street space (the bake's `yards.rs` lays them where the parcel map is
/// traced, the game's `edging.rs` draws them): lines of stones flush with the ground.
pub mod edging {
    /// Kerbstones along a property line between paving and green.
    pub const KERBSTONE: u8 = 0;
    /// Setts along a carriageway's edge.
    pub const SETTS: u8 = 1;
    pub const COUNT: u8 = 2;
    /// Per kind how wide it is (m).
    pub const WIDTH: [f64; COUNT as usize] = [0.12, 0.3];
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

/// The map's edge, where the roads end (the game's `terrain/edge.rs`): what the bake puts by
/// the roads for who drives them (signs) stands only where cars get to.
pub mod edge {
    /// Barricades close every road for cars this far in from the edge (m).
    pub const BARRICADES: f64 = 100.0;
    /// The traffic's network ends this far inside the barricades (m).
    pub const NETWORK_IN: f64 = 20.0;
}

/// How thick a fence of each kind is drawn (m; by the kind's byte: `fences::FenceKind`),
/// where it doesn't say itself.
pub mod fence {
    pub const THICK: [f64; 10] = [0.12, 0.06, 0.1, 0.3, 0.9, 0.12, 0.35, 0.5, 0.1, 0.3];
}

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
    /// A power line's steel lattice tower (the power's, `power`): variant `design + 3 ×
    /// anchor + 6 × extra high voltage`, the designs 0 Donau (two crossarms), 1 one-level,
    /// 2 barrel (three crossarms); an anchor tower holds its wires in strain (angles,
    /// ends). Its axis runs along its crossarms, across the line.
    pub const PYLON: u8 = 33;
    /// A single pole of a minor power line: variant `material + 3 × head + 6 × strong`,
    /// material 0 wood, 1 concrete, 2 steel; head 0 a crossarm, 1 a triangle (one wire on
    /// the top); a strong one (an angle or an end) holds its wires in strain. Axis as
    /// `PYLON`'s.
    pub const POLE: u8 = 34;
    /// A wooden A-frame pole (two poles leaning together) at a minor line's angle or end:
    /// variant `head + 2 × end`; at an angle the legs spread along its axis (across the
    /// line), at an end along the line.
    pub const POLE_FRAME: u8 = 35;
    /// The kinds from this on are the pitches' (the bake's `sport.rs`, `format::pitch`).
    pub const SPORT: usize = 36;
    /// A full size soccer goal (7.32 × 2.44 m), its axis along its goal line, its front
    /// (the axis's perpendicular to the left) towards the pitch; the box reaches back over
    /// its net.
    pub const GOAL: u8 = 36;
    /// A small soccer goal: variants 0 a youth goal (5 × 2 m), 1 a mini goal (3 × 2 m).
    pub const SMALL_GOAL: u8 = 37;
    /// A tennis net with its posts, across the court (along its axis).
    pub const TENNIS_NET: u8 = 38;
    /// A basketball hoop: its pole behind the baseline, the board and ring over the court
    /// (its front).
    pub const HOOP: u8 = 39;
    /// A volleyball net with its posts: variants 0 indoor height on grass or a hard court,
    /// 1 a beach volleyball net.
    pub const VOLLEY_NET: u8 = 40;
    /// A floodlight mast beside a pitch, its lamps facing the pitch (its front).
    pub const FLOODLIGHT: u8 = 41;
    /// The kinds from this on are the cemeteries' graves (the bake's `cemetery.rs`): their
    /// axis along the grave, the headstone at its end against the axis (−l), the height
    /// the headstone's. Variants by bits: 0–1 the bed (0 planted, 1 gravel, 2 ivy, 3 a
    /// slab over it), 2–3 the headstone (0 upright, 1 rounded, 2 a cross, 3 wide and low),
    /// 4–5 its stone (0 grey granite, 1 black, 2 sandstone, 3 red granite), 6 a grave
    /// lantern.
    pub const GRAVES: usize = 42;
    pub const GRAVE: u8 = 42;
    /// A double grave, as wide as long.
    pub const DOUBLE_GRAVE: u8 = 43;
    /// An urn grave: a small square plot.
    pub const URN_GRAVE: u8 = 44;
    /// The kinds from this on are the solar parks' tables (the bake's `solar.rs`,
    /// `format::solar`): a row of panels on posts, its axis along the row, its front (the
    /// low edge) facing south, its height the panels' high edge over the ground; variant
    /// its module columns less one (its length, `half`). Solid as one box: the low edge
    /// is too low to drive under.
    pub const SOLAR: usize = 45;
    /// A table two modules high.
    pub const TABLE: u8 = 45;
    /// A table three modules high.
    pub const LARGE_TABLE: u8 = 46;
    /// The kinds from this on are the villages': signs (the bake's `signs.rs`) and what
    /// stands about them (its `places.rs`).
    pub const VILLAGE: usize = 47;
    /// A place-name sign, its front to those coming in, the next place and the name crossed
    /// out behind; what stands on it is the file's list of boards, by its place.
    pub const PLACE_SIGN: u8 = 47;
    /// A road sign on its pole, its front to those it's for: variants `road_sign`'s.
    pub const ROAD_SIGN: u8 = 48;
    pub mod road_sign {
        pub const PRIORITY: u8 = 0;
        pub const GIVE_WAY: u8 = 1;
        pub const STOP: u8 = 2;
        /// The 30 zone, its end behind it.
        pub const ZONE_30: u8 = 3;
        pub const DEAD_END: u8 = 4;
        pub const PARKING: u8 = 5;
        pub const COUNT: u8 = 6;
    }
    /// A notice board under a little roof: variants 0 a wooden one with papers, 1 a map.
    pub const NOTICE_BOARD: u8 = 49;
    /// A stone fountain: variants 0 a round basin with a ball on its column, 1 an
    /// eight-sided one with a figure.
    pub const FOUNTAIN: u8 = 50;
    /// A long stone trough with running water, its pillar at its back.
    pub const TROUGH: u8 = 51;
    /// An old hand pump over a well.
    pub const PUMP: u8 = 52;
    /// Bottle banks and a clothes bank side by side.
    pub const BOTTLE_BANKS: u8 = 53;
    /// A hydrant's small sign on a short pole.
    pub const HYDRANT_SIGN: u8 = 54;
    /// A grey cable cabinet.
    pub const CABINET: u8 = 55;
    pub const POST_BOX: u8 = 56;
    pub const KINDS: usize = 57;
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
        [2.8, 2.8, 32.0],
        [0.2, 0.2, 10.0],
        [0.9, 0.9, 10.0],
        [3.75, 1.0, 2.5],
        [2.6, 0.8, 2.1],
        [6.45, 0.08, 1.07],
        [0.9, 0.9, 3.95],
        [5.6, 0.08, 2.43],
        [0.3, 0.3, 22.0],
        [0.95, 0.45, 1.2],
        [0.95, 0.95, 1.2],
        [0.4, 0.4, 0.9],
        [9.2, 1.63, 2.3],
        [9.2, 2.45, 3.0],
        [0.85, 0.06, 2.6],
        [0.05, 0.05, 2.7],
        [0.75, 0.25, 2.15],
        [1.5, 1.5, 2.2],
        [1.4, 0.6, 1.45],
        [0.5, 0.5, 1.5],
        [2.45, 0.75, 1.7],
        [0.05, 0.05, 1.1],
        [0.5, 0.2, 1.15],
        [0.22, 0.17, 1.4],
    ];
    /// Per kind, how far what's drawn reaches from its middle (m): the room it keeps.
    pub const REACH: [f64; KINDS] = [
        1.6, 1.7, 1.7, 1.9, 1.4, 1.5, 1.3, 1.0, 0.75, 0.3, 0.8, 2.5, 2.5, 0.6, 0.6, 1.8, 0.7, 1.5,
        0.3, 2.0, 1.0, 1.6, 2.4, 1.5, 4.0, 3.0, 2.2, 1.5, 2.0, 2.2, 3.0, 5.5, 4.5, 4.0, 0.6, 1.3,
        3.9, 2.8, 6.5, 1.3, 5.7, 1.2, 1.1, 1.4, 0.6, 9.4, 9.6, 1.0, 0.55, 0.95, 1.6, 1.6, 0.8, 2.6,
        0.2, 0.6, 0.35,
    ];
    /// Per kind, how many looks it has: a thing's variant is below this.
    pub const VARIANTS: [u8; KINDS] = [
        1,
        1,
        1,
        1,
        1,
        1,
        1,
        1,
        1,
        1,
        1,
        1,
        1,
        3,
        2,
        1,
        4,
        2,
        1,
        4,
        1,
        2,
        1,
        2,
        1,
        1,
        1,
        3,
        2,
        2,
        1,
        1,
        128,
        12,
        12,
        4,
        1,
        2,
        1,
        1,
        2,
        1,
        128,
        128,
        128,
        16,
        16,
        1,
        road_sign::COUNT,
        2,
        2,
        1,
        1,
        1,
        1,
        1,
        1,
    ];
    /// The tallest any thing may be (m): a file's heights are checked against it.
    pub const TALLEST: f64 = 300.0;

    /// A thing's solid box (as `BOX`), its length by its variant where that sets it (a
    /// solar table's columns).
    pub fn half(kind: u8, variant: u8) -> [f64; 3] {
        let mut b = BOX[kind as usize];
        if (SOLAR..VILLAGE).contains(&usize::from(kind)) {
            b[0] = (f64::from(variant) + 1.0) * super::solar::COLUMN / 2.0;
        }
        b
    }
}

/// Solar parks' tables and rooftop panels: the bake's `solar.rs` lays the tables out (its
/// `format::thing::SOLAR` kinds), the game's `things/solar.rs` draws them, and the panels
/// on the roofs the file lists (`buildings.rs`).
pub mod solar {
    /// A module column's width along a table: a portrait module and its gap (m).
    pub const COLUMN: f64 = 1.15;
    /// The most columns a table has.
    pub const COLUMNS: u8 = 16;
    /// A module's height up the table (portrait) and the gap between modules (m).
    pub const MODULE: f64 = 1.72;
    pub const GAP: f64 = 0.02;
    /// The panels' low edge over the ground (m).
    pub const LOW: f64 = 0.8;
    /// The range a park's tables' tilt is hashed in (degrees).
    pub const TILT: (f64, f64) = (20.0, 25.0);

    /// How many modules high a table of `kind` is.
    pub fn modules(kind: u8) -> u8 {
        if kind == super::thing::LARGE_TABLE {
            3
        } else {
            2
        }
    }

    /// The length of a table of `kind` up its slope (m).
    pub fn slope(kind: u8) -> f64 {
        let n = f64::from(modules(kind));
        n * MODULE + (n - 1.0) * GAP
    }

    /// A table's tilt (radians) from its height (its high edge's over the ground).
    /// (The standard library's: this file depends on nothing, and only drawing asks it.)
    #[allow(clippy::disallowed_methods)]
    pub fn tilt(kind: u8, height: f64) -> f64 {
        ((height - LOW) / slope(kind)).clamp(0.0, 1.0).asin()
    }
}

/// What the bake tells of a building's looks (its `purpose.rs`, `roofs.rs` and `ages.rs`): a
/// roof's tone as the aerial photo shows it, a home's age, and which way a door or gate
/// faces.
pub mod looks {
    /// Not told: the game picks one.
    pub const NO_TONE: u8 = 0;
    /// Clay tiles: red, weathered to a dull red, brown.
    pub const RED: u8 = 1;
    pub const WEATHERED: u8 = 2;
    pub const BROWN: u8 = 3;
    /// Grey concrete tiles or fibre cement; slate and anthracite; bare or light sheet metal.
    pub const GREY: u8 = 4;
    pub const DARK: u8 = 5;
    pub const METAL: u8 = 6;
    pub const TONES: usize = 7;

    /// When a home was built (the bake's `ages.rs`): not told; an old one, one
    /// half-timbered, from the 1950s to the 70s, the 80s and 90s, a recent one, flats.
    pub const NO_AGE: u8 = 0;
    pub const OLD: u8 = 1;
    pub const TIMBERED: u8 = 2;
    pub const POSTWAR: u8 = 3;
    pub const EIGHTIES: u8 = 4;
    pub const RECENT: u8 = 5;
    pub const BLOCK: u8 = 6;

    /// The byte of a way (radians from x towards z), in steps of 1/255 turn; 0: none.
    pub fn byte_of_way(angle: f64) -> u8 {
        let turn = (angle / std::f64::consts::TAU).rem_euclid(1.0);
        ((turn * 255.0).round() as u32 % 255) as u8 + 1
    }

    /// The way a byte says (radians from x towards z), if any.
    pub fn way_of_byte(byte: u8) -> Option<f64> {
        (byte > 0).then(|| f64::from(byte - 1) / 255.0 * std::f64::consts::TAU)
    }
}

/// Buildings that aren't homes, by what they look like (the bake's `premises.rs`, the game's
/// `buildings::Premises`).
pub mod premises {
    /// As its kind alone says.
    pub const NONE: u8 = 0;
    /// A supermarket or another big low shop.
    pub const BIG_SHOP: u8 = 1;
    pub const CAR_DEALER: u8 = 2;
    /// Cars' or a craft's: a small hall with roller doors.
    pub const WORKSHOP: u8 = 3;
    /// An industrial or commercial hall.
    pub const WORKS: u8 = 4;
    /// A house with a shop in its ground floor.
    pub const VILLAGE_SHOP: u8 = 5;
    pub const NAMES: [&str; 6] = [
        "-",
        "big shop",
        "car dealer",
        "workshop",
        "works",
        "village shop",
    ];
}

/// Sport pitches, running tracks and cemeteries' paths: patches of ground of their own
/// (the terrain file's patches, the bake's `sport.rs` and `cemetery.rs`; the game cuts
/// their ground into the terrain's triangles and paints their markings). What a patch is
/// for and its surface as the file numbers them, and the pitches' layouts by their fitted
/// rectangle (the bake places the goals, nets and hoops by them, the game paints the lines
/// by them, so the two agree). Lengths in m, along the rectangle's long axis and across.
pub mod pitch {
    /// What a patch is for.
    pub mod sport {
        /// Just its ground (an unknown sport, athletics' run-ups, skate parks …).
        pub const NONE: u8 = 0;
        pub const SOCCER: u8 = 1;
        pub const TENNIS: u8 = 2;
        pub const BASKETBALL: u8 = 3;
        pub const VOLLEYBALL: u8 = 4;
        pub const BEACH_VOLLEYBALL: u8 = 5;
        /// Several sports (`multi`, a list): a few lines.
        pub const MULTI: u8 = 6;
        /// A running track: lanes along its line.
        pub const TRACK: u8 = 7;
        /// A cemetery's gravel path.
        pub const PATH: u8 = 8;
        pub const COUNT: u8 = 9;
    }

    /// What a patch's ground is.
    pub mod surface {
        pub const GRASS: u8 = 0;
        pub const ARTIFICIAL_TURF: u8 = 1;
        /// A tennis court's red clay, a cinder pitch ("Hartplatz").
        pub const CLAY: u8 = 2;
        pub const TARTAN: u8 = 3;
        pub const ASPHALT: u8 = 4;
        pub const SAND: u8 = 5;
        pub const DIRT: u8 = 6;
        pub const GRAVEL: u8 = 7;
        pub const PAVING: u8 = 8;
        pub const COUNT: u8 = 9;
    }

    /// A running track's lane (m).
    pub const LANE: f64 = 1.22;

    /// A soccer pitch's field in its rectangle (half its length and width): its lines'
    /// size, how its markings are scaled from FIFA's (1 on a full pitch) and its goals'
    /// kind and look (`thing::GOAL`, or `SMALL_GOAL` and its variant).
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Soccer {
        pub length: f64,
        pub width: f64,
        pub scale: f64,
        pub goal: (u8, u8),
    }

    /// A soccer field in a rectangle of `half` (half its length and width): a margin
    /// round the lines, no longer and wider than FIFA's largest; a full pitch's markings
    /// from 90 × 45 m, smaller ones scaled down with youth goals, a small pitch (under
    /// 40 m) a five-a-side's with mini goals.
    pub fn soccer(half: (f64, f64)) -> Soccer {
        let margin = |side: f64| (side * 0.03).clamp(0.5, 3.0);
        let length = (2.0 * half.0 - 2.0 * margin(2.0 * half.0)).clamp(10.0, 120.0);
        let width = (2.0 * half.1 - 2.0 * margin(2.0 * half.1)).clamp(6.0, 90.0);
        let full = length >= 90.0 && width >= 45.0;
        let scale = if full {
            1.0
        } else {
            (length / 105.0).min(width / 68.0).clamp(0.2, 1.0)
        };
        let goal = if full {
            (super::thing::GOAL, 0)
        } else if length >= 40.0 {
            (super::thing::SMALL_GOAL, 0)
        } else {
            (super::thing::SMALL_GOAL, 1)
        };
        Soccer {
            length,
            width,
            scale,
            goal,
        }
    }

    /// A tennis court's length and doubles width (m), and the room round it in a club's
    /// row of courts (behind each baseline, beside each sideline).
    pub const COURT: (f64, f64) = (23.77, 10.97);
    pub const COURT_ROOM: (f64, f64) = (6.0, 3.5);

    /// The tennis courts in a rectangle of `half`: how much they're scaled down (1 where a
    /// court fits) and their middles (along, across); side by side across the rectangle
    /// where it's about wide enough for several, also end to end along it.
    pub fn tennis(half: (f64, f64)) -> (f64, Vec<(f64, f64)>) {
        let (l, w) = (2.0 * half.0, 2.0 * half.1);
        let cell = (COURT.0 + 2.0 * COURT_ROOM.0, COURT.1 + 2.0 * COURT_ROOM.1);
        let along = ((l / cell.0).round() as usize).clamp(1, 4);
        let across = ((w / cell.1).round() as usize).clamp(1, 8);
        let scale = ((l - 2.0) / COURT.0)
            .min((w - 1.0) / COURT.1)
            .clamp(0.3, 1.0);
        let mut out = Vec::new();
        for i in 0..along {
            for j in 0..across {
                let a = (i as f64 + 0.5 - along as f64 / 2.0) * l / along as f64;
                let b = (j as f64 + 0.5 - across as f64 / 2.0) * w / across as f64;
                out.push((a, b));
            }
        }
        (scale, out)
    }

    /// A court of `size` (length, width) in a rectangle of `half`, scaled down to fit with
    /// a margin of `margin` round it: its length and width.
    pub fn court(half: (f64, f64), size: (f64, f64), margin: f64) -> (f64, f64) {
        let scale = ((2.0 * half.0 - 2.0 * margin) / size.0)
            .min((2.0 * half.1 - 2.0 * margin) / size.1)
            .clamp(0.3, 1.0);
        (size.0 * scale, size.1 * scale)
    }

    /// A basketball court (FIBA), a volleyball court and a beach volleyball court.
    pub const BASKETBALL: (f64, f64) = (28.0, 15.0);
    pub const VOLLEYBALL: (f64, f64) = (18.0, 9.0);
    pub const BEACH: (f64, f64) = (16.0, 8.0);
    /// A basketball hoop's thing's middle in from its baseline (m): its pole stands as far
    /// behind the baseline, its board 1.2 m in, its ring's middle 1.575 m in.
    pub const HOOP_IN: f64 = 0.4;
    /// A goal's thing's middle behind its goal line (m), a full goal's and a small one's:
    /// its posts stand on the line, its net reaches back as far again.
    pub const GOAL_BACK: f64 = 0.9;
    pub const SMALL_GOAL_BACK: f64 = 0.7;
    /// A volleyball net's posts stand this far outside the sidelines (m).
    pub const NET_POST: f64 = 1.0;
}

/// Power lines' wires (the bake's `power.rs` chooses the supports' heights so the wires
/// keep their clearance, the game hangs them): where a support holds its wires, and how
/// much a span sags.
pub mod power {
    use super::thing;

    /// A suspension insulator string's length (m), 110 kV's and extra high voltage's.
    pub const INSULATOR: f64 = 1.6;
    pub const INSULATOR_EHV: f64 = 3.8;
    /// The catenary's parameter (m, the wire's tension over its weight per metre): a
    /// span of length `l` sags `l² / 8c` in its middle. High voltage, minor lines, and
    /// the earth wire (strung tighter).
    pub const CATENARY_HV: f64 = 1800.0;
    pub const CATENARY_MINOR: f64 = 1200.0;
    pub const CATENARY_EARTH: f64 = 2200.0;

    /// How far a span of `length` (m) sags in its middle below the line between its ends.
    pub fn sag(length: f64, catenary: f64) -> f64 {
        length * length / (8.0 * catenary)
    }

    /// Where a support of `kind`, `variant` and `height` holds its conductors: per side
    /// (the first along its axis, the second against it) in the order they are taken, and
    /// in the middle (on a pole's top), each across (m along its axis) and up (above the
    /// ground; the wire's end). Its earth wires' points last.
    pub struct Head {
        pub sides: [Vec<(f64, f64)>; 2],
        pub middle: Vec<(f64, f64)>,
        pub earth: Vec<(f64, f64)>,
    }

    impl Head {
        /// The lowest conductor's point above the ground (m).
        pub fn lowest(&self) -> f64 {
            self.all().map(|p| p.1).fold(f64::INFINITY, f64::min)
        }

        /// Every conductor's point there is.
        pub fn all(&self) -> impl Iterator<Item = &(f64, f64)> {
            self.sides.iter().flatten().chain(&self.middle)
        }

        /// The points `n` conductors take (as many as there are, at most): an even count
        /// half on each side; an odd one the middle first, then one side if it holds the
        /// rest (a circuit on one side of a tower), else both sides in turn.
        pub fn conductors(&self, n: usize) -> Vec<(f64, f64)> {
            let [a, b] = &self.sides;
            if n.is_multiple_of(2) {
                let half = n / 2;
                return a
                    .iter()
                    .take(half)
                    .chain(b.iter().take(half))
                    .copied()
                    .collect();
            }
            let mut out: Vec<(f64, f64)> = self.middle.iter().take(n).copied().collect();
            let rest = n - out.len();
            if a.len() >= rest {
                out.extend(a.iter().take(rest));
            } else {
                let turns = (0..a.len().max(b.len())).flat_map(|i| [a.get(i), b.get(i)]);
                out.extend(turns.flatten().take(rest));
            }
            out
        }
    }

    /// A tower's crossarms: (height above the ground, half its reach) per arm, low to
    /// high, and whether its wires hang below it (suspension) or at its level (anchor).
    pub fn arms(variant: u8, height: f64) -> Vec<(f64, f64)> {
        let s = if variant >= 6 { 1.6 } else { 1.0 };
        let h = height;
        match variant % 3 {
            0 => vec![(h * 0.70, 7.0 * s), (h * 0.84, 4.8 * s)],
            1 => vec![(h * 0.82, 9.8 * s)],
            _ => vec![
                (h * 0.64, 4.2 * s),
                (h * 0.77, 5.4 * s),
                (h * 0.90, 4.2 * s),
            ],
        }
    }

    /// How far below its arm a tower's wire is held (m).
    pub fn drop(variant: u8) -> f64 {
        let anchor = (variant / 3) % 2 == 1;
        match (anchor, variant >= 6) {
            (true, _) => 0.4,
            (false, false) => INSULATOR,
            (false, true) => INSULATOR_EHV,
        }
    }

    /// A pole's crossarm: its height (m) below the top, by its head.
    pub fn pole_arm(head: u8) -> f64 {
        if head == 1 { 0.6 } else { 0.3 }
    }

    /// A pole's wires' points (pin or strain insulators on its crossarm, a triangle's top
    /// one on a pin on the top).
    fn pole_head(head: u8, height: f64) -> Head {
        let pin = height - pole_arm(head) + 0.25;
        if head == 1 {
            Head {
                sides: [vec![(1.0, pin)], vec![(-1.0, pin)]],
                middle: vec![(0.0, height + 0.35)],
                earth: Vec::new(),
            }
        } else {
            Head {
                sides: [vec![(1.0, pin)], vec![(-1.0, pin), (-0.35, pin)]],
                middle: Vec::new(),
                earth: Vec::new(),
            }
        }
    }

    /// Where a support holds its wires (`None`: not a support).
    pub fn head(kind: u8, variant: u8, height: f64) -> Option<Head> {
        match kind {
            thing::PYLON => {
                let arms = arms(variant, height);
                let d = drop(variant);
                let s = if variant >= 6 { 1.6 } else { 1.0 };
                let side = |sign: f64| -> Vec<(f64, f64)> {
                    let at = |(y, r): (f64, f64), k: f64| (sign * r * k, y - d);
                    match variant % 3 {
                        // The lower arm's inner and outer, then the upper's.
                        0 => vec![at(arms[0], 0.5), at(arms[0], 0.95), at(arms[1], 0.9)],
                        1 => vec![at(arms[0], 0.33), at(arms[0], 0.63), at(arms[0], 0.95)],
                        _ => vec![at(arms[0], 0.9), at(arms[1], 0.9), at(arms[2], 0.9)],
                    }
                };
                let earth = match variant % 3 {
                    1 => vec![(4.6 * s, height), (-4.6 * s, height)],
                    _ => vec![(0.0, height)],
                };
                Some(Head {
                    sides: [side(1.0), side(-1.0)],
                    middle: Vec::new(),
                    earth,
                })
            }
            thing::POLE => Some(pole_head((variant / 3) % 2, height)),
            thing::POLE_FRAME => Some(pole_head(variant % 2, height)),
            // A line's portal at a substation: its three insulators hanging from the beam.
            thing::GANTRY => {
                let leg = thing::BOX[thing::GANTRY as usize][0] - 0.4;
                Some(Head {
                    sides: [
                        vec![(leg * 0.6, height - 2.7)],
                        vec![(-leg * 0.6, height - 2.7)],
                    ],
                    middle: vec![(0.0, height - 2.7)],
                    earth: Vec::new(),
                })
            }
            _ => None,
        }
    }
}

/// Which farm buildings have a parked car in their yard (`traffic::parked`): the bake shuts
/// no gate on one.
pub mod parked {
    /// The share of farm buildings with room in their yard that have one (a guess, to
    /// confirm with the user).
    pub const FARM_SHARE: f32 = 0.5;

    /// A hash of `n` (splitmix64).
    pub fn mix(n: u64) -> u64 {
        let mut z = n.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A share in [0, 1) from bits 40 and up of `hash`.
    pub fn share(hash: u64) -> f32 {
        (hash >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A building's hash, from its id.
    pub fn hash(id: u64) -> u64 {
        mix(id ^ 0x70a6_4ed0_c0ff_ee00)
    }

    /// Whether a barn of this id has one, given room.
    pub fn farm(id: u64) -> bool {
        share(hash(id)) < FARM_SHARE
    }
}
