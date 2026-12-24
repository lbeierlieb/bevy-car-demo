//! What a player owns besides the car they drive: cars and parts in their garage (one
//! place on the map, the garage park, everyone their own garage there), and parts held for
//! them at shops (left there, or shipped there from the garage). The server keeps it (in
//! its database, between sessions, for players with an account) and does what players ask
//! (`Stash`): load a part into the trunk, unload one, ship one, drive another car. Each
//! player is told what they own (`OwnedView`) whenever it changes.

use crate::catalogue::Catalogue;
use crate::dyno::rollers::HORSEPOWER;
use crate::items::{Item, Kind};
use crate::net::wire::{Reader, fields, listed, tagged};
use crate::saved::Condition;
use crate::spec::CarSpec;

/// The most cars and parts a garage holds, and parts a shop holds for a player: high
/// enough never to be hit by playing, only against endless growth.
pub const GARAGE_CARS: usize = 50;
pub const GARAGE_PARTS: usize = 2000;
pub const SHOP_HOLD: usize = 20;

/// A car in the garage: what it's built of (and carries) and how worn it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Parked {
    pub spec: CarSpec,
    pub condition: Condition,
}

/// What a player owns besides the car they drive.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Owned {
    /// In the garage.
    pub cars: Vec<Parked>,
    pub parts: Vec<Item>,
    /// Held at shops, by the shop's name.
    pub held: Vec<(String, Vec<Item>)>,
    /// Counts the changes (for saving only what changed).
    pub revision: u32,
}

impl Owned {
    /// Something changed.
    pub fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// The parts held at the shop called `shop`.
    pub fn held_at(&self, shop: &str) -> &[Item] {
        (self.held.iter())
            .find(|(name, _)| name == shop)
            .map_or(&[], |(_, items)| items.as_slice())
    }

    /// Parts held at shops of `shops` (the server's list) that don't keep parts
    /// (`ShopKind::keeps_parts`; left there before only some did) go to the garage.
    /// Returns whether any did.
    pub fn send_home_from_shops_not_keeping(&mut self, shops: &[crate::shops::Shop]) -> bool {
        let keeps = |name: &str| {
            let mut named = shops.iter().filter(|shop| shop.name == name).peekable();
            named.peek().is_none() || named.any(|shop| shop.kind.keeps_parts())
        };
        let mut moved = false;
        for (name, items) in &mut self.held {
            if !items.is_empty() && !keeps(name) {
                self.parts.append(items);
                moved = true;
            }
        }
        self.held.retain(|(_, items)| !items.is_empty());
        moved
    }

    pub fn held_at_mut(&mut self, shop: &str) -> &mut Vec<Item> {
        let place = match self.held.iter().position(|(name, _)| name == shop) {
            Some(place) => place,
            None => {
                self.held.push((shop.to_string(), Vec::new()));
                self.held.len() - 1
            }
        };
        &mut self.held[place].1
    }

    /// What the player is told of it, the shops by their places in `shops` (the server's
    /// list; parts held at a shop no longer in it aren't shown).
    pub fn view(&self, shops: &[crate::shops::Shop]) -> OwnedView {
        OwnedView {
            money: 0,
            cars: (self.cars.iter())
                .map(|parked| ParkedView {
                    car: parked.spec.car.clone(),
                    cargo: parked.spec.cargo.clone(),
                })
                .collect(),
            parts: self.parts.clone(),
            held: (shops.iter().enumerate())
                .filter_map(|(i, shop)| {
                    let items = self.held_at(&shop.name);
                    (!items.is_empty()).then(|| (i as u16, items.to_vec()))
                })
                .collect(),
        }
    }
}

/// A car in the garage as its owner sees it: what it's built of and carries.
#[derive(Clone, Debug, PartialEq)]
pub struct ParkedView {
    pub car: Item,
    pub cargo: Vec<Item>,
}

/// What a player owns as they're told it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnedView {
    /// What's in their wallet (cents).
    pub money: i64,
    pub cars: Vec<ParkedView>,
    pub parts: Vec<Item>,
    /// Parts held at shops (by their places in the server's list of shops).
    pub held: Vec<(u16, Vec<Item>)>,
}

impl OwnedView {
    /// The parts held at shop `shop` (its place in the list).
    pub fn held_at(&self, shop: usize) -> &[Item] {
        (self.held.iter())
            .find(|(i, _)| usize::from(*i) == shop)
            .map_or(&[], |(_, items)| items.as_slice())
    }
}

/// Where a part is that a player does something with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// In the trunk of the car they drive.
    Trunk,
    /// Here: in the garage at the garage park, else held at the shop they're at.
    Here,
}

/// What a player asks of what they own. Parts go by their place in the list they're in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stash {
    /// From the trunk into the garage, or left at the shop (held for them there).
    Unload { item: u16 },
    /// Into the trunk, from the garage or from what the shop holds for them.
    Load { item: u16 },
    /// Shipped to the garage (at a shop): from the trunk or what the shop holds.
    ShipHome { from: Source, item: u16 },
    /// At the garage park: a part from the garage shipped to a shop (its place in the
    /// list), which holds it for them.
    Ship { item: u16, shop: u16 },
    /// At the garage park: drive the garage's car `car` (the one driven parked in the
    /// garage in its place).
    Drive { car: u16 },
    /// In the garage park's hall without a car, none in the garage either: the parents'
    /// gift, the server's start car.
    FreeCar,
}

listed!(Source, [Source::Trunk, Source::Here]);

tagged!(Stash {
    0 => Unload { item },
    1 => Load { item },
    2 => ShipHome { from, item },
    3 => Ship { item, shop },
    4 => Drive { car },
    5 => FreeCar,
});

/// Loose parts (never a car).
fn loose(r: &mut Reader) -> Option<Vec<Item>> {
    let items: Vec<Item> = r.get()?;
    let catalogue = r.catalogue()?;
    (items.iter())
        .all(|item| item.def(catalogue).kind != Kind::Chassis)
        .then_some(items)
}

fields!(ParkedView {
    car: a_car,
    cargo: loose
});

/// A car (its chassis).
fn a_car(r: &mut Reader) -> Option<Item> {
    let car: Item = r.get()?;
    (car.def(r.catalogue()?).kind == Kind::Chassis).then_some(car)
}

fields!(OwnedView {
    money,
    cars,
    parts: loose,
    held: held
});

/// The parts shops hold, by shop.
fn held(r: &mut Reader) -> Option<Vec<(u16, Vec<Item>)>> {
    let n: u16 = r.get()?;
    (0..n).map(|_| Some((r.get()?, loose(r)?))).collect()
}

/// `facts` of a part of the drive.
fn drive_facts(catalogue: &Catalogue, item: &Item) -> Vec<(&'static str, String)> {
    use crate::items::Does;
    use crate::physics::drivetrain::{Coupler, Slip};
    let ratios = |gears: &[f32]| -> String {
        let gears: Vec<String> = gears.iter().map(|ratio| format!("{ratio:.2}")).collect();
        gears.join(" ")
    };
    let long = |[short, long]: &[f32; 2]| format!("{short:.0} to {long:.0} mm");
    match &item.def(catalogue).does {
        Does::Gearbox(g) => {
            let made = &catalogue.gearboxes[*g];
            let mut rows = vec![("Gears", ratios(&made.gears))];
            if let Some(ratio) = made.final_drive {
                rows.push(("Final drive", format!("{ratio:.2}:1")));
            }
            rows.push(("Takes", format!("{:.0} N·m", made.torque)));
            rows.push(("Bellhousing", made.bellhousing.clone()));
            let takes = made.shifts.takes();
            rows.push((
                "On the engine",
                format!("a {takes} up to {:.0} mm", made.clutch_room),
            ));
            rows.push(("Splines", made.splines.clone()));
            rows
        }
        Does::Clutch(k) => {
            let made = &catalogue.clutches[*k];
            let mut rows = match made.does {
                Coupler::Plates {
                    torque,
                    facing,
                    plates,
                    takes,
                } => vec![
                    ("Passes", format!("{torque:.0} N·m")),
                    (
                        "Disc",
                        match plates {
                            1 => facing.name().into(),
                            _ => format!("{plates}, {}", facing.name()),
                        },
                    ),
                    (
                        "Lasts",
                        format!("{:.0} MJ of slipping", takes * torque / 1e3),
                    ),
                ],
                Coupler::Converter {
                    stall_ratio,
                    lockup,
                    ..
                } => {
                    let holds = match lockup > 0.0 {
                        true => format!("holds {lockup:.0} N·m"),
                        false => "none".into(),
                    };
                    vec![
                        ("Multiplies", format!("{stall_ratio:.1} times, stalled")),
                        ("Lock-up clutch", holds),
                    ]
                }
                Coupler::Packs { torque, takes } => vec![
                    ("Passes", format!("{torque:.0} N·m")),
                    (
                        "Lasts",
                        format!("{:.0} MJ of slipping", takes * torque / 1e3),
                    ),
                ],
            };
            rows.push(("Diameter", format!("{:.0} mm", made.diameter)));
            rows.push(("Splines", made.splines.clone()));
            rows
        }
        Does::AxleDrive(_) => (item.ratio(catalogue).into_iter())
            .map(|ratio| ("Final drive", format!("{ratio:.2}:1")))
            .collect(),
        Does::Differential(slip) => {
            let mut rows = vec![("Type", slip.name().into())];
            match *slip {
                Slip::Open => {}
                Slip::Viscous { coupling, limit } => rows.push((
                    "Hands over",
                    format!("{coupling:.0} N·m for each rad/s, {limit:.0} at most"),
                )),
                Slip::Plates { preload, lock } => {
                    rows.push(("Preload", format!("{preload:.0} N·m")));
                    rows.push(("Locks", format!("{:.0} % under power", lock * 100.0)));
                }
                Slip::Helical { bias } => rows.push(("Torque bias", format!("{bias:.1} to 1"))),
            }
            rows
        }
        Does::Centre { coupling, .. } => {
            let mut rows = vec![("Hands over", format!("{:.0} N·m at most", coupling.limit))];
            if coupling.preload > 0.0 {
                let share = format!("{:.0} % of the drive, floored", coupling.preload * 100.0);
                rows.push(("Pressed by the pedal", share));
            }
            rows
        }
        Does::DriveShafts(made) => vec![
            ("Take", format!("{:.0} N·m each", made.torque)),
            ("Left one", long(&made.reach[0])),
            ("Right one", long(&made.reach[1])),
            ("Thick", format!("{:.0} mm", made.diameter)),
            ("Into", made.gearbox.clone()),
        ],
        Does::PropShaft(made) => vec![
            ("Takes", format!("{:.0} N·m", made.torque)),
            ("Length", long(&made.reach)),
            ("Thick", format!("{:.0} mm", made.diameter)),
            ("Onto", made.gearbox.clone()),
        ],
        _ => Vec::new(),
    }
}

/// What a part made to a shape of its own is.
pub fn made_facts(
    shape: &crate::physics::tubes::Shape,
    header: bool,
) -> Vec<(&'static str, String)> {
    let mut rows = if header {
        let made = shape.gathers();
        let into = match made.outlets {
            1 => "one collector".to_string(),
            n => format!("{n} collectors"),
        };
        vec![
            (
                "Primaries",
                format!(
                    "{:.0} mm, {:.1} mm wide inside",
                    made.length * 1000.0,
                    made.bore
                ),
            ),
            ("Into", into),
        ]
    } else {
        piping_facts(&shape.part)
    };
    rows.push(("Made of", shape.metal.name().into()));
    let bosses: Vec<&str> = (BOSSES.into_iter())
        .filter_map(|(boss, name)| shape.has(boss).then_some(name))
        .collect();
    if header && !bosses.is_empty() {
        rows.push(("Bosses for", bosses.join(", ")));
    }
    rows
}

/// What a boss is for, for people.
const BOSSES: [(crate::physics::exhaust::Boss, &str); 5] = {
    use crate::physics::exhaust::Boss;
    [
        (Boss::Lambda, "a lambda sensor"),
        (Boss::Egt, "an EGT probe"),
        (Boss::AirTemperature, "an air temperature sensor"),
        (Boss::Boost, "a boost line"),
        (Boss::Valve, "a diverter valve"),
    ]
};

/// What a part of the exhaust or the intake is, as rows for people.
fn piping_facts(part: &crate::physics::exhaust::Piping) -> Vec<(&'static str, String)> {
    use crate::physics::exhaust::Inside;
    let each = if part.inlets() > 1 { ", each side" } else { "" };
    let [from, to] = part.bores();
    let mut rows = vec![
        (
            "Pipe inside",
            match from == to {
                true => format!("{from:.1} mm{each}"),
                false => format!("{from:.1} to {to:.1} mm{each}"),
            },
        ),
        ("Length", format!("{:.0} cm{each}", part.length() / 10.0)),
        (
            "Flows",
            format!("as an open hole of {:.1} cm²", part.flow() / 100.0),
        ),
        ("Volume", format!("{:.1} l", part.volume())),
        ("Joined by", part.joints()),
    ];
    let within = [
        (Inside::Catalyst, "a catalyst"),
        (Inside::Resonator, "a resonator"),
        (Inside::Silencer, "a silencer"),
        (Inside::Filter, "an air filter"),
    ];
    let within: Vec<&str> = (within.into_iter())
        .filter_map(|(inside, name)| part.has(inside).then_some(name))
        .collect();
    if !within.is_empty() {
        rows.push(("In it", within.join(", ")));
    }
    let bosses: Vec<&str> = (BOSSES.into_iter())
        .filter_map(|(boss, name)| {
            let has = (part.pipes.iter()).any(|pipe| pipe.bosses.iter().any(|(is, _)| *is == boss));
            has.then_some(name)
        })
        .collect();
    if !bosses.is_empty() {
        rows.push(("Bosses for", bosses.join(", ")));
    }
    if let Some(holds) = crate::physics::intake::holds(part) {
        let bar = holds / 1e5;
        rows.push(("Its joints hold", format!("{bar:.1} bar of boost")));
    }
    rows
}

/// What an injector set does.
/// What direct injectors' or their pump's box says.
fn direct_facts(effect: &crate::physics::engine::parts::Effect) -> Vec<(&'static str, String)> {
    use crate::physics::engine::parts::Effect;
    match effect {
        Effect::DirectInjectors(set) => vec![
            ("Flow at 100 bar", format!("{:.0} cc/min each", set.flow)),
            (
                "At 200 bar",
                format!("{:.0} cc/min each", set.flow * 2f32.sqrt()),
            ),
            ("Dead time", format!("{:.2} ms", set.dead * 1e3)),
        ],
        Effect::HighPressurePump(pump) => {
            let at = |rpm: f32| pump.delivers(rpm, pump.pressure);
            let good = |rpm: f32| crate::physics::fuel::power_of(at(rpm)) / HORSEPOWER;
            vec![
                ("Holds", format!("up to {:.0} bar", pump.pressure)),
                (
                    "Delivers at that",
                    format!(
                        "{:.0} l/h at 3000 rpm, {:.0} at 6000",
                        at(3000.0),
                        at(6000.0)
                    ),
                ),
                (
                    "Good for",
                    format!(
                        "about {:.0} hp at 3000 rpm, {:.0} at 6000",
                        good(3000.0),
                        good(6000.0)
                    ),
                ),
            ]
        }
        _ => Vec::new(),
    }
}

fn injector_facts(
    set: &crate::physics::engine::hardware::Injectors,
) -> Vec<(&'static str, String)> {
    let watts = crate::physics::fuel::power_of(set.flow * 0.06);
    vec![
        ("Flow", format!("{:.0} cc/min each, held open", set.flow)),
        ("Opens in", format!("{:.2} ms", set.dead * 1e3)),
        (
            "Good for",
            format!("about {:.0} hp a cylinder", watts / HORSEPOWER),
        ),
    ]
}

/// What a radiator or an intercooler is, and does.
fn cooling_facts(effect: &crate::physics::engine::parts::Effect) -> Vec<(&'static str, String)> {
    use crate::physics::cooling::STATED_OPENING;
    use crate::physics::engine::parts::Effect;
    match effect {
        Effect::Radiator(radiator) => {
            let cools = radiator.behind(STATED_OPENING).keeps_cool(100.0 / 3.6) / HORSEPOWER;
            vec![
                ("Core", radiator.core.label()),
                (
                    "Made of",
                    format!("{}, {} rows", radiator.material.name(), radiator.rows),
                ),
                ("Holds", format!("{:.1} l of coolant", radiator.coolant())),
                (
                    "Keeps cool",
                    format!(
                        "about {:.0} hp flat out at 100 km/h, behind {STATED_OPENING} m² of openings",
                        (cools / 5.0).round() * 5.0
                    ),
                ),
            ]
        }
        Effect::Cooler(cooler) => {
            let crosses = match cooler.passes {
                1 => "once".to_string(),
                2 => "twice".to_string(),
                n => format!("{n} times"),
            };
            let does = cooler.on_the_bench();
            vec![
                ("Core", cooler.core.label()),
                (
                    "Goes",
                    format!("{}, the charge crosses it {crosses}", cooler.layout.name()),
                ),
                (
                    "Cools",
                    format!(
                        "the charge by {:.0} % in good air",
                        does.effectiveness * 100.0
                    ),
                ),
                (
                    "Loses",
                    format!("{:.1} kPa at 300 g/s and 1 bar", cooler.loses(0.3) / 1000.0),
                ),
            ]
        }
        _ => Vec::new(),
    }
}

/// What an ECU can do, as rows for people. (What a feature is good for needs the part it reads or
/// drives.)
fn ecu_facts(ecu: &crate::catalogue::EcuDef) -> Vec<(&'static str, String)> {
    let model = ecu.model;
    if model.carburettor {
        return vec![
            (
                "Feeds",
                format!("{} cylinders, by its jets", model.cylinders),
            ),
            ("Set", "at a dyno: jets and advance".into()),
        ];
    }
    let listed = |all: Vec<&str>| match all.is_empty() {
        true => "nothing more".to_string(),
        false => all.join(", "),
    };
    let [reads, drives] = model.features();
    let made = match &ecu.factory {
        Some(engine) => format!("for the {engine}; a dyno flashes it"),
        None => "for any engine; at a dyno or from a laptop".into(),
    };
    vec![
        ("Fires", format!("up to {} cylinders", model.cylinders)),
        ("Tuned", made),
        (
            "Maps reach",
            format!(
                "{:.1} bar absolute, {} rpm",
                model.pressure as f32 / 100.0,
                model.revs
            ),
        ),
        ("Reads", listed(reads)),
        (
            "Drives",
            listed(
                std::iter::once(model.injection.name())
                    .chain(drives)
                    .collect(),
            ),
        ),
        ("Logs", if model.logging { "yes" } else { "no" }.to_string()),
    ]
}

/// The speed the air's forces are given at (m/s), and how it's written.
const IN_THE_AIR: (f32, &str) = (160.0 / 3.6, "at 160 km/h");

/// A body panel's: what it's made of, and what the air does with it, a wing at its angle.
fn panel_facts(
    catalogue: &Catalogue,
    item: &Item,
    sheet: crate::body::addons::Sheet,
) -> Vec<(&'static str, String)> {
    use crate::items::Does;
    let mut facts = vec![("Made of", sheet.name().to_lowercase())];
    match &item.def(catalogue).does {
        Does::Body(aero) => {
            let air = aero.at(&item.knobs);
            // (A square metre of it, in what a scale would say.)
            let kilos = 0.5 * 1.2 * IN_THE_AIR.0 * IN_THE_AIR.0 / 9.81;
            let force = |area: f32| format!("{:+.0} kg", area * kilos);
            if air.downforce != [0.0; 2] {
                let [front, rear] = air.downforce.map(force);
                let at = IN_THE_AIR.1;
                facts.push(("Downforce", format!("front {front}, rear {rear} {at}")));
            }
            if (air.drag * kilos).abs() >= 0.5 {
                facts.push(("Drag", format!("{} {}", force(air.drag), IN_THE_AIR.1)));
            }
        }
        Does::Arch { wider } if *wider > 0 => {
            facts.push(("Room", format!("for tires {wider} mm wider")));
        }
        _ => {}
    }
    facts
}

/// What a part of the wheels, the brakes or the suspension is, in its size, as rows for people (a
/// wheel's: its rim's and its tire's); nothing for other parts.
pub fn facts(catalogue: &Catalogue, item: &Item) -> Vec<(&'static str, String)> {
    use crate::items::Does;
    use crate::items::Size;
    use crate::physics::brakes::{Acts, size_label};
    use crate::physics::springs::{Spring, Thread};
    let mm = |tenths: u16| format!("{:.1} mm", f32::from(tenths) / 10.0);
    if let Some(sheet) = item.def(catalogue).sheet {
        return panel_facts(catalogue, item, sheet);
    }
    match item.def(catalogue).does {
        Does::Wheel => (item.slots.iter().flatten())
            .flat_map(|part| facts(catalogue, part))
            .collect(),
        Does::Rim(design) => {
            let Some(rim) = item.rim(catalogue) else {
                return Vec::new();
            };
            let material = (catalogue.designs.get(design))
                .map_or_else(String::new, |design| design.material.name().into());
            vec![
                (
                    "Rim",
                    format!("{}, {}", rim.label(), material.to_lowercase()),
                ),
                ("Offset", format!("ET {} mm", rim.et)),
                (
                    "Bolts",
                    format!("{}, {} bore", rim.bolts.label(), mm(rim.bore)),
                ),
            ]
        }
        Does::Tire(compound) => {
            let category = (catalogue.compounds.get(compound)).map(|made| made.category.name());
            let rating = (item.def(catalogue).variants.get(item.variant))
                .and_then(|made| made.rating)
                .map(|rating| {
                    let (carries, fast) = (rating.carries(), rating.speed.about());
                    let good = format!("{carries:.0} kg, {fast}");
                    [("Indices", rating.label()), ("Good for", good)]
                });
            (category
                .map(|category| ("Category", category.into()))
                .into_iter())
            .chain(rating.into_iter().flatten())
            .collect()
        }
        Does::Seat(chair) => {
            let way = |[low, high]: [f32; 2], ways: [&str; 2]| {
                format!("{:.0} cm {}, {high:.0} cm {}", -low, ways[0], ways[1])
            };
            let sits = match chair.lower {
                0.0 => None,
                lower => Some(("Sits", format!("{lower:.0} cm lower than the car's own"))),
            };
            (sits.into_iter())
                .chain([
                    ("Moves", way(chair.travel, ["ahead", "back"])),
                    ("Height", way(chair.height, ["lower", "higher"])),
                ])
                .collect()
        }
        Does::Caliper(caliper) if caliper.drum() => vec![
            ("Wheel cylinder", format!("{} mm", caliper.bore)),
            ("Takes", format!("{} drums", size_label(caliper.takes))),
        ],
        Does::Caliper(caliper) => {
            let acts = match caliper.acts {
                Acts::Fixed => "from both sides",
                _ => "floating",
            };
            let pistons = format!("{} of {} mm, {acts}", caliper.pistons, caliper.bore);
            vec![
                ("Pistons", pistons),
                ("Takes", format!("{} discs", size_label(caliper.takes))),
            ]
        }
        Does::Disc(disc) => vec![
            ("Size", format!("{}, {}", disc.label(), disc.make())),
            (
                "Bolts",
                format!("{}, {:.1} mm bore", disc.bolts.label(), disc.bore),
            ),
        ],
        Does::Pads(pads) => vec![
            ("Friction", format!("{:.2}", pads.friction)),
            ("Fade from", format!("{:.0} °C", pads.fade - 273.15)),
            ("Last", format!("{:.0} MJ of braking", pads.life)),
        ],
        Does::Ecu(e) => (catalogue.ecus.get(e)).map_or_else(Vec::new, ecu_facts),
        Does::MasterCylinder(master) => vec![
            ("Bore", format!("{} mm", master.bore)),
            (
                "Rear brakes get",
                format!("{:.0} % of the pressure", master.rear * 100.0),
            ),
        ],
        Does::Booster(booster) => vec![("Pushes", format!("{} times the foot", booster.gain))],
        Does::BrakeDucts(more) => {
            vec![("Air on the brakes", format!("{:+.0} %", more * 100.0))]
        }
        Does::Fans(fans) => vec![
            ("Fans", fans.label()),
            (
                "Switch on",
                format!("at {:.0} °C, off at {:.0} °C", fans.on, fans.off),
            ),
        ],
        Does::FuelTank(tank) => vec![
            ("Holds", format!("{:.0} l", tank.litres)),
            (
                "Size",
                format!(
                    "{:.0} × {:.0} × {:.0} cm",
                    tank.size[2] * 100.0,
                    tank.size[0] * 100.0,
                    tank.size[1] * 100.0
                ),
            ),
            (
                "Cornering at 1 g",
                format!("keeps {:.0} l from the pickup", tank.slosh * tank.litres),
            ),
        ],
        Does::FuelPump(pump) => {
            let good = |boost| {
                let watts = pump.good_for(boost);
                format!("about {:.0} hp", watts / HORSEPOWER)
            };
            let l_h = |boost| {
                format!(
                    "{:.0} l/h",
                    pump.delivers(crate::physics::fuel::RAIL + boost)
                )
            };
            vec![
                (
                    "Delivers",
                    format!("{}, {} at 1 bar of boost", l_h(0.0), l_h(1.0)),
                ),
                ("Good for", good(0.0)),
                ("At 1 bar", good(1.0)),
            ]
        }
        Does::EnginePart {
            slot: crate::catalogue::INJECTORS,
            part,
        } => {
            let part = catalogue.slots[crate::catalogue::INJECTORS].parts.get(part);
            let set = part.into_iter().flat_map(|part| &part.effects);
            set.filter_map(|effect| match effect {
                crate::physics::engine::parts::Effect::Injectors(set) => Some(set),
                _ => None,
            })
            .flat_map(injector_facts)
            .collect()
        }
        Does::EnginePart { slot, part }
            if [
                crate::catalogue::DIRECT_INJECTORS,
                crate::catalogue::HIGH_PRESSURE_PUMP,
            ]
            .contains(&slot) =>
        {
            let part = catalogue.slots[slot].parts.get(part);
            part.map_or(Vec::new(), |part| {
                part.effects.iter().flat_map(direct_facts).collect()
            })
        }
        Does::EnginePart { slot, part }
            if [crate::catalogue::RADIATOR, crate::catalogue::INTERCOOLER].contains(&slot) =>
        {
            let part = catalogue.slots[slot].parts.get(part);
            part.map_or(Vec::new(), |part| {
                part.effects.iter().flat_map(cooling_facts).collect()
            })
        }
        Does::Hub(hub) => vec![("Bolts", hub.bolts.label()), ("Centre", mm(hub.bore))],
        Does::Piping(ref part) => piping_facts(part),
        Does::MadePipe | Does::MadeHeader { .. } => {
            item.shape.as_deref().map_or(Vec::new(), |shape| {
                made_facts(shape, item.header(catalogue).is_some())
            })
        }
        Does::Gearbox(_)
        | Does::Clutch(_)
        | Does::AxleDrive(_)
        | Does::Differential(_)
        | Does::Centre { .. }
        | Does::DriveShafts(_)
        | Does::PropShaft(_) => drive_facts(catalogue, item),
        Does::EnginePart {
            slot: crate::catalogue::FLYWHEEL,
            part,
        } => (catalogue.slots[crate::catalogue::FLYWHEEL].parts.get(part))
            .and_then(|part| part.sets(crate::physics::engine::parts::Field::Inertia))
            .map(|inertia| {
                let spins = format!("{inertia:.2} kg·m² with the crankshaft");
                vec![("Inertia", spins)]
            })
            .unwrap_or_default(),
        Does::Spring { made, .. } => {
            let Some(Size::Spring(size)) = item.size(catalogue) else {
                return Vec::new();
            };
            let rate = ("Rate", format!("{:.1} N/mm", size.rate / 1000.0));
            let free = format!("{:.0} mm", size.free * 1000.0);
            match made {
                Spring::Coil { inner, wire } => {
                    let turns = made.turns(size.rate);
                    vec![
                        rate,
                        ("Free length", free),
                        (
                            "Coil",
                            format!("{turns:.1} turns of {wire} mm, {inner:.0} mm inside"),
                        ),
                    ]
                }
                Spring::Leaf {
                    leaves,
                    width,
                    thick,
                    ..
                } => vec![
                    rate,
                    ("Free camber", free),
                    ("Leaves", format!("{leaves} of {width:.0} × {thick} mm")),
                ],
            }
        }
        Does::Damper(damper) => {
            let Some(Size::Damper(damping)) = item.size(catalogue) else {
                return Vec::new();
            };
            let [bump, rebound] = damper.slow(damping);
            let mut rows = vec![
                (
                    "Damping",
                    format!("{bump:.0} bump, {rebound:.0} rebound N·s/m"),
                ),
                ("Travel", format!("{:.0} mm", damper.travel())),
                (
                    "Bump rubber",
                    format!("{:.0} mm at the wheel", damper.bumper),
                ),
            ];
            if let Some(Thread { inner, perch }) = damper.thread {
                let turns = format!("{:+.0} to {:+.0} mm", perch[0], perch[1]);
                rows.push(("Takes springs", format!("{inner:.0} mm inside")));
                rows.push(("Spring perch", turns));
            }
            if damper.clicks {
                rows.push(("Adjustable", "bump and rebound, in clicks".into()));
            }
            rows
        }
        Does::AntiRollBar { .. } => (item.roll_bar(catalogue).into_iter())
            .map(|bar| ("Holds the roll", bar.label()))
            .collect(),
        Does::TopMounts(None) => vec![("Made of", "rubber, nothing to set".into())],
        Does::TopMounts(Some(plates)) => {
            let [low, high] = plates.caster;
            vec![
                (
                    "Front camber",
                    format!(
                        "{:.1}° further in, {:.1}° further out",
                        plates.further_in, plates.further_out
                    ),
                ),
                (
                    "Caster",
                    format!("{low:+.0}° to {high:+.0}° from the car's own"),
                ),
            ]
        }
        Does::Knuckle(Some(steers)) => vec![
            ("Steering lock", format!("{:.0}°", steers.lock.to_degrees())),
            ("Ackermann", format!("{:.0} %", steers.ackermann)),
        ],
        _ => Vec::new(),
    }
}

/// What a part is called, for people.
pub fn name(catalogue: &Catalogue, item: &Item) -> String {
    let def = item.def(catalogue);
    match def.does {
        crate::items::Does::Rim(_)
        | crate::items::Does::Tire(_)
        | crate::items::Does::Spring { .. }
        | crate::items::Does::Damper(_) => match def.variants.get(item.variant) {
            Some(variant) => format!("{} {}", def.name, variant.name),
            None => def.name.clone(),
        },
        // A block with its head on is an engine.
        crate::items::Does::Block { family, version }
            if item
                .fitted(catalogue, crate::items::Kind::Head)
                .next()
                .is_some() =>
        {
            let version = &catalogue.families[family].versions[version];
            format!("{} {} engine", version.code, version.name)
        }
        crate::items::Does::Wheel => {
            let inner: Vec<String> = item
                .slots
                .iter()
                .flatten()
                .map(|i| name(catalogue, i))
                .collect();
            if inner.is_empty() {
                def.name.clone()
            } else {
                format!("Wheel: {}", inner.join(", "))
            }
        }
        _ => def.name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::builtin;
    use crate::net::wire::{decode_with, encode};

    #[test]
    fn what_a_player_owns_goes_over_the_wire() {
        let catalogue = builtin();
        let car = &crate::catalogue::trim(&catalogue, "vireo.1-6").car;
        let wheel = car.find(&catalogue, Kind::Wheel).unwrap().clone();
        let view = OwnedView {
            money: 123_456,
            cars: vec![ParkedView {
                car: car.clone(),
                cargo: vec![wheel.clone()],
            }],
            parts: vec![wheel.clone(), wheel.clone()],
            held: vec![(3, vec![wheel])],
        };
        let read: OwnedView = decode_with(&encode(&view), Some(&catalogue)).unwrap();
        assert_eq!(read, view);
        // A car isn't a loose part.
        let wrong = OwnedView {
            parts: vec![car.clone()],
            ..view
        };
        assert!(decode_with::<OwnedView>(&encode(&wrong), Some(&catalogue)).is_none());
        for stash in [
            Stash::Unload { item: 2 },
            Stash::ShipHome {
                from: Source::Here,
                item: 1,
            },
            Stash::Ship { item: 4, shop: 7 },
            Stash::Drive { car: 1 },
            Stash::FreeCar,
        ] {
            assert_eq!(decode_with(&encode(&stash), None), Some(stash));
        }
    }

    #[test]
    fn parts_left_at_shops_that_dont_keep_parts_go_to_the_garage() {
        use crate::shops::{Shop, ShopKind};
        let catalogue = builtin();
        let car = &crate::catalogue::trim(&catalogue, "vireo.1-6").car;
        let wheel = car.find(&catalogue, Kind::Wheel).unwrap().clone();
        let shop = |kind, name: &str| Shop {
            kind,
            name: name.into(),
            at: bevy::math::Vec2::ZERO,
            heading: 0.0,
            sells: Vec::new(),
        };
        let shops = [
            shop(ShopKind::Gas, "Pumpe"),
            shop(ShopKind::named("tire"), "Reifen"),
        ];
        let mut owned = Owned {
            held: vec![
                ("Pumpe".into(), vec![wheel.clone(), wheel.clone()]),
                ("Reifen".into(), vec![wheel.clone()]),
                // A shop no longer in the list may come back: left there.
                ("Gone".into(), vec![wheel.clone()]),
            ],
            ..Default::default()
        };
        assert!(owned.send_home_from_shops_not_keeping(&shops));
        assert_eq!(owned.parts.len(), 2);
        assert!(owned.held_at("Pumpe").is_empty());
        assert_eq!(owned.held_at("Reifen").len(), 1);
        assert_eq!(owned.held_at("Gone").len(), 1);
        assert!(!owned.send_home_from_shops_not_keeping(&shops));
    }
}
