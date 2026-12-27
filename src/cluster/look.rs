//! What a cluster's look is made of (`Look`): a list of blocks drawn one over the other in
//! its order, in colours of its own by day and by night. It's data, a file of
//! `catalogue/dials/`, sent with the catalogue: a design made of these blocks needs no
//! change of the game. `layout` lays them out; `Cluster` brings the scales, so one look
//! serves clusters with other tops and red bands.
//!
//! Lengths are millimetres on the slot's face from its middle, x right and y up; angles
//! are degrees clockwise from straight up; a colour is named.

/// sRGB, 0–255.
pub type Rgb = [u8; 3];
/// A point on the slot's face.
pub type At = [f32; 2];

/// Gives a type its place on the wire and, with the server's side, in the files.
macro_rules! data {
    ($(#[$meta:meta])* pub $kind:ident $name:ident { $($body:tt)* }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq)]
        #[cfg_attr(any(test, server), derive(serde::Deserialize), serde(deny_unknown_fields))]
        pub $kind $name { $($body)* }
    };
}

data! {
    /// How a cluster looks.
    pub struct Look {
        pub colours: Vec<Colour>,
        pub blocks: Vec<Block>,
    }
}

data! {
    /// A colour by its name, by day and by night (the car's lamps on).
    pub struct Colour {
        pub name: String,
        pub day: Rgb,
        /// (None: as by day.)
        #[cfg_attr(any(test, server), serde(default))]
        pub night: Option<Rgb>,
    }
}

data! {
    /// Something drawn.
    pub enum Block {
        /// How far in front of the slot's face what follows lies (behind it: less than 0;
        /// 0 until said). What's later in the list is drawn over what's earlier, but what stands
        /// out covers what's behind it whatever the order.
        Lift(f32),
        /// What follows is seen only while the signal is between these (in its unit): a
        /// warning lamp, a word. (What's lit by a reading itself isn't changed.)
        While { reads: Signal, within: [f32; 2] },
        /// What follows is seen always again.
        Always,
        /// A box, its corners cut off by so much; again so many times across and up, so far
        /// apart (`times`, `step`).
        Box {
            at: At,
            size: At,
            #[cfg_attr(any(test, server), serde(default))]
            cut: f32,
            #[cfg_attr(any(test, server), serde(default = "once"))]
            times: [u16; 2],
            #[cfg_attr(any(test, server), serde(default))]
            step: At,
            colour: String,
        },
        /// Any convex shape; again as a box is.
        Shape {
            points: Vec<At>,
            #[cfg_attr(any(test, server), serde(default = "once"))]
            times: [u16; 2],
            #[cfg_attr(any(test, server), serde(default))]
            step: At,
            colour: String,
        },
        Disc {
            at: At,
            radius: f32,
            #[cfg_attr(any(test, server), serde(default = "round"))]
            sides: u16,
            colour: String,
        },
        /// A ring from one radius to another.
        Ring {
            at: At,
            radii: [f32; 2],
            #[cfg_attr(any(test, server), serde(default = "round"))]
            sides: u16,
            colour: String,
        },
        Line { from: At, to: At, width: f32, colour: String },
        /// Text in the stroke font (`glyphs::HAS`).
        Text {
            text: String,
            at: At,
            colour: String,
            font: Font,
            #[cfg_attr(any(test, server), serde(default))]
            align: Align,
        },
        /// A signal along a path, and what's drawn on it.
        Scale {
            reads: Signal,
            along: Path,
            /// Where the scale starts and ends, in the signal's unit; none: `Signal::range`
            /// (the cluster's own top for the revs and the speed).
            #[cfg_attr(any(test, server), serde(default))]
            range: Option<[f32; 2]>,
            /// Its red part; none: the cluster's red band for the revs, nothing for others.
            #[cfg_attr(any(test, server), serde(default))]
            red: Option<[f32; 2]>,
            marks: Vec<Mark>,
        },
        /// A signal as a number (the gear's letters too).
        Digits {
            reads: Signal,
            at: At,
            /// How many digits at most.
            places: u8,
            font: Font,
            /// Seven-segment digits instead of the stroke font's.
            #[cfg_attr(any(test, server), serde(default))]
            segments: bool,
            /// (With `dark` always `Right`: the unlit segments stand still.)
            #[cfg_attr(any(test, server), serde(default))]
            align: Align,
            colour: String,
            /// The segments not lit; none: not seen.
            #[cfg_attr(any(test, server), serde(default))]
            dark: Option<String>,
        },
        /// A row of lamps from one place to another, coming on one after the other.
        Lamps {
            reads: Signal,
            from: At,
            to: At,
            shape: Lamp,
            /// Where the first and the last come on, as shares of where the red part starts
            /// (of the scale's top, for a signal without one).
            on: [f32; 2],
            /// Each lamp's colour, lit and dark.
            lamps: Vec<(String, String)>,
        },
        /// An indicator's arrow, lit in its blink and dark between (none: not seen then).
        Arrow {
            side: Side,
            at: At,
            size: f32,
            #[cfg_attr(any(test, server), serde(default))]
            lit: Option<String>,
            #[cfg_attr(any(test, server), serde(default))]
            dark: Option<String>,
        },
    }
}

data! {
    /// How text and digits are written: as tall as this, the strokes' width, how far they
    /// lean and are stretched sideways as shares of that.
    pub struct Font {
        pub height: f32,
        #[cfg_attr(any(test, server), serde(default = "weight"))]
        pub weight: f32,
        #[cfg_attr(any(test, server), serde(default))]
        pub slant: f32,
        #[cfg_attr(any(test, server), serde(default = "unstretched"))]
        pub stretch: f32,
    }
}

data! {
    /// What a scale runs along. Its marks' insets go from it to its middle (a line's: to the
    /// right-hand side of the way along it, so down where it goes from left to right).
    pub enum Path {
        /// Round `at`, from one angle to another (counter-clockwise where that's less).
        Arc {
            at: At,
            radius: f32,
            from: f32,
            to: f32,
            /// Turned as a whole so that the red part starts at this angle.
            #[cfg_attr(any(test, server), serde(default))]
            red_at: Option<f32>,
        },
        /// Round the edge of a square of twice `half`, its corners cut off by so much.
        Square {
            at: At,
            half: f32,
            #[cfg_attr(any(test, server), serde(default))]
            cut: f32,
            from: f32,
            to: f32,
        },
        Line { from: At, to: At },
    }
}

data! {
    /// Something drawn on a scale. `inset` is how far in from its path it starts and ends;
    /// `end`, where given, is that at the scale's top, eased to from its bottom.
    pub enum Mark {
        /// A stroke every so much of the signal's unit.
        Ticks {
            every: f32,
            inset: [f32; 2],
            width: f32,
            colour: String,
            #[cfg_attr(any(test, server), serde(default))]
            on: Part,
        },
        /// A number every so much, upright, its outer edge `inset` in from the path; smaller
        /// than its font where they would run into each other. The revs are in thousands.
        Numbers {
            every: f32,
            inset: f32,
            #[cfg_attr(any(test, server), serde(default))]
            end: Option<f32>,
            font: Font,
            colour: String,
            /// The one nearest the reading in another colour.
            #[cfg_attr(any(test, server), serde(default))]
            now: Option<String>,
            #[cfg_attr(any(test, server), serde(default))]
            on: Part,
        },
        /// A band.
        Band {
            inset: [f32; 2],
            #[cfg_attr(any(test, server), serde(default))]
            end: Option<[f32; 2]>,
            colour: String,
            #[cfg_attr(any(test, server), serde(default))]
            on: Part,
        },
        /// A band that fills up to the reading, smoothly or in steps of `every` with `gap`
        /// between them.
        Fill {
            inset: [f32; 2],
            #[cfg_attr(any(test, server), serde(default))]
            end: Option<[f32; 2]>,
            #[cfg_attr(any(test, server), serde(default))]
            every: Option<f32>,
            #[cfg_attr(any(test, server), serde(default))]
            gap: f32,
            colour: String,
            /// What isn't filled; none: not seen.
            #[cfg_attr(any(test, server), serde(default))]
            dark: Option<String>,
            #[cfg_attr(any(test, server), serde(default))]
            on: Part,
        },
        /// A needle at the reading: `inset` its tip's and its tail's (past the path's middle
        /// where that's more than the radius), `width` at its tail and its tip.
        Needle {
            inset: [f32; 2],
            width: [f32; 2],
            colour: String,
            /// A round counterweight: its inset and radius.
            #[cfg_attr(any(test, server), serde(default))]
            weight: Option<[f32; 2]>,
        },
    }
}

/// An enum without data, with all its values.
macro_rules! listed {
    ($(#[$meta:meta])* $name:ident { $($(#[$doc:meta])* $value:ident),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[cfg_attr(any(test, server), derive(serde::Deserialize))]
        pub enum $name { $($(#[$doc])* $value),* }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$value),*];
        }
    };
}

listed! {
    /// What a block reads.
    Signal {
        /// The engine's speed (rpm).
        Revs,
        /// The road speed (km/h).
        Speed,
        /// The gear engaged, or an automatic's in D; N, R and P.
        Gear,
        /// The tank's share (0 to 1; as digits per cent).
        Fuel,
        /// The coolant (°C).
        Coolant,
        /// The intake's pressure over the air's (bar; not as digits).
        Boost,
    }
}

listed! {
    /// Which part of a scale a mark is on.
    #[derive(Default)]
    Part {
        #[default]
        All,
        /// All but its red part.
        Plain,
        Red,
    }
}

listed! {
    #[derive(Default)]
    Align {
        Left,
        #[default]
        Centre,
        Right,
    }
}

listed! {
    Side { Left, Right }
}

data! {
    /// A lamp's shape: round, of a radius, or a box of a size.
    pub enum Lamp {
        Round(f32),
        Box(At),
    }
}

#[cfg(any(test, server))]
fn once() -> [u16; 2] {
    [1, 1]
}

#[cfg(any(test, server))]
fn round() -> u16 {
    48
}

#[cfg(any(test, server))]
fn weight() -> f32 {
    0.15
}

#[cfg(any(test, server))]
fn unstretched() -> f32 {
    1.0
}
