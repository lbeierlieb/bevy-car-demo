//! The catalogue's files: `catalogue/` in the repo, or the folder the server is given. RON,
//! read only by the server (and the tests): the game gets the catalogue over the wire.
//!
//! - `catalogue.ron`: what's true of the whole catalogue (`Root`).
//! - `makers/*.ron`: a company each (`super::Maker`).
//! - `interfaces/*.ron`: the names parts meet at (`Interface`), several to a file.
//! - `dials/*.ron`: how an instrument cluster looks (`cluster::Dials`), for the clusters of
//!   that design.
//! - `suspension-kits/*.ron`: what the springs and dampers of a kit do (`super::Suspension`),
//!   whatever car they're made for.
//! - `paints/*.ron`: colours cars and body parts come in (`Paint`), several to a file.
//! - Every other `.ron` file, in whatever folders: a product (`Part`), a stock car (`Trim`)
//!   or an engine family (`Family`), or the room in and under a body (`Space`). Its id is its path (`tire/street.ron` is `tire.street`) unless it states
//!   another. Files of other types are left alone (models beside their parts, notes).
//!
//! The files are read in the order of their paths, so a catalogue is the same on every
//! machine; no order means anything. An error names the file and what's wrong with it.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::{Maker, Suspension};
use crate::catalogue::items::{bellhousing_mount, gearbox_mount};
use crate::chassis::GearboxKind;
use crate::cluster::Dials;
use crate::items::{self, Size};
use crate::physics::brakes::Brake;
use crate::physics::drivetrain::{self, Automatic, MAX_GEARS};
use crate::physics::tire::Compound;
use crate::wheels::TireSize;

pub use engines::*;
pub use geometry::{Geometry, Space};

pub use cars::{
    Chassis, Flares, FloorTunnel, FrontSubframe, Paint, Panel, Pick, Place, RearSubframe, Slots,
    SoundDeadening, Trim, Wheel,
};

/// A file of the catalogue: its path in the folder (with `/` between folders), and its text.
#[derive(Clone, Debug)]
pub struct File {
    pub path: String,
    pub text: String,
}

const ROOT: &str = "catalogue.ron";
const MAKERS: &str = "makers/";
const INTERFACES: &str = "interfaces/";
const DIALS: &str = "dials/";
const KITS: &str = "suspension-kits/";
const PAINTS: &str = "paints/";

/// The `.ron` files in `dir` and its folders, in the order of their paths.
#[cfg(not(target_arch = "wasm32"))]
pub fn read(dir: &std::path::Path) -> Result<Vec<File>, String> {
    fn walk(dir: &std::path::Path, at: &str, files: &mut Vec<File>) -> Result<(), String> {
        let fail = |path: &std::path::Path, e| format!("{}: {e}", path.display());
        for entry in std::fs::read_dir(dir).map_err(|e| fail(dir, e))? {
            let path = entry.map_err(|e| fail(dir, e))?.path();
            let name = (path.file_name().and_then(|name| name.to_str()))
                .ok_or_else(|| format!("{}: not a UTF-8 name", path.display()))?;
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                walk(&path, &format!("{at}{name}/"), files)?;
            } else if name.ends_with(".ron") {
                files.push(File {
                    path: format!("{at}{name}"),
                    text: std::fs::read_to_string(&path).map_err(|e| fail(&path, e))?,
                });
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(dir, "", &mut files)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// `catalogue.ron`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Root {
    /// The trim (its id) a player starts with.
    start: String,
}

/// A name parts meet at (a bolt pattern, a flange…), and what it is. Two parts go together
/// where both name the same one. A name that isn't declared is refused.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Interface {
    name: String,
    is: Meets,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub enum Meets {
    /// A rim's bead seats and a tire's beads, of this diameter (inches).
    Bead { diameter: u8 },
    /// The bolts between an engine and a gearbox, named `<pattern> bellhousing`.
    Bellhousing,
    /// Only its name: made for each other (a car's door hinges, an engine family's head).
    Pattern,
}

/// The kinds of part there are files for: a product's file is `Kind(…)` around the one
/// envelope all kinds share (`Part`), and `Contents` has a list for each.
macro_rules! kinds {
    ($($kind:ident => $list:ident,)*) => {
        // (A chassis is large; there's one of these at a time, taken apart at once.)
        #[allow(clippy::large_enum_variant)]
        #[derive(Deserialize)]
        enum Part {
            $($kind(Product<$kind>),)*
            Trim(Trim),
            Family(Family),
            Space(Space),
        }

        /// What the files say, checked as far as they can be on their own: every name of a
        /// maker or an interface is declared, every id and every product's variants are
        /// there once.
        #[derive(Clone, Debug, Default)]
        pub struct Contents {
            /// The trim (its id) a player starts with.
            pub start: String,
            pub makers: Vec<Maker>,
            /// The clusters' looks, by the files' names.
            pub dials: BTreeMap<String, Dials>,
            pub kits: Vec<Suspension>,
            /// The paint shops' first, else in the order they're listed in.
            pub paints: Vec<Paint>,
            pub trims: Vec<Trim>,
            pub families: Vec<Family>,
            pub spaces: Vec<Space>,
            $(pub $list: Vec<Product<$kind>>,)*
        }

        impl Contents {
            /// Takes in the product `part` from `file`, if it's sound; its id.
            fn add(&mut self, part: Part, file: &File, known: &Known) -> Result<String, String> {
                match part {
                    $(Part::$kind(product) => {
                        let product = known.product(file, product)?;
                        let id = product.id.clone();
                        self.$list.push(product);
                        Ok(id)
                    })*
                    Part::Trim(trim) => {
                        let id = known.own_id(file, &trim.id)?;
                        self.trims.push(Trim {
                            file: file.path.clone(),
                            id: id.clone(),
                            ..trim
                        });
                        Ok(id)
                    }
                    Part::Family(family) => {
                        let id = known.own_id(file, &family.id)?;
                        self.families.push(Family {
                            file: file.path.clone(),
                            ..known.family(file, family)?
                        });
                        Ok(id)
                    }
                    Part::Space(space) => {
                        let id = known.own_id(file, "")?;
                        for geometry in space.parts.values() {
                            known.geometry(file, geometry)?;
                        }
                        self.spaces.push(Space {
                            file: file.path.clone(),
                            ..space
                        });
                        Ok(id)
                    }
                }
            }

            /// Every product's own geometry, by its id and file.
            pub fn geometries(&self) -> Vec<(&str, &str, &Geometry)> {
                let mut all = Vec::new();
                $(all.extend((self.$list.iter()).filter_map(|p| {
                    Some((p.id.as_str(), p.file.as_str(), p.geometry.as_ref()?))
                }));)*
                all
            }

            /// Every product's and trim's id and file.
            pub fn ids(&self) -> Vec<(&str, &str)> {
                let mut ids = Vec::new();
                $(ids.extend((self.$list.iter()).map(|p| (p.id.as_str(), p.file.as_str())));)*
                ids.extend((self.trims.iter()).map(|trim| (trim.id.as_str(), trim.file.as_str())));
                ids.extend((self.families.iter()).map(|made| (made.id.as_str(), made.file.as_str())));
                ids
            }

            /// The file of the product or trim `id` (its id, if there's none).
            pub fn file<'a>(&'a self, id: &'a str) -> &'a str {
                (self.ids().into_iter())
                    .find(|(product, _)| *product == id)
                    .map_or(id, |(_, file)| file)
            }
        }
    };
}

kinds! {
    Tire => tires,
    Rim => rims,
    Seat => seats,
    Horn => horns,
    Knuckle => knuckles,
    Bushings => bushings,
    Plates => plates,
    Gadget => gadgets,
    Cluster => clusters,
    Brake => brakes,
    Spring => springs,
    Damper => dampers,
    AntiRollBar => bars,
    Gearbox => gearboxes,
    FinalDrive => final_drives,
    Differential => differentials,
    Centre => centres,
    Clutch => clutches,
    DriveShafts => drive_shafts,
    PropShaft => prop_shafts,
    Chassis => chassis,
    Panel => panels,
    Flares => flares,
    SoundDeadening => deadenings,
    FrontSubframe => front_subframes,
    RearSubframe => rear_subframes,
    FloorTunnel => tunnels,
    EngineMounts => engine_mounts,
    Block => blocks,
    Crankshaft => crankshafts,
    ConnectingRods => connecting_rods,
    Pistons => pistons,
    HeadGasket => head_gaskets,
    Head => heads,
    Camshafts => camshafts,
    ValveSprings => valve_springs,
    CamPhasers => cam_phasers,
    Porting => portings,
    IntakeManifold => intake_manifolds,
    ThrottleBody => throttle_bodies,
    AirFilter => air_filters,
    Injectors => injectors,
    ExhaustManifold => exhaust_manifolds,
    Turbo => turbos,
    Supercharger => superchargers,
    Intercooler => intercoolers,
    DiverterValve => diverter_valves,
    Flywheel => flywheels,
    LambdaSensor => lambda_sensors,
    KnockSensor => knock_sensors,
    EgtProbe => egt_probes,
    ExhaustPipe => exhaust_pipes,
    Catalyst => catalysts,
    Silencer => silencers,
    Radiator => radiators,
    Ecu => ecus,
}

/// The envelope: what a file says of a product of any kind.
#[derive(Clone, Debug, Deserialize)]
#[serde(
    deny_unknown_fields,
    bound(deserialize = "K: Deserialize<'de>, K::Size: Deserialize<'de>")
)]
pub struct Product<K: Sort> {
    /// The file it's from (its path in the catalogue's folder), for errors.
    #[serde(skip)]
    pub file: String,
    /// Its id, where it isn't the file's path's (a file moved keeps its items so).
    #[serde(default)]
    pub id: String,
    /// The company that makes it (its id: `makers/<id>.ron`).
    pub maker: String,
    /// What it's called, for people.
    pub name: String,
    /// The box it's packed in: length, width, height (m).
    pub packed: [f32; 3],
    /// What it weighs in a trunk (kg) and costs (cents), unless a variant says otherwise.
    pub mass: f32,
    #[serde(default)]
    pub price: u32,
    /// The interfaces it goes on (any one of them; none: any place for its kind).
    #[serde(default)]
    pub interfaces: Vec<String>,
    /// Its own geometry, if it has any yet.
    #[serde(default)]
    pub geometry: Option<Geometry>,
    /// What its kind of part says of itself.
    pub data: K,
    /// The sizes and versions it's sold in (none for a kind made in one form: `one_form`).
    #[serde(default = "Vec::new")]
    pub variants: Vec<Variant<K::Size>>,
}

/// One buyable size or version of a product: only what makes it itself.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant<S> {
    /// What it's called and saved by; none: as sizes of its kind are written (`Sort::name`).
    #[serde(default)]
    pub name: Option<String>,
    pub size: S,
    /// Its own mass (kg) and price (cents), where they aren't the product's.
    #[serde(default)]
    pub mass: Option<f32>,
    #[serde(default)]
    pub price: Option<u32>,
}

/// A kind of part's own block in a product's file, and the size its variants have.
pub trait Sort {
    type Size;
    /// It comes in sizes; else in one form, without variants (`one_form`).
    const SIZED: bool = true;
    /// The size as the catalogue has it (`items::Variant::size`).
    fn size(size: &Self::Size) -> Size;
    /// How such a size is written, if there's a usual way.
    fn name(size: &Self::Size) -> Option<String> {
        Some(Self::size(size).label())
    }
    /// The interface a part has by its size: its name, and what it must be declared as.
    fn interface(size: &Self::Size) -> Option<(String, Meets)>;
    /// The interfaces its block names, and what they must be declared as.
    fn interfaces(&self) -> Vec<(String, Meets)> {
        Vec::new()
    }
    /// What's wrong with the block, if anything.
    fn wrong(&self) -> Option<String>;
    /// What's wrong with a size, if anything.
    fn wrong_size(size: &Self::Size) -> Option<String>;
}

/// A tire: its compound (each tire has its own), in sizes that go on rims of their diameter
/// (`bead.<inches>`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tire {
    /// The compound's short name, for a wheel's label ("205/55 R16 street").
    pub compound: String,
    pub about: String,
    pub rubber: Compound,
}

impl Sort for Tire {
    type Size = TireSize;

    fn size(size: &TireSize) -> Size {
        Size::Tire(*size)
    }

    fn interface(size: &TireSize) -> Option<(String, Meets)> {
        let diameter = size.rim;
        Some((format!("bead.{diameter}"), Meets::Bead { diameter }))
    }

    fn wrong(&self) -> Option<String> {
        let r = &self.rubber;
        let figures = [
            r.grip,
            r.peak_angle,
            r.peak_ratio,
            r.c_lat,
            r.c_long,
            r.best,
            r.cold,
            r.overheat,
            r.life,
            r.rolling,
            r.wet,
        ];
        (figures.iter().any(|x| !x.is_finite() || *x <= 0.0))
            .then(|| "every figure of a rubber is above 0".into())
    }

    fn wrong_size(size: &TireSize) -> Option<String> {
        let fine = (100..=400).contains(&size.width)
            && (20..=90).contains(&size.aspect)
            && (10..=24).contains(&size.rim);
        (!fine).then(|| format!("{} isn't a tire's size", size.label()))
    }
}

/// A rim, in sizes whose bead seats take tires of their diameter (`bead.<inches>`). On a
/// car it weighs what its size says (`wheels::Rim::mass`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rim {}

impl Sort for Rim {
    type Size = crate::wheels::Rim;

    fn size(size: &Self::Size) -> Size {
        Size::Rim(*size)
    }

    fn interface(size: &Self::Size) -> Option<(String, Meets)> {
        let diameter = size.diameter;
        Some((format!("bead.{diameter}"), Meets::Bead { diameter }))
    }

    fn wrong(&self) -> Option<String> {
        None
    }

    fn wrong_size(size: &Self::Size) -> Option<String> {
        let fine = (10..=24).contains(&size.diameter) && (30..=150).contains(&size.width);
        (!fine).then(|| format!("{} isn't a rim's size", size.label()))
    }
}

/// The size of a part that comes in one form: there's none.
#[derive(Clone, Copy, Debug, Deserialize)]
pub enum OneForm {}

/// Makes a block a kind of part that comes in one form; `$wrong`: what's wrong with one, if
/// anything (`Sort::wrong`); `$interfaces`: those its block names (`Sort::interfaces`).
macro_rules! one_form {
    ($kind:ty, $wrong:expr) => {
        one_form!($kind, $wrong, |_| Vec::new());
    };
    ($kind:ty, $wrong:expr, $interfaces:expr) => {
        impl Sort for $kind {
            type Size = OneForm;
            const SIZED: bool = false;

            fn size(size: &OneForm) -> Size {
                match *size {}
            }

            fn interface(size: &OneForm) -> Option<(String, Meets)> {
                match *size {}
            }

            fn interfaces(&self) -> Vec<(String, Meets)> {
                let interfaces: fn(&Self) -> Vec<(String, Meets)> = $interfaces;
                interfaces(self)
            }

            fn wrong(&self) -> Option<String> {
                let wrong: fn(&Self) -> Option<String> = $wrong;
                wrong(self)
            }

            fn wrong_size(size: &OneForm) -> Option<String> {
                match *size {}
            }
        }
    };
}

// (After the macro, which they use.)
mod cars;
mod engines;
mod geometry;

/// `Some(why)` unless `fine`.
fn unless(fine: bool, why: &str) -> Option<String> {
    (!fine).then(|| why.into())
}

/// A seat, for any car's place of its kind.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seat {
    pub place: items::Seat,
}
one_form!(Seat, |_| None);

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Horn {
    pub sound: items::Horn,
}
one_form!(Horn, |_| None);

/// A front corner's steering knuckle, any car's: factors on the chassis' steering lock and
/// Ackermann (`Does::Knuckle`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Knuckle {
    pub lock: f32,
    pub ackermann: f32,
}
one_form!(Knuckle, |knuckle| unless(
    (0.5..=2.0).contains(&knuckle.lock) && (-1.0..=2.0).contains(&knuckle.ackermann),
    "a knuckle's lock is 0.5 to 2 times the chassis', its Ackermann -1 to 2 times"
));

/// The suspension's bushings: how much they give (`Does::Bushings`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bushings {
    pub give: f32,
}
one_form!(Bushings, |bushings| unless(
    (0.0..=3.0).contains(&bushings.give),
    "bushings give 0 to 3 times what the chassis' own do"
));

/// Camber and caster plates: how much further the front's camber goes (degrees,
/// `Does::Plates`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plates {
    pub camber: f32,
}
one_form!(Plates, |plates| unless(
    (0.0..=5.0).contains(&plates.camber),
    "plates give 0 to 5 degrees more camber"
));

/// A sensor on the car, a gauge, or the laptop.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gadget {
    pub does: items::Gadget,
}
one_form!(Gadget, |_| None);

/// An instrument cluster: its scales (`cluster::Cluster`), and its look, a file of
/// `dials/`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cluster {
    pub speedo: u16,
    pub revs: u16,
    pub red: u16,
    pub dials: String,
}
one_form!(Cluster, |cluster| unless(
    (20..=1000).contains(&cluster.speedo)
        && (1000..=30000).contains(&cluster.revs)
        && cluster.red <= cluster.revs,
    "a speedometer goes to 20 to 1000 km/h, a rev counter to 1000 to 30000 rpm, its red band \
     from somewhere on it"
));

one_form!(Brake, |brake| {
    let figures = [brake.torque, brake.heat, brake.fade, brake.life];
    let fine = (figures.iter().chain(&brake.cooling)).all(|x| x.is_finite() && *x > 0.0)
        && (10..=24).contains(&brake.min_rim);
    unless(
        fine,
        "every figure of a brake is above 0, its rims 10 to 24 inches",
    )
});

/// A setting's range, and where it starts (`items::Knob`).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub low: f32,
    pub high: f32,
    pub default: f32,
}

impl Setting {
    fn fine(&self) -> bool {
        self.low <= self.default && self.default <= self.high
    }
}

/// A spring made for a chassis, of a suspension kit (a file of `suspension-kits/`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spring {
    pub kit: String,
    /// The ride height its perch sets (mm over the design height), if it can be set.
    #[serde(default)]
    pub height: Option<Setting>,
}
one_form!(Spring, |spring| unless(
    spring.height.is_none_or(|height| height.fine()),
    "a setting starts within its range"
));

/// A damper made for a chassis, of a suspension kit.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Damper {
    pub kit: String,
}
one_form!(Damper, |_| None);

/// An axle's anti-roll bars, made for a chassis: solid ones, by their diameters (mm; 0:
/// none at all).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AntiRollBar {
    pub axle: Axle,
    /// The roll stiffness a 20 mm bar gives the axle (`RollBar::rate`).
    pub rate: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub enum Axle {
    Front,
    Rear,
}

impl Sort for AntiRollBar {
    type Size = u8;

    fn size(size: &u8) -> Size {
        Size::Bar(*size)
    }

    fn interface(_: &u8) -> Option<(String, Meets)> {
        None
    }

    fn wrong(&self) -> Option<String> {
        let why = "a bar's rate is above 0";
        unless(self.rate.is_finite() && self.rate > 0.0, why)
    }

    fn wrong_size(size: &u8) -> Option<String> {
        (*size > 60).then(|| format!("a bar of {size} mm"))
    }
}

/// A gearbox (`chassis::Gearbox`, whose name and mass are the product's), and the parts
/// that go into its slots where nothing says which (`SlotDef::stock`). It goes on its
/// engine's bellhousing if it's transverse, else on the shell: both follow from the block.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gearbox {
    pub kind: GearboxKind,
    pub bellhousing: String,
    #[serde(default)]
    pub transfer: bool,
    pub gears: Vec<f32>,
    pub reverse: f32,
    pub clutch_torque: f32,
    pub torque: f32,
    pub shift_time: f32,
    pub engage_time: f32,
    #[serde(default)]
    pub dogs: bool,
    #[serde(default)]
    pub automatic: Option<Automatic>,
    /// Its stock differential (a part's id): all but an inline one have one in them.
    #[serde(default)]
    pub differential: Option<String>,
    /// Its stock centre coupling (a part's id), if it has a transfer output.
    #[serde(default)]
    pub centre: Option<String>,
}

impl Gearbox {
    /// Where it goes: on an engine of its pattern, or on the shell.
    pub fn mount(&self) -> String {
        match self.kind {
            GearboxKind::Transverse => bellhousing_mount(&self.bellhousing),
            kind => gearbox_mount(kind),
        }
    }
}
one_form!(
    Gearbox,
    |made| {
        let figures = [made.reverse, made.clutch_torque, made.torque];
        let fine = (made.gears.iter().chain(&figures)).all(|x| x.is_finite() && *x > 0.0)
            && [made.shift_time, made.engage_time]
                .iter()
                .all(|x| x.is_finite() && *x >= 0.0);
        let inline = made.kind == GearboxKind::Inline;
        unless(
            (1..=MAX_GEARS).contains(&made.gears.len()),
            "a gearbox has 1 gear at least, and only so many",
        )
        .or_else(|| unless(fine, "a gearbox's ratios and torques are above 0"))
        .or_else(|| {
            unless(
                made.differential.is_none() == inline,
                "every gearbox but an inline one has a differential in it",
            )
        })
        .or_else(|| {
            unless(
                made.centre.is_some() == made.transfer,
                "a centre coupling goes with a transfer output",
            )
        })
    },
    |made| {
        let bolts = (bellhousing_mount(&made.bellhousing), Meets::Bellhousing);
        match made.kind {
            GearboxKind::Transverse => vec![bolts],
            _ => vec![bolts, (made.mount(), Meets::Pattern)],
        }
    }
);

/// A final drive, any gearbox's, its ratio set as it's fitted.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinalDrive {
    pub ratio: Setting,
}
one_form!(FinalDrive, |made| unless(
    made.ratio.fine() && made.ratio.low > 0.0,
    "a ratio is above 0 and starts within its range"
));

/// A differential, for a gearbox or a subframe's mount.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Differential {
    pub limited_slip: bool,
}
one_form!(Differential, |_| None);

/// A centre coupling (`Does::Centre`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Centre {
    /// The share of the torque to the axle its gearbox drives.
    pub front: f32,
    pub coupling: drivetrain::Differential,
}
one_form!(Centre, |centre| unless(
    (0.0..=1.0).contains(&centre.front),
    "a centre coupling's front share is 0 to 1"
));

/// A clutch: how much more torque than the gearbox's own it passes (`super::Clutch`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clutch {
    pub torque: f32,
}
one_form!(Clutch, |clutch| unless(
    clutch.torque.is_finite() && clutch.torque > 0.0,
    "a clutch passes some torque"
));

/// A pair of drive shafts made for a chassis, and the most torque each takes for good (N·m).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DriveShafts {
    pub torque: f32,
}
one_form!(DriveShafts, |shafts| unless(
    shafts.torque.is_finite() && shafts.torque > 0.0,
    "shafts take some torque"
));

/// A prop shaft made for a chassis, along its floor's tunnel, and the most torque it takes
/// for good (N·m).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropShaft {
    pub torque: f32,
}
one_form!(PropShaft, |shaft| unless(
    shaft.torque.is_finite() && shaft.torque > 0.0,
    "a shaft takes some torque"
));

/// What `files` say.
pub fn parse(files: &[File]) -> Result<Contents, String> {
    let mut contents = Contents::default();
    let mut start = None;
    let mut interfaces = BTreeMap::new();
    let mut parts = Vec::new();
    for file in files {
        let at = |why: String| format!("{}: {why}", file.path);
        if file.path == ROOT {
            start = Some(ron_of::<Root>(file)?.start);
        } else if let Some(name) = file.path.strip_prefix(MAKERS) {
            let maker = Maker {
                id: id_of(name).map_err(at)?,
                ..ron_of(file)?
            };
            if maker.kinds.is_empty() {
                return Err(at("a maker makes something (`kinds`)".into()));
            }
            contents.makers.push(maker);
        } else if file.path.starts_with(INTERFACES) {
            for Interface { name, is } in ron_of::<Vec<Interface>>(file)? {
                if interfaces.insert(name.clone(), is).is_some() {
                    return Err(at(format!("the interface {name} is declared twice")));
                }
            }
        } else if let Some(name) = file.path.strip_prefix(DIALS) {
            let dials: Dials = ron_of(file)?;
            if dials.clone().within_slot() != dials {
                return Err(at("the dials don't fit into a dashboard's slot".into()));
            }
            contents.dials.insert(id_of(name).map_err(at)?, dials);
        } else if let Some(name) = file.path.strip_prefix(KITS) {
            contents.kits.push(Suspension {
                id: id_of(name).map_err(at)?,
                ..ron_of(file)?
            });
        } else if file.path.starts_with(PAINTS) {
            for paint in ron_of::<Vec<Paint>>(file)? {
                if !fine_id(&paint.id) {
                    return Err(at(format!("{:?} is no id ({ID})", paint.id)));
                }
                if contents.paints.iter().any(|other| other.id == paint.id) {
                    return Err(at(format!("the paint {} is there twice", paint.id)));
                }
                contents.paints.push(paint);
            }
        } else {
            parts.push((file, ron_of::<Part>(file)?));
        }
    }
    contents.paints.sort_by_key(|paint| !paint.shop);
    contents.start = start.ok_or_else(|| format!("no {ROOT}"))?;
    let known = Known {
        makers: contents.makers.clone(),
        interfaces,
    };
    let mut ids = BTreeMap::new();
    for (file, part) in parts {
        let id = contents.add(part, file, &known)?;
        if let Some(other) = ids.insert(id, &file.path) {
            return Err(format!("{}: the same id as {other}", file.path));
        }
    }
    for cluster in &contents.clusters {
        let look = &cluster.data.dials;
        if !contents.dials.contains_key(look) {
            return Err(format!("{}: there are no dials {look:?}", cluster.file));
        }
    }
    let springs = (contents.springs.iter()).map(|spring| (&spring.file, &spring.data.kit));
    let dampers = (contents.dampers.iter()).map(|damper| (&damper.file, &damper.data.kit));
    for (file, kit) in springs.chain(dampers) {
        if !contents.kits.iter().any(|made| made.id == *kit) {
            return Err(format!("{file}: there's no suspension kit {kit:?}"));
        }
    }
    Ok(contents)
}

/// The names declared, that a product may use.
struct Known {
    makers: Vec<Maker>,
    interfaces: BTreeMap<String, Meets>,
}

impl Known {
    /// The id of what's in `file`: the `stated` one, else its path's.
    fn own_id(&self, file: &File, stated: &str) -> Result<String, String> {
        let id = match stated {
            "" => id_of(&file.path),
            _ if fine_id(stated) => Ok(stated.into()),
            _ => Err(format!("{stated:?} is no id ({ID})")),
        };
        id.map_err(|why| format!("{}: {why}", file.path))
    }

    /// `family` from `file`, if it's sound.
    fn family(&self, file: &File, family: Family) -> Result<Family, String> {
        let at = |why: String| format!("{}: {why}", file.path);
        let bolts = bellhousing_mount(&family.bellhousing);
        if self.interfaces.get(&bolts) != Some(&Meets::Bellhousing) {
            return Err(at(format!("the interface {bolts:?} isn't declared")));
        }
        let figures = [
            family.size.as_slice(),
            &[family.mass, engines::mm(family.primaries)],
            family.shape.figures().as_slice(),
        ]
        .concat();
        if !figures.iter().all(|x| x.is_finite() && *x > 0.0) {
            return Err(at(
                "a family has a size, a mass, a length of primaries and a shape".into(),
            ));
        }
        Ok(family)
    }

    /// Whether every one of `names` is an interface that's declared.
    fn declared<'a>(
        &self,
        file: &File,
        names: impl Iterator<Item = &'a String>,
    ) -> Result<(), String> {
        let mut names = names;
        match names.find(|name| !self.interfaces.contains_key(*name)) {
            Some(name) => Err(format!(
                "{}: the interface {name:?} isn't declared",
                file.path
            )),
            None => Ok(()),
        }
    }

    /// Whether `geometry` from `file` is sound.
    fn geometry(&self, file: &File, geometry: &Geometry) -> Result<(), String> {
        self.declared(file, geometry.interfaces())?;
        (geometry.made()).map_or_else(|why| Err(format!("{}: {why}", file.path)), |_| Ok(()))
    }

    /// `product` from `file`, its id and its variants' names settled, if it's sound.
    fn product<K: Sort>(&self, file: &File, product: Product<K>) -> Result<Product<K>, String> {
        let at = |why: String| format!("{}: {why}", file.path);
        let mut product = product;
        product.file = file.path.clone();
        product.id = self.own_id(file, &product.id)?;
        if !self.makers.iter().any(|maker| maker.id == product.maker) {
            return Err(at(format!("there's no maker {:?}", product.maker)));
        }
        self.declared(file, product.interfaces.iter())?;
        if let Some(geometry) = &product.geometry {
            self.geometry(file, geometry)?;
        }
        for (name, meets) in product.data.interfaces() {
            if self.interfaces.get(&name) != Some(&meets) {
                return Err(at(format!(
                    "it needs the interface {name:?}, declared as {meets:?}"
                )));
            }
        }
        if let Some(why) = product.data.wrong() {
            return Err(at(why));
        }
        let weighs = |mass: f32| mass.is_finite() && mass >= 0.0;
        if !weighs(product.mass) || !(product.packed.iter()).all(|x| x.is_finite() && *x > 0.0) {
            return Err(at("a part has a size and a mass".into()));
        }
        if K::SIZED == product.variants.is_empty() {
            return Err(at(match K::SIZED {
                true => "it comes in one variant at least".into(),
                false => "a part of its kind comes in one form, without variants".into(),
            }));
        }
        let mut names: Vec<String> = Vec::new();
        for variant in &mut product.variants {
            let name = (variant.name.take().or_else(|| K::name(&variant.size)))
                .ok_or_else(|| at("a variant has no name".into()))?;
            if names.contains(&name) {
                return Err(at(format!("the variant {name} is there twice")));
            }
            if let Some(why) = K::wrong_size(&variant.size) {
                return Err(at(why));
            }
            if variant.mass.is_some_and(|mass| !weighs(mass)) {
                return Err(at(format!("the variant {name} has no mass")));
            }
            if let Some((interface, meets)) = K::interface(&variant.size)
                && self.interfaces.get(&interface) != Some(&meets)
            {
                return Err(at(format!(
                    "the variant {name} needs the interface {interface:?}, declared as {meets:?}"
                )));
            }
            variant.name = Some(name.clone());
            names.push(name);
        }
        Ok(product)
    }
}

/// What an id is made of.
const ID: &str = "lower case letters, digits, dashes, and dots between its words";

fn fine_id(id: &str) -> bool {
    id.split('.').all(|word| {
        !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    })
}

/// The id a file's path makes: `tire/street.ron` is `tire.street`.
fn id_of(path: &str) -> Result<String, String> {
    let id = path.trim_end_matches(".ron").replace('/', ".");
    if fine_id(&id) {
        Ok(id)
    } else {
        Err(format!("the path makes no id ({ID})"))
    }
}

/// What `file` holds, or where it doesn't.
fn ron_of<T: for<'de> Deserialize<'de>>(file: &File) -> Result<T, String> {
    use ron::extensions::Extensions;
    // `Tire(maker: …)` for a product, and an override's value without `Some`.
    ron::Options::default()
        .with_default_extension(Extensions::UNWRAP_VARIANT_NEWTYPES | Extensions::IMPLICIT_SOME)
        .from_str(&file.text)
        .map_err(|e| format!("{}:{e}", file.path))
}
