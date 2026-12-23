//! The shops that work on parts, as the catalogue's files have them (`catalogue/shops/*.ron`, a
//! file each kind: a car workshop, a tire shop): what trades they do, what work besides, where one
//! looks from, what things cost. The server reads and checks them with the catalogue and sends them
//! with it; the game puts such a shop together from its blocks (`garage`) by what's said here, and
//! the server holds every request to it (`fitting::Bench`).

use bevy::prelude::*;

use crate::items::{Craft, Item, Kind};
use crate::net::wire::{LongText, fields, listed, tagged};

/// A kind of shop that works on parts.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct PartsShop {
    /// Its word in the list of shops: the file's name (`shops/<word>.ron`).
    #[cfg_attr(any(test, server), serde(skip))]
    pub word: String,
    /// What it is, for people ("Car workshop").
    pub title: String,
    /// Its marker's (sRGB).
    pub color: [u8; 3],
    pub scene: Backdrop,
    /// Where one looks from, coming in.
    pub view: View,
    /// A tube that's picked (an exhaust's part, a shaft, a bar) is shown along all its length.
    #[cfg_attr(any(test, server), serde(default))]
    pub routes: bool,
    pub trades: Trades,
    /// What it does besides taking parts off and fitting them.
    #[cfg_attr(any(test, server), serde(default))]
    pub jobs: Vec<Job>,
    /// The trades whose places the car's tree is open at, coming in (the engine's always is).
    #[cfg_attr(any(test, server), serde(default))]
    pub opens_at: Vec<Craft>,
    /// The most engines it keeps for a player, where it's fewer than of other parts.
    #[cfg_attr(any(test, server), serde(default))]
    pub engines_kept: Option<u8>,
    /// The rescue helicopter brings a car that can't drive on here.
    #[cfg_attr(any(test, server), serde(default))]
    pub rescue: bool,
    pub prices: Prices,
    /// What's worth knowing, under the car's tree.
    pub about: String,
    /// What another shop says when it's asked for this one's work, if there's more to say than that
    /// it doesn't do it (else empty).
    #[cfg_attr(any(test, server), serde(default))]
    pub elsewhere: String,
}

/// The room it's in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Backdrop {
    /// A workshop with the car up on a two-post lift (`garage::bay`).
    Lift,
}

/// Where one looks from (m): `eye` away from `target`, which is over the floor under the car's
/// middle (x to its right, y up, z back).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct View {
    pub eye: Vec3,
    pub target: Vec3,
}

/// Which places' parts it works on.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Trades {
    /// It takes the parts of these trades off, fits them, and sells new ones for them.
    Fits(Vec<Craft>),
    /// It only sells them (into the trunk, held for the player, or shipped): another shop fits them.
    Sells(Vec<Craft>),
}

impl Trades {
    pub fn all(&self) -> &[Craft] {
        let (Trades::Fits(all) | Trades::Sells(all)) = self;
        all
    }
}

/// Work besides taking parts off and fitting them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(any(test, server), derive(serde::Deserialize))]
pub enum Job {
    /// Loose wheels made of a rim and a tire, and taken apart.
    Wheels,
    /// Engines built: those brought are worked on like the car's, and whatever's on an old part goes
    /// over onto the new one, not only what's this shop's trade.
    Engines,
    /// Blocks bored over.
    Rebores,
    /// Headers and exhaust pipes made of tube, to a shape the player asks for (`physics::tubes`).
    Tubes,
}

/// What it asks for (cents, but for `parts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(
    any(test, server),
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub struct Prices {
    /// A new part's price here, in hundredths of the catalogue's.
    pub parts: u16,
    /// A part fitted (the one there coming off with it), one taken off.
    pub fitting: u32,
    pub taking_off: u32,
    /// A wheel made of its rim and tire, or taken apart.
    pub wheel: u32,
    pub rebore: u32,
    /// A metre of tube bent and welded into a part.
    #[cfg_attr(any(test, server), serde(default))]
    pub tube: u32,
}

impl PartsShop {
    pub fn does(&self, job: Job) -> bool {
        self.jobs.contains(&job)
    }

    /// What's wrong with it, if anything.
    pub fn wrong(&self) -> Option<&'static str> {
        let near = |at: Vec3| at.is_finite() && at.length() < 20.0;
        let View { eye, target } = self.view;
        if self.title.is_empty() {
            Some("a shop has a title")
        } else if self.trades.all().is_empty() {
            Some("a shop has a trade (`trades`)")
        } else if !near(eye) || !near(target) || eye.length() < 0.5 {
            Some("a shop's view is from half a metre to 20 m away (`view`)")
        } else if matches!(self.trades, Trades::Sells(_)) && !self.jobs.is_empty() {
            Some("a shop that only sells does no jobs")
        } else {
            None
        }
    }
}

listed!(Backdrop, [Backdrop::Lift]);
listed!(Job, [Job::Wheels, Job::Engines, Job::Rebores, Job::Tubes]);
tagged!(Trades {
    0 => Fits(crafts),
    1 => Sells(crafts),
});
fields!(View { eye, target });
fields!(Prices {
    parts,
    fitting,
    taking_off,
    wheel,
    rebore,
    tube
});
fields!(PartsShop {
    word as LongText,
    title as LongText,
    color,
    scene,
    view,
    routes,
    trades,
    jobs,
    opens_at,
    engines_kept,
    rescue,
    prices,
    about as LongText,
    elsewhere as LongText,
} check |shop| shop.wrong().is_none());

/// Whether a shop that keeps `most` engines for a player at most, holding `held` for them, has room
/// for `part` too.
pub fn room_for(
    catalogue: &crate::catalogue::Catalogue,
    most: Option<u8>,
    held: &[Item],
    part: Option<&Item>,
) -> bool {
    most.is_none_or(|most| {
        let engines = (held.iter().chain(part))
            .filter(|item| item.def(catalogue).kind == Kind::LongBlock)
            .count();
        engines <= usize::from(most)
    })
}
