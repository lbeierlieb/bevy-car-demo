//! What the files say of whole cars: a chassis (`<car>/chassis.ron`), the parts made for its
//! shell alone (panels, flares, sound deadening, subframes, the floor tunnel), its trims
//! (`<car>/trim/*.ron`), and the paints (`paints/*.ron`).
//!
//! A trim is put together from its list of parts by `catalogue::trims`, a chassis made by
//! `catalogue::chassis`. The room in and under a shell is its `space.ron`'s
//! (`files::Space`). What a chassis gets later goes into its `data` as another group, where a
//! slot's parts sit into `Place`: a field with `#[serde(default)]` leaves the files as they are.

use std::fmt;

use serde::Deserialize;
use serde::de::{Deserializer, Error, MapAccess, SeqAccess, Visitor};

use super::super::roles::{self, Role};
use super::{Meets, OneForm, Setting, Sort, unless};
use crate::adjust::Chair;
use crate::body::Body;
use crate::body::addons::Sheet;
use crate::chassis::{CoolingPlaces, EngineBay, Tunnel};
use crate::items::{Panel as Piece, Size};
use crate::physics::suspension::Linkage;
use crate::wheels::WheelRoom;

/// The places for parts something has, each by its role.
pub type Slots = ByRole<Place>;

/// A thing for each of some roles: `{Bonnet: …, Doors: …}`, each once.
#[derive(Clone, Debug)]
pub struct ByRole<T>(pub Vec<(Role, T)>);

impl<T> Default for ByRole<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> ByRole<T> {
    pub fn get(&self, role: Role) -> Option<&T> {
        (self.0.iter()).find_map(|(has, what)| (*has == role).then_some(what))
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for ByRole<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Roles<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Roles<T> {
            type Value = ByRole<T>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("places by their roles: {Bonnet: …, Doors: …}")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut roles = ByRole::default();
                while let Some((role, what)) = map.next_entry()? {
                    if roles.get(role).is_some() {
                        return Err(M::Error::custom(format!("{role:?} is there twice")));
                    }
                    roles.0.push((role, what));
                }
                Ok(roles)
            }
        }
        from.deserialize_map(Roles(std::marker::PhantomData))
    }
}

/// A place for a part of its role's kind.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    /// What it's called, where it isn't as usual (`Role::names`).
    #[serde(default)]
    pub name: Option<String>,
    /// The interface it offers (`SlotDef::mount`); none: any part of its kind goes there.
    #[serde(default)]
    pub mount: Option<String>,
    /// Whether a new car must have something there, where it isn't as usual
    /// (`Role::required`).
    #[serde(default)]
    pub required: Option<bool>,
}

impl Slots {
    /// The interfaces its places offer.
    fn interfaces(&self) -> Vec<(String, Meets)> {
        (self.0.iter())
            .filter_map(|(_, place)| Some((place.mount.clone()?, Meets::Pattern)))
            .collect()
    }

    /// What's wrong with them on something that has places only for `roles`, if anything.
    fn wrong(&self, roles: impl Fn(Role) -> bool) -> Option<String> {
        self.0.iter().find_map(|&(role, ref place)| {
            if !roles(role) {
                return Some(format!("there's no place for {role:?} on it"));
            }
            (place.name.is_some() && role.names().len() > 1)
                .then(|| format!("{role:?} are several, and keep their names"))
        })
    }
}

/// A part picked: a product's id, and its variant's name where it comes in several:
/// `"vireo.bonnet"`, `("tire.street", "185/60 R14")`.
#[derive(Clone, Debug)]
pub struct Pick {
    pub part: String,
    pub variant: Option<String>,
}

impl<'de> Deserialize<'de> for Pick {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Either;
        impl<'de> Visitor<'de> for Either {
            type Value = Pick;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a part's id, or (a part's id, its size)")
            }

            fn visit_str<E: Error>(self, part: &str) -> Result<Pick, E> {
                Ok(Pick {
                    part: part.into(),
                    variant: None,
                })
            }

            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Pick, S::Error> {
                let mut next = |n| {
                    (seq.next_element::<String>()?)
                        .ok_or_else(|| S::Error::invalid_length(n, &self))
                };
                Ok(Pick {
                    part: next(0)?,
                    variant: Some(next(1)?),
                })
            }
        }
        from.deserialize_any(Either)
    }
}

impl Pick {
    /// The place among `names` (a product's variants') of the one it picks. A size may be
    /// written without a rim's `"`, and with an x.
    pub fn of<'a>(&self, names: impl Iterator<Item = &'a str>) -> Option<usize> {
        let plain = |name: &str| name.replace('"', "").replace('x', "×");
        let wanted = plain(self.variant.as_ref()?);
        let mut names = names;
        names.position(|name| plain(name) == wanted)
    }

    /// Of `product`'s variants, the size of the one it picks, or why there's none.
    pub fn size<'a, K: Sort>(
        &self,
        product: &'a super::Product<K>,
        whose: &str,
    ) -> Result<&'a K::Size, String> {
        let names = product
            .variants
            .iter()
            .map(|v| v.name.as_deref().unwrap_or(""));
        match self.of(names) {
            Some(place) => Ok(&product.variants[place].size),
            None => Err(format!(
                "{}: {whose} has it in {}, which isn't a variant",
                product.file,
                self.variant.as_deref().unwrap_or("no size")
            )),
        }
    }
}

/// A chassis: the shell and what it's like to drive before any part changes it. In the
/// envelope: its name, its maker, the bare shell's length, width and height (`packed`) and
/// mass. The fields are `chassis::Chassis`' (which says more of each), in groups. A pair is
/// the front and the rear.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chassis {
    pub class: String,
    /// (Its line breaks count as spaces.)
    pub about: String,
    /// Its place in the showrooms: smaller comes first.
    pub shown: u16,
    pub traffic: f32,
    pub weight: Weight,
    pub axles: Axles,
    pub suspension: Suspension,
    pub steering: Steering,
    pub air: Air,
    pub cooling: CoolingPlaces,
    /// Where outside air gets to by its engine: an intake whose mouth is there draws that, else the
    /// bay's warm air.
    pub fresh: Vec<crate::physics::intake::Fresh>,
    /// The tank it left the factory with (its id).
    pub tank: String,
    pub bay: EngineBay,
    pub drive: Drive,
    /// Where the brakes' booster bolts on, or without a place for one the master cylinder: behind
    /// the front axle, above the ground, left of the middle (m).
    pub brakes_at: [f32; 3],
    pub cabin: Cabin,
    pub hold: Hold,
    pub slots: Slots,
    /// Its body model's name, one of the game's (`models`).
    pub model: String,
    pub body: Body,
    /// The height of its bumpers' top edge: for `tools/models/space.py`, the game has no use for it.
    #[expect(dead_code)]
    pub bumper_top: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Weight {
    /// Where the bare shell's centre is behind the front axle, and how high the whole car's
    /// is (m).
    pub at: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Axles {
    pub wheelbase: f32,
    pub track: [f32; 2],
    /// The wheels the body is built round, and an axle without any counts as having.
    pub wheels: [Wheel; 2],
    pub room: [WheelRoom; 2],
    pub arms: [f32; 2],
    pub pressure: [f32; 2],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wheel {
    pub rim: Pick,
    pub tire: Pick,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suspension {
    /// The factory's anti-roll bars, front and rear (none: `None`).
    pub bars: [Option<Pick>; 2],
    pub camber: [f32; 2],
    /// What its arms' adjusters can set each axle's wheels to: least and most.
    pub cambers: [[f32; 2]; 2],
    pub toes: [[f32; 2]; 2],
    pub caster: f32,
    pub side_angle: [f32; 2],
    pub side_arm: [f32; 2],
    pub bump_toe: [f32; 2],
    pub compliance_steer: [f32; 2],
    pub compliance_camber: [f32; 2],
    pub recession: [f32; 2],
    pub recession_steer: [f32; 2],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Steering {
    pub wheel_range: f32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Air {
    pub drag_area: f32,
    pub downforce_area: [f32; 2],
}

/// What it's made for; a car lacking its gearbox or clutch counts as having these.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drive {
    pub tunnel: Tunnel,
    /// Parts' ids.
    pub gearbox: String,
    pub clutch: String,
    /// `chassis::Chassis::gearbox_mount` (m).
    pub gearbox_mount: [f32; 3],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cabin {
    pub eye: [f32; 3],
    pub insulation: f32,
}

/// `cargo::Hold`, its seats by their roles.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hold {
    pub from: f32,
    pub left: f32,
    pub base: f32,
    pub areas: Vec<Area>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    pub along: [u8; 2],
    pub across: [u8; 2],
    pub floor: u8,
    pub ceiling: u8,
    #[serde(default)]
    pub seat: Option<Role>,
}

one_form!(
    Chassis,
    |made| {
        let shell = roles::on_shell();
        let lacks = roles::EVERY_SHELL
            .iter()
            .find(|role| made.slots.get(**role).is_none());
        (made
            .slots
            .wrong(|role| shell.iter().any(|(has, _)| *has == role)))
        .or_else(|| lacks.map(|role| format!("every shell has a place for {role:?}")))
        .or_else(|| {
            let kit = made.slots.get(Role::FloorTunnel).is_some();
            unless(
                kit == (made.drive.tunnel == Tunnel::Kit),
                "a place for a FloorTunnel goes with `tunnel: Kit`",
            )
        })
        .or_else(|| {
            let seat = |area: &Area| area.seat.is_none_or(|seat| made.slots.get(seat).is_some());
            unless(
                made.hold.areas.iter().all(seat),
                "a seat's place in the hold needs a place for the seat",
            )
        })
        .or_else(|| {
            unless(
                made.axles.wheelbase > 0.5,
                "a car's axles are more than half a metre apart",
            )
        })
        .or_else(|| unless(made.cooling.fine(), "an opening is 0 to 2 m²"))
    },
    |made| made.slots.interfaces()
);

/// A body panel made for a shell, painted: what it does to the air (nothing: the shell's
/// drag is with the stock ones) or how much wider tires it makes room for, and what goes on
/// it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    pub panel: Piece,
    pub made: Sheet,
    /// The panel (its id) of the same shape it's made after, of another sheet: it goes where that
    /// one does, looks like it, takes its room and lets in its air, has its slots, and weighs what
    /// its own sheet makes of that one's mass.
    #[serde(default)]
    pub like: Option<String>,
    /// What it's drawn, weighed and does to the air by, where the body's model has no piece for it.
    #[serde(default)]
    pub figures: Option<Figures>,
    #[serde(default)]
    pub air: Option<PanelAir>,
    /// `items::Aero::openings` (m²).
    #[serde(default)]
    pub openings: [f32; 2],
    /// A widebody fender, or a flare bolted on a wing: this much more room for the tires (mm, both
    /// sides' together).
    #[serde(default)]
    pub arch: Option<u16>,
    /// A hot version's bumper: drawn as the model's other make of it (its "Sport…" piece).
    #[serde(default)]
    pub sport: bool,
    #[serde(default)]
    pub slots: Slots,
}

/// `items::Aero`; a wing's with the range its angle can be set in (degrees).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelAir {
    pub drag: f32,
    pub downforce: [f32; 2],
    #[serde(default)]
    pub ground: f32,
    #[serde(default)]
    pub angle: Option<Setting>,
}

/// A part's own figures (m, degrees); where it goes is measured off the body it's for
/// (`<car>/space.ron`: its edges and the wing's mounts).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Figures {
    /// Its middle this high over its stands' feet and behind them.
    Wing {
        span: f32,
        chord: f32,
        over: f32,
        back: f32,
        /// Its stands come round from above.
        #[serde(default)]
        swan: bool,
        angle: Setting,
    },
    /// This far out under the front bumper's lower edge.
    Splitter { reach: f32 },
    /// Plates on the front bumper's corners, one or two on either side, this far out.
    Canards { plates: usize, out: f32 },
    /// Under the rear bumper: from this far ahead of its edge, there this high over the ground.
    Diffuser { long: f32, floor: f32 },
}

impl Figures {
    fn goes(&self) -> Piece {
        match self {
            Figures::Wing { .. } => Piece::RearSpoiler,
            Figures::Splitter { .. } => Piece::FrontLip,
            Figures::Canards { .. } => Piece::Canards,
            Figures::Diffuser { .. } => Piece::Diffuser,
        }
    }

    pub fn angle(&self) -> Option<Setting> {
        match self {
            Figures::Wing { angle, .. } => Some(*angle),
            _ => None,
        }
    }
}

impl Sort for Panel {
    type Size = super::OneForm;
    const SIZED: bool = false;

    fn size(size: &super::OneForm) -> Size {
        match *size {}
    }

    fn interfaces(&self) -> Vec<(String, Meets)> {
        self.slots.interfaces()
    }

    fn reckoned(&self) -> bool {
        self.like.is_some() || self.figures.is_some() || self.panel == Piece::Flare
    }

    fn wrong(&self) -> Option<String> {
        wrong_panel(self)
    }

    fn wrong_size(size: &super::OneForm) -> Option<String> {
        match *size {}
    }
}

fn wrong_panel(made: &Panel) -> Option<String> {
    let said = made.air.is_some() || made.arch.is_some() || made.openings != [0.0; 2];
    if made.like.is_some() {
        let own = said || made.figures.is_some() || !made.slots.0.is_empty();
        return unless(!own, "a panel like another has only what that one has");
    }
    if let Some(figures) = &made.figures {
        return unless(
            !said && figures.goes() == made.panel && figures.angle().is_none_or(|a| a.fine()),
            "a part by its figures says what it is, no air, and is in the place for its kind",
        );
    }
    let flare = made.panel == Piece::Flare;
    if flare || made.panel == Piece::Canards {
        return unless(
            flare && made.air.is_none() && made.arch.is_some_and(|arch| (10..=150).contains(&arch)),
            "a bolt-on flare gives 10 to 150 mm more room, and canards have figures",
        );
    }
    {
        let fender = made.panel == Piece::Fender && made.air.is_none();
        (made.slots.wrong(|role| roles::ON_A_PANEL.contains(&role)))
            .or_else(|| unless(made.arch.is_none() || fender, "only a fender is wider"))
            .or_else(|| {
                let lets = matches!(made.panel, Piece::FrontBumper | Piece::Bonnet);
                let fine = made.openings.iter().all(|x| (0.0..=2.0).contains(x));
                unless(
                    fine && (lets || made.openings == [0.0; 2]),
                    "a front bumper and a bonnet let air in, 0 to 2 m²",
                )
            })
            .or_else(|| {
                let angle = made.air.as_ref().and_then(|air| air.angle);
                unless(
                    angle.is_none_or(|angle| angle.fine()),
                    "a setting starts within its range",
                )
            })
    }
}

/// A seat: for a car's own place, on a bracket (`Shell`), or such a bracket (`Front`, with a place for
/// the shell). `chair`: how a front one holds its driver.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seat {
    pub place: crate::items::Seat,
    #[serde(default)]
    pub chair: Option<Chair>,
    #[serde(default)]
    pub slots: Slots,
}
one_form!(
    Seat,
    |made| {
        let bench = made.place == crate::items::Seat::RearBench;
        let fine = made.chair.map_or(bench, |chair| chair.fine() && !bench);
        let on = |role| role == Role::SeatShell && made.place == crate::items::Seat::Front;
        unless(
            fine,
            "a front seat says how it holds its driver, a bench doesn't",
        )
        .or_else(|| made.slots.wrong(on))
    },
    |made| made.slots.interfaces()
);

/// Flares to weld onto the rear quarters: this much more room for the tires (mm).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flares {
    pub arch: u16,
}
one_form!(Flares, |_| None);

/// Sound deadening made for a shell: this much of its full lining (a share: `Does::Deadening`).
/// A full one weighs about 12 kg a square metre of the shell's floor (wheelbase times width)
/// times its `insulation`; the shell's mass is without it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SoundDeadening {
    pub share: f32,
}
one_form!(SoundDeadening, |made| unless(
    (0.0..=1.0).contains(&made.share),
    "deadening is a share of the full one, 0 to 1"
));

/// A front subframe, with a place for engine mounts: the linkage its arms make, and how much
/// wider than the chassis' it makes the track (m).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrontSubframe {
    pub linkage: Linkage,
    #[serde(default)]
    pub wider: f32,
    #[serde(default)]
    pub slots: Slots,
}
one_form!(
    FrontSubframe,
    |made| (made
        .slots
        .wrong(|role| roles::IN_FRONT_SUBFRAME.contains(&role)))
    .or_else(|| wrong_track(made.wider)),
    |made| made.slots.interfaces()
);

/// A rear subframe: as a front one; with a place for a differential it's one with a mount for
/// it (`Does::RearSubframe`), and one with drive shafts has a place for them.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RearSubframe {
    pub linkage: Linkage,
    #[serde(default)]
    pub wider: f32,
    #[serde(default)]
    pub slots: Slots,
}
one_form!(
    RearSubframe,
    |made| (made
        .slots
        .wrong(|role| roles::IN_REAR_SUBFRAME.contains(&role)))
    .or_else(|| wrong_track(made.wider)),
    |made| made.slots.interfaces()
);

fn wrong_track(wider: f32) -> Option<String> {
    unless(
        (-0.2..=0.3).contains(&wider),
        "a subframe makes the track at most 0.2 m narrower or 0.3 m wider",
    )
}

/// A floor tunnel to weld into a shell that takes one, for a prop shaft.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloorTunnel {}
one_form!(FloorTunnel, |_| None);

/// A trim: a car as the factory builds it, a part for each place. An axle has the same on
/// both sides.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trim {
    /// The file it's from, for errors.
    #[serde(skip)]
    pub file: String,
    /// Its id, where it isn't the file's path's.
    #[serde(default)]
    pub id: String,
    /// The chassis' id.
    pub chassis: String,
    /// What it's called after its chassis' name ("1.6").
    pub name: String,
    /// Its place among its chassis' trims where they're shown: smaller comes first.
    pub shown: u16,
    /// What its chassis is as it leaves the factory, unless a trim is named: one of each
    /// chassis (`items::Trim::base`).
    #[serde(default)]
    pub base: bool,
    /// The car its chassis is with its engine, unless a trim is named: one of each engine
    /// (`items::Trim::stock`).
    #[serde(default)]
    pub stock: bool,
    /// The year it's from.
    pub year: u16,
    /// What it cost new (cents; 0: not said yet).
    pub price: u32,
    /// A paint's id.
    pub paint: String,
    /// The engine, by its code: whole, with its own parts.
    pub engine: String,
    /// What's in each place but the engine's own. A place left out is empty, which only one
    /// that's `required` can't be.
    pub parts: ByRole<Pick>,
    #[serde(default)]
    pub settings: Settings,
}

/// What a trim is set to as it leaves the factory; what isn't said is as the part comes.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Front and rear (degrees), where it isn't the chassis' own.
    #[serde(default)]
    pub camber: Option<[f32; 2]>,
    /// From the chassis' (degrees), with camber and caster plates.
    #[serde(default)]
    pub caster: f32,
}

/// A paint: its id, name and colour (sRGB), and whether paint shops have it (else it's one
/// cars leave the factory in). They're offered in the order they're listed in.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paint {
    pub id: String,
    pub name: String,
    pub color: [f32; 3],
    #[serde(default)]
    pub shop: bool,
}
