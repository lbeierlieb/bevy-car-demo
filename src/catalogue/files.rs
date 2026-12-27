//! The catalogue's files: `catalogue/` in the repo, or the folder the server is given. RON,
//! read only by the server (and the tests): the game gets the catalogue over the wire.
//!
//! - `catalogue.ron`: what's true of the whole catalogue (`Root`).
//! - `makers/*.ron`: a company each (`super::Maker`).
//! - `interfaces/*.ron`: the names parts meet at (`Interface`), several to a file.
//! - `dials/*.ron`: how an instrument cluster looks (`cluster::Look`), for the clusters of
//!   that design.
//! - `shops/*.ron`: a kind of shop that works on parts each (`shops::PartsShop`).
//! - `paints/*.ron`: colours cars and body parts come in (`Paint`), several to a file.
//! - Every other `.ron` file, in whatever folders: a product (`Part`), a stock car (`Trim`)
//!   or an engine family (`Family`), or the room in and under a body (`Space`). Its id is its path (`tire/street.ron` is `tire.street`) unless it states
//!   another. Files of other types are left alone (models beside their parts, notes).
//!
//! The files are read in the order of their paths, so a catalogue is the same on every
//! machine; no order means anything. An error names the file and what's wrong with it.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::Maker;
use crate::catalogue::items::{bellhousing_mount, gearbox_mount};
use crate::chassis::{BarRun, Case, GearboxKind, Plates, Shifts};
use crate::cluster::Look;
use crate::items::{self, Size};
use crate::physics::brakes::{self, Disc as BrakeDisc, Master, Pads as BrakePads};
use crate::physics::drivetrain::{self, Coupler, MAX_GEARS, Slip};
use crate::physics::exhaust::{Pipe, Piping, Stage};
use crate::physics::springs::{self, Damper, Spring};
use crate::physics::tire::Compound;
use crate::shops::{PartsShop, ShopKind};
use crate::wheels::{
    Bolts, Category, Construction, LOAD_INDICES, Material, Rating, SpeedIndex, TireSize,
};

pub use engines::*;
pub use geometry::{Geometry, Space};

pub use cars::{
    Chassis, Figures, Flares, FloorTunnel, FrontSubframe, Paint, Panel, Pick, Place, RearSubframe,
    Seat, Slots, SoundDeadening, Trim, Wheel,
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
const PAINTS: &str = "paints/";
const SHOPS: &str = "shops/";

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
    /// A hub's studs and the wheel's holes for them: how many, on a circle of this diameter
    /// (mm; a centre lock's one nut on none), named `bolts.<studs>x<circle>`.
    Bolts { studs: u8, circle: f32 },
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
            pub dials: BTreeMap<String, Look>,
            /// The paint shops' first, else in the order they're listed in.
            pub paints: Vec<Paint>,
            pub trims: Vec<Trim>,
            pub families: Vec<Family>,
            pub spaces: Vec<Space>,
            pub shops: Vec<PartsShop>,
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
    Hub => hubs,
    Bushings => bushings,
    TopMounts => top_mounts,
    Gadget => gadgets,
    Cluster => clusters,
    Caliper => calipers,
    BrakeDisc => discs,
    BrakePads => pads,
    MasterCylinder => master_cylinders,
    BrakeBooster => boosters,
    BrakeValve => brake_valves,
    BrakeDucts => brake_ducts,
    FuelTank => fuel_tanks,
    FuelPump => fuel_pumps,
    Spring => springs,
    Damper => dampers,
    AntiRollBar => bars,
    Gearbox => gearboxes,
    AxleDrive => axle_drives,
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
    Injectors => injectors,
    DirectInjectors => direct_injectors,
    HighPressurePump => high_pressure_pumps,
    ExhaustManifold => exhaust_manifolds,
    Turbo => turbos,
    Supercharger => superchargers,
    Intercooler => intercoolers,
    DiverterValve => diverter_valves,
    Flywheel => flywheels,
    LambdaSensor => lambda_sensors,
    KnockSensor => knock_sensors,
    EgtProbe => egt_probes,
    MapSensor => map_sensors,
    BoostSolenoid => boost_solenoids,
    FlexSensor => flex_sensors,
    Exhaust => exhausts,
    Intake => intakes,
    Radiator => radiators,
    Fans => fans,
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
    /// What it weighs (kg; none only for a kind whose sizes say so: `Sort::weighs`) and costs
    /// (cents), unless a variant says otherwise.
    #[serde(default)]
    pub mass: Option<f32>,
    #[serde(default)]
    pub price: u32,
    /// The interfaces it goes on (any one of them; none: any place for its kind).
    #[serde(default)]
    pub interfaces: Vec<String>,
    /// Its own geometry, if it has any.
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
    /// A tire's load and speed indices in a size.
    fn rating(_: &Self::Size) -> Option<Rating> {
        None
    }
    /// The interfaces a part has by its size: their names, and what they must be declared as.
    fn by_size(_: &Self::Size) -> Vec<(String, Meets)> {
        Vec::new()
    }
    /// What one of `size` weighs (kg), where its file doesn't say, if its kind has a rule for it.
    fn weighs(&self, _: &Self::Size) -> Option<f32> {
        None
    }
    /// Whether what it weighs is worked out of the rest of its file, which then doesn't say.
    fn reckoned(&self) -> bool {
        false
    }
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
    /// What it's made for.
    pub category: Category,
    /// The compound's short name, for a wheel's label ("205/55 R16 street").
    pub compound: String,
    pub about: String,
    pub construction: Construction,
    pub rubber: Compound,
}

/// A tire's size, and the load and speed indices it's made with in it.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rated {
    pub width: u16,
    pub aspect: u8,
    pub rim: u8,
    pub load: u8,
    pub speed: SpeedIndex,
}

impl Rated {
    pub fn tire(&self) -> TireSize {
        TireSize {
            width: self.width,
            aspect: self.aspect,
            rim: self.rim,
        }
    }
}

impl Sort for Tire {
    type Size = Rated;

    fn size(size: &Rated) -> Size {
        Size::Tire(size.tire())
    }

    fn rating(size: &Rated) -> Option<Rating> {
        Some(Rating {
            load: size.load,
            speed: size.speed,
        })
    }

    fn by_size(size: &Rated) -> Vec<(String, Meets)> {
        vec![bead(size.rim)]
    }

    fn weighs(&self, size: &Rated) -> Option<f32> {
        Some(size.tire().mass() * self.construction.weight)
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
        let built = [self.construction.stiffness, self.construction.weight];
        (figures.iter().any(|x| !x.is_finite() || *x <= 0.0))
            .then(|| "every figure of a rubber is above 0".into())
            .or_else(|| {
                unless(
                    built.iter().all(|x| (0.5..=2.0).contains(x)),
                    "a tire's construction is 0.5 to 2 times what its size makes it",
                )
            })
    }

    fn wrong_size(size: &Rated) -> Option<String> {
        let fine = (100..=400).contains(&size.width)
            && (20..=90).contains(&size.aspect)
            && (10..=24).contains(&size.rim)
            && LOAD_INDICES.contains(&size.load);
        (!fine).then(|| format!("{} isn't a tire's size", size.tire().label()))
    }
}

/// The interface of the bead seats of rims of `diameter` (inches), and of tires for them.
fn bead(diameter: u8) -> (String, Meets) {
    (format!("bead.{diameter}"), Meets::Bead { diameter })
}

/// A hub's bolt pattern as an interface.
fn bolt_circle(bolts: Bolts) -> (String, Meets) {
    let circle = f32::from(bolts.circle) / 10.0;
    let studs = bolts.studs;
    (bolts.interface(), Meets::Bolts { studs, circle })
}

/// A wheel design, in the fitments it's made in. What each weighs follows from its material and
/// size (`wheels::Rim::mass`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rim {
    pub material: Material,
    /// How it's drawn.
    pub look: crate::rims::RimLook,
}

/// A size and how it goes on: its diameter (inches), its width (tenths of an inch), its offset
/// ET (mm: how far its middle is inside of where it meets the hub), the hubs' bolt pattern it's
/// drilled for, and its bore (mm). Its bead seats take tires of its diameter (`bead.<inches>`).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fitment {
    pub diameter: u8,
    pub width: u8,
    pub et: i16,
    pub bolts: Bolts,
    pub bore: f32,
}

impl Fitment {
    pub fn rim(&self) -> crate::wheels::Rim {
        crate::wheels::Rim {
            diameter: self.diameter,
            width: self.width,
            et: self.et,
            bolts: self.bolts,
            bore: tenths(self.bore),
        }
    }
}

/// `mm` in tenths.
fn tenths(mm: f32) -> u16 {
    (mm * 10.0).round() as u16
}

impl Sort for Rim {
    type Size = Fitment;

    fn size(size: &Fitment) -> Size {
        Size::Rim(size.rim())
    }

    fn by_size(size: &Fitment) -> Vec<(String, Meets)> {
        vec![bead(size.diameter), bolt_circle(size.bolts)]
    }

    fn weighs(&self, size: &Fitment) -> Option<f32> {
        Some(size.rim().mass(self.material))
    }

    fn wrong(&self) -> Option<String> {
        unless(
            self.look.fine(),
            "a rim has 3 to 24 spokes or slots, taking up some of its circle",
        )
    }

    fn wrong_size(size: &Fitment) -> Option<String> {
        let fine = (10..=24).contains(&size.diameter)
            && (30..=150).contains(&size.width)
            && (-60..=90).contains(&size.et)
            && (40.0..=200.0).contains(&size.bore);
        (!fine).then(|| format!("{} isn't a rim's size", size.rim().fitment()))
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

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Horn {
    pub sound: items::Horn,
}
one_form!(Horn, |_| None);

/// The upright at a chassis' corner: a front one's steering knuckle, a rear one's hub carrier.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Knuckle {
    /// The interface of the hubs that go into it, and that of the brake's caliper (or a drum's
    /// plate) on it.
    pub hub: String,
    pub caliper: String,
    /// Where the arms hold it, where it isn't as arms of its kind usually do: only for the room
    /// it takes (`geometry::wheels::upright`).
    #[serde(default)]
    pub joints: Option<Joints>,
    /// A steering knuckle's: how its steering arm turns the wheel. None: it doesn't steer.
    #[serde(default)]
    pub steering: Option<Steering>,
}

/// Where an upright's lower ball joint is and its upper one (a strut's clamp), out and up from the
/// middle of the hub's bearing (mm).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Joints {
    pub lower: [f32; 2],
    pub upper: [f32; 2],
}

/// `chassis::Chassis`' `max_steer` (radians) and `ackermann` (per cent), as a car's front
/// knuckles make them.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Steering {
    pub lock: f32,
    pub ackermann: f32,
}
one_form!(
    Knuckle,
    |knuckle| unless(
        knuckle.steering.is_none_or(|made| {
            (0.1..=1.2).contains(&made.lock) && (-100.0..=150.0).contains(&made.ackermann)
        }),
        "a knuckle's lock is 0.1 to 1.2 radians, its Ackermann -100 to 150 per cent"
    )
    .or_else(|| {
        let joints = knuckle.joints.map_or([0.0; 4], |made| {
            [made.lower, made.upper]
                .concat()
                .try_into()
                .unwrap_or([0.0; 4])
        });
        unless(
            joints.iter().all(|mm: &f32| mm.abs() <= 500.0),
            "a knuckle's joints are within 500 mm of its bearing",
        )
    }),
    |knuckle| [&knuckle.hub, &knuckle.caliper]
        .map(|name| (name.clone(), Meets::Pattern))
        .to_vec()
);

/// A hub, for a knuckle's (or a rear carrier's) bearing: what its wheels bolt to.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hub {
    /// Its studs, and the diameter of the centre a wheel's bore goes over (mm).
    pub bolts: Bolts,
    pub bore: f32,
    /// How far its face, which the wheel meets, stands out of the middle of its bearing (mm).
    pub face: f32,
    /// The interface of the drive shaft that goes into it (none: only for an axle never driven).
    #[serde(default)]
    pub splines: Option<String>,
}
one_form!(
    Hub,
    |hub| unless(
        (20.0..=200.0).contains(&hub.bore) && (0.0..=200.0).contains(&hub.face),
        "a hub's centre is 20 to 200 mm across, its face 0 to 200 mm out"
    ),
    |hub| {
        let splines = hub
            .splines
            .iter()
            .map(|name| (name.clone(), Meets::Pattern));
        std::iter::once(bolt_circle(hub.bolts))
            .chain(splines)
            .collect()
    }
);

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

/// The front's top mounts: rubber ones, or camber and caster plates (`Does::TopMounts`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopMounts {
    #[serde(default)]
    pub plates: Option<Plates>,
}
one_form!(TopMounts, |made| unless(
    made.plates.is_none_or(|plates| {
        let [low, high] = plates.caster;
        (0.0..=8.0).contains(&plates.further_in)
            && (0.0..=8.0).contains(&plates.further_out)
            && (-5.0..=0.0).contains(&low)
            && (0.0..=5.0).contains(&high)
    }),
    "plates give 0 to 8 degrees more camber either way, and up to 5 degrees of caster"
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

impl Cluster {
    pub fn with(&self, look: &Look) -> crate::cluster::Cluster {
        crate::cluster::Cluster {
            speedo: self.speedo,
            revs: self.revs,
            red: self.red,
            look: look.clone(),
        }
    }
}
one_form!(Cluster, |cluster| unless(
    (20..=1000).contains(&cluster.speedo)
        && (1000..=30000).contains(&cluster.revs)
        && cluster.red <= cluster.revs,
    "a speedometer goes to 20 to 1000 km/h, a rev counter to 1000 to 30000 rpm, its red band \
     from somewhere on it"
));

/// A brake caliper, or a drum's backing plate with its wheel cylinder (`brakes::Caliper`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Caliper {
    pub acts: brakes::Acts,
    pub pistons: u8,
    pub bore: f32,
    pub takes: [f32; 2],
    /// The interface of the pads (or shoes) that go into it, and how high they are (mm).
    pub pads: String,
    pub pad: f32,
    pub at: f32,
    pub body: brakes::Room,
    pub color: [f32; 3],
}

impl Caliper {
    pub fn figures(&self) -> brakes::Caliper {
        brakes::Caliper {
            acts: self.acts,
            pistons: self.pistons,
            bore: self.bore,
            takes: self.takes,
            pad: self.pad,
            at: self.at,
            body: self.body,
            color: self.color,
        }
    }
}
one_form!(
    Caliper,
    |caliper| unless(
        caliper.figures().fine(),
        "a caliper has 1 to 12 pistons (a fixed one an even number) of 5 to 100 mm, on discs of \
         100 to 500 mm, and stays within 300 mm of them"
    ),
    |caliper| vec![(caliper.pads.clone(), Meets::Pattern)]
);

/// (It goes on hubs of its bolts: its interface follows from them.)
impl Sort for BrakeDisc {
    type Size = OneForm;
    const SIZED: bool = false;

    fn size(size: &OneForm) -> Size {
        match *size {}
    }

    fn interfaces(&self) -> Vec<(String, Meets)> {
        vec![bolt_circle(self.bolts)]
    }

    fn wrong(&self) -> Option<String> {
        unless(
            self.fine(),
            "a brake disc is 100 to 500 mm across and 3 to 120 thick (a drum: deep, its wall 2 to \
             40), its bore 20 to 200, and cools 0.1 to 10 times as well as others",
        )
    }

    fn wrong_size(size: &OneForm) -> Option<String> {
        match *size {}
    }
}
one_form!(BrakePads, |pads| unless(
    pads.fine(),
    "pads have a friction of 0.05 to 1.5, fade from 300 to 2000 K, and keep a share of it"
));

/// The master cylinder (`brakes::Master`).
pub type MasterCylinder = Master;
one_form!(MasterCylinder, |made| unless(
    made.fine(),
    "a master cylinder is 8 to 60 mm wide, and the rear brakes get a share of its pressure"
));
/// The brake booster (`brakes::Booster`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrakeBooster {
    pub gain: f32,
    pub diameter: f32,
    pub depth: f32,
    /// The interface of the master cylinders that bolt onto it.
    pub master: String,
}

impl BrakeBooster {
    pub fn figures(&self) -> brakes::Booster {
        brakes::Booster {
            gain: self.gain,
            diameter: self.diameter,
            depth: self.depth,
        }
    }
}
one_form!(
    BrakeBooster,
    |made| unless(
        made.figures().fine(),
        "a booster pushes 1 to 10 times as hard, and is 50 to 400 mm wide"
    ),
    |made| vec![(made.master.clone(), Meets::Pattern)]
);

/// What the brakes' balance is set with: a proportioning valve, a race car's balance bar
/// (`items::valve_knobs`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrakeValve {}
one_form!(BrakeValve, |_| None);

/// A fuel tank, made for a car's shell (`fuel::Tank`).
pub type FuelTank = crate::physics::fuel::Tank;
one_form!(FuelTank, |made| unless(
    made.fine(),
    "a fuel tank holds 1 to 500 l in a box of 2 cm to 3 m, and up to all of it sloshes"
));

/// The pump in the tank (`fuel::Pump`).
pub type FuelPump = crate::physics::fuel::Pump;
one_form!(FuelPump, |made| unless(
    made.fine(),
    "a fuel pump delivers something at a pressure under the most it can make"
));

/// Brake ducts, an axle's pair: how much more of the air that driving moves past the discs they blow
/// on them (a share). Where they run is their file's `geometry`, in the car's frame.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrakeDucts {
    pub air: f32,
}
one_form!(BrakeDucts, |ducts| unless(
    (0.0..=3.0).contains(&ducts.air),
    "ducts blow up to 3 times as much more air"
));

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

/// A spring in the sizes it's made in (how stiff, how long): made for a car's axle by its
/// interface, or without any a coilover's, for the threaded bodies of its diameter.
impl Sort for Spring {
    type Size = springs::Sprung;

    fn size(size: &springs::Sprung) -> Size {
        Size::Spring(*size)
    }

    fn wrong(&self) -> Option<String> {
        unless(
            self.fine(),
            "a coil is 30 to 250 mm wide inside, of 4 to 30 mm wire; a leaf \
             spring has 1 to 12 leaves of 30 to 120 by 3 to 20 mm, its eyes 300 to 1200 mm away",
        )
    }

    fn wrong_size(size: &springs::Sprung) -> Option<String> {
        unless(
            size.fine(),
            "a spring's rate is 1000 to 1000000 N/m, and it's 0.02 to 1 m long",
        )
    }
}

/// A strut or a shock absorber, made for a car's axle, in the stiffnesses it's valved for (N·s/m:
/// the mean of its bump and rebound at a road's speeds, `suspension::Valving`).
impl Sort for Damper {
    type Size = f32;

    fn size(size: &f32) -> Size {
        Size::Damper(*size)
    }

    fn wrong(&self) -> Option<String> {
        unless(
            self.fine(),
            "a damper has a body no longer than it is closed, a rod thinner than that, a bump \
             rubber of 5 to 120 mm, and a perch that turns up to 150 mm either way",
        )
    }

    fn wrong_size(size: &f32) -> Option<String> {
        unless(
            (100.0..=50_000.0).contains(size),
            "a damper gives 100 to 50000 N·s/m",
        )
    }
}

/// An axle's anti-roll bars, made for a chassis: solid ones, by their diameters (mm).
/// An axle without any has an empty slot.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AntiRollBar {
    pub axle: Axle,
    /// The roll stiffness a 20 mm bar gives the axle (`RollBar::rate`).
    pub rate: f32,
    pub run: BarRun,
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

    fn wrong(&self) -> Option<String> {
        let BarRun { back, up, reach } = self.run;
        let runs = back.abs() <= 1.0 && (0.0..=1.0).contains(&up) && (0.1..=1.0).contains(&reach);
        unless(
            self.rate.is_finite() && self.rate > 0.0 && runs,
            "a bar's rate is above 0, and it runs within a metre of its axle",
        )
    }

    fn wrong_size(size: &u8) -> Option<String> {
        (!(1..=60).contains(size)).then(|| format!("a bar of {size} mm"))
    }
}

/// A gearbox (`chassis::Gearbox`, whose name and mass are the product's). It goes on its
/// engine's bellhousing if it's transverse, else on the shell: both follow from the block, as does
/// that a clutch in between must be made for it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gearbox {
    pub kind: GearboxKind,
    pub bellhousing: String,
    /// What it takes on the engine's flywheel.
    pub clutch: Input,
    #[serde(default)]
    pub shifts: Shifts,
    pub gears: Vec<f32>,
    pub reverse: f32,
    /// The ring gear's and pinion's in it: all but an inline one's.
    #[serde(default)]
    pub final_drive: Option<f32>,
    pub torque: f32,
    pub shift_time: f32,
    pub engage_time: f32,
    #[serde(default)]
    pub dogs: bool,
    /// The splines its drive shafts go in by, and its place for a differential: all but an inline
    /// one have both.
    #[serde(default)]
    pub drive_shafts: Option<String>,
    #[serde(default)]
    pub differential: Option<Inside>,
    /// The flange a prop shaft goes on: an inline one's output, or a transfer output, with the
    /// place for a centre coupling.
    #[serde(default)]
    pub prop_shaft: Option<String>,
    #[serde(default)]
    pub centre: Option<Inside>,
    pub case: Case,
}

/// A gearbox's input shaft: its splines, an interface, and the widest clutch (or converter) there's
/// room for in its bellhousing (mm).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub splines: String,
    pub room: f32,
}

/// A place in a housing (a differential's, a centre coupling's): the interface it has for what goes
/// there, and the part (its id) that's there where nothing says which (`SlotDef::stock`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inside {
    pub goes: String,
    pub stock: String,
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

/// `names` as interfaces that are only names.
fn patterns<'a>(names: impl IntoIterator<Item = &'a String>) -> Vec<(String, Meets)> {
    (names.into_iter())
        .map(|name| (name.clone(), Meets::Pattern))
        .collect()
}

one_form!(
    Gearbox,
    |made| {
        let figures = [made.reverse, made.torque, made.final_drive.unwrap_or(1.0)];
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
                (100.0..=500.0).contains(&made.clutch.room),
                "a bellhousing has room for a clutch of 100 to 500 mm",
            )
        })
        .or_else(|| {
            let [_, across] = made.case.bell;
            unless(
                made.case.fine() && across > made.clutch.room,
                "a gearbox's case goes round the clutch it has room for, and is no longer than 1.2 m",
            )
        })
        .or_else(|| {
            let outputs = [made.drive_shafts.is_some(), made.prop_shaft.is_some()];
            unless(
                outputs == [made.case.axle.is_some(), made.case.prop.is_some()],
                "a gearbox's case says where its drive shafts (`axle`) and its prop shaft (`prop`) \
                 go in",
            )
        })
        .or_else(|| {
            let own = [
                made.differential.is_none(),
                made.drive_shafts.is_none(),
                made.final_drive.is_none(),
            ];
            unless(
                own == [inline; 3],
                "every gearbox but an inline one has a final drive, a differential and drive \
                 shafts of its own",
            )
        })
        .or_else(|| {
            unless(
                (made.prop_shaft.is_some() || !inline)
                    && made.centre.is_some() == (made.prop_shaft.is_some() && !inline),
                "an inline gearbox turns a prop shaft; another's transfer output goes with a \
                 centre coupling",
            )
        })
    },
    |made| {
        let bolts = (bellhousing_mount(&made.bellhousing), Meets::Bellhousing);
        let inside = (made.differential.iter().chain(&made.centre)).map(|place| &place.goes);
        let mut all = vec![bolts];
        all.extend(patterns(
            (std::iter::once(&made.clutch.splines))
                .chain(&made.drive_shafts)
                .chain(&made.prop_shaft)
                .chain(inside),
        ));
        if made.kind != GearboxKind::Transverse {
            all.push((made.mount(), Meets::Pattern));
        }
        all
    }
);

/// An axle drive (`shafts::AxleDrive`), made in final drives (its sizes: how many turns of the prop
/// shaft make one of the wheels).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxleDrive {
    pub prop_shaft: String,
    pub drive_shafts: String,
    pub differential: Inside,
    pub case: AxleCase,
}

impl Sort for AxleDrive {
    type Size = f32;

    fn size(size: &f32) -> Size {
        Size::Ratio(*size)
    }

    fn interfaces(&self) -> Vec<(String, Meets)> {
        patterns([
            &self.prop_shaft,
            &self.drive_shafts,
            &self.differential.goes,
        ])
    }

    fn wrong(&self) -> Option<String> {
        unless(
            self.case.fine(),
            "an axle drive is 100 to 700 mm wide, 80 to 500 high, its nose 50 to 600 long",
        )
    }

    fn wrong_size(size: &f32) -> Option<String> {
        unless(
            (1.0..=8.0).contains(size),
            "an axle drive gears down 1 to 8 times",
        )
    }
}

/// A differential, for a housing's place.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Differential {
    pub slip: Slip,
}
one_form!(Differential, |made| unless(
    made.slip.fine(),
    "a differential moves some torque at most, a share of 0 to 1, a bias of 1 to 10"
));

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

/// A clutch, a torque converter or a dual clutch (`super::Clutch`), for the flywheels its
/// `interfaces` say.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clutch {
    /// The interface of the gearboxes' input shafts it goes on.
    pub splines: String,
    pub diameter: f32,
    pub does: Coupler,
}
one_form!(
    Clutch,
    |clutch| unless(
        clutch.does.fine() && (100.0..=500.0).contains(&clutch.diameter),
        "a clutch passes some torque, takes some heat and is 100 to 500 mm across"
    ),
    |clutch| patterns([&clutch.splines])
);

pub use crate::physics::shafts::{AxleCase, DriveShafts, PropShaft};
one_form!(
    DriveShafts,
    |shafts| unless(
        shafts.fine(),
        "shafts take some torque, and are shorter pushed together than pulled out"
    ),
    |shafts| patterns([&shafts.gearbox, &shafts.hub])
);
one_form!(
    PropShaft,
    |shaft| unless(
        shaft.fine(),
        "a shaft takes some torque, and is shorter pushed together than pulled out"
    ),
    |shaft| patterns([&shaft.gearbox, &shaft.axle])
);

/// A part of the exhaust after the engine, made to be laid in one car (its `interfaces`), and the
/// place there it goes into (`physics::exhaust`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exhaust {
    pub place: Stage,
    pub pipes: Vec<Pipe>,
}

impl Exhaust {
    pub fn part(&self) -> Piping {
        Piping {
            pipes: self.pipes.clone(),
        }
    }
}
one_form!(Exhaust, |made| unless(
    made.part().fine() && !made.place.takes_air(),
    "an exhaust part is 1 to 12 pipes, each of 2 to 24 points within 5 m of the car's middle, 15 to \
     200 mm wide, a body on one 20 to 600 mm"
));

/// A part of the intake up to the throttle, made to be laid in one car (its `interfaces`): its air
/// filter, the pipe from it, the charge pipes (`physics::intake`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intake {
    pub place: Stage,
    pub pipes: Vec<Pipe>,
}

impl Intake {
    pub fn part(&self) -> Piping {
        Piping {
            pipes: self.pipes.clone(),
        }
    }
}
one_form!(Intake, |made| unless(
    made.part().fine() && made.place.takes_air(),
    "an intake part is 1 to 12 pipes, each of 2 to 24 points within 5 m of the car's middle, 15 to \
     200 mm wide, a box on one 20 to 600 mm"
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
            contents
                .dials
                .insert(id_of(name).map_err(at)?, ron_of(file)?);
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
        } else if let Some(name) = file.path.strip_prefix(SHOPS) {
            let shop = PartsShop {
                word: id_of(name).map_err(at)?,
                ..ron_of(file)?
            };
            if let Some(why) = shop.wrong() {
                return Err(at(why.into()));
            }
            if ShopKind::BUILT.iter().any(|kind| kind.word() == shop.word) {
                return Err(at(format!("{} is a kind of the game's own", shop.word)));
            }
            contents.shops.push(shop);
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
        let Cluster { dials, .. } = &cluster.data;
        let Some(look) = contents.dials.get(dials) else {
            return Err(format!("{}: there are no dials {dials:?}", cluster.file));
        };
        // (Laid out in this one's scales, as the game will.)
        (cluster.data.with(look).pieces())
            .map_err(|why| format!("{DIALS}{dials}.ron, in {}: {why}", cluster.file))?;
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
        let by_rule =
            (product.variants.iter()).all(|made| product.data.weighs(&made.size).is_some());
        let massless = product.mass.is_none() && (product.variants.is_empty() || !by_rule);
        if massless != product.data.reckoned()
            || !product.mass.is_none_or(weighs)
            || !(product.packed.iter()).all(|x| x.is_finite() && *x > 0.0)
        {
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
            for (interface, meets) in K::by_size(&variant.size) {
                if self.interfaces.get(&interface) != Some(&meets) {
                    return Err(at(format!(
                        "the variant {name} needs the interface {interface:?}, declared as \
                         {meets:?}"
                    )));
                }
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
