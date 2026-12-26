//! A car as the server keeps it between sessions: text, readable whatever the catalogue
//! has become. What it's built of goes by the definitions' string ids, slot and knob names,
//! paint names and sizes' labels (a definition gone takes its item with it, a knob gone
//! is dropped, a new one starts where it starts), each part's wear (the engine's on the
//! parts it's in, the tires' on the tires: see `Condition::put_on`), then the ECU's tune
//! (all of it). The fuel is the car's own.
//!
//! ```text
//! # car-sim car
//! version …
//! fuel 31.5 96.2
//! part 0 -  vireo  putty  0  …               (tab-separated: depth, slot, id, paint,
//! part 1 Front bumper  vireo.front-bumper …    variant, knobs as name=value, and its
//! part 6 Pistons  b-series.pistons.b16  -  0  wear=0.1  wear if it has any)
//! cargo                                      (then the loose parts it carries, each a
//! part 0 -  seat.stock      -  0              tree from depth 0)
//! tune
//! # car-sim ECU tune …
//! ```
//!
//! Catalogue changes a saved car survives by itself: a definition gone or renamed (its
//! item and what's in it are dropped, unless `REPLACED` names the part that took its place), a slot gone (so is what was in it), a knob gone or
//! new, a slot renamed (its part goes into the first free slot of its kind), a required
//! engine part, horn, sound deadening, bushings, top mounts or cluster slot new
//! (`fill_new_slots`: an engine part slot filled with the engine version's factory part
//! where it's in a long block, else its "None", a cluster's with the nearest trim's, the
//! others with the chassis' base trim's; a required slot left empty is saved as
//! `empty=<slot>` on its part's line and stays empty). Anything else that changes how a car
//! is saved bumps `VERSION`. Only that version is read: a car saved in another is refused
//! (see `read`).

use crate::car::Car;
use crate::catalogue::{Catalogue, Shared};
use crate::items::{Does, Item, Kind, Wear};
use crate::net::wire::{decode_with, encode};
use crate::physics::drivetrain::{FRONT_SHAFTS, MAX_GEARS, REAR_SHAFTS, SHAFTS};
use crate::physics::engine::damage::Damage;
use crate::physics::engine::ecu::Ecu;
use crate::physics::engine::parts::Effect;
use crate::physics::exhaust::Stage;
use crate::physics::fuel::{Fuel, Grade};
use crate::physics::tire::RIBS;
use crate::physics::tubes::Shape;
use crate::spec::CarSpec;

/// The format's version.
const VERSION: u32 = 24;

/// Each part's wear is a field `wear=…` after its knobs.
const WEAR: &str = "wear";

/// A required slot left empty is a field `empty=<slot>` after a part's knobs (and wear).
const EMPTY: &str = "empty";

/// A made part's own shape is a field `shape=…` after its knobs (`tubes::Shape::text`).
const SHAPE: &str = "shape";

/// Parts another one took the place of (the old id, the new one): saved, they come back as that.
const REPLACED: &[(&str, &str)] = &[
    // Every Pipit has the wide body, its one fender drawn for it.
    ("pipit.fender.wide", "pipit.fender"),
];

/// Where the loose parts carried begin.
const CARGO: &str = "cargo";

/// Where the tune begins: everything after this line.
const TUNE: &str = "tune";

/// How worn a car is and what's in its tank: what a car built anew from what it's built
/// of doesn't know.
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    /// What's in the tank: how much (L) and what.
    pub fuel: f32,
    pub grade: Grade,
    /// Each corner's ribs' wear (0 new, 1 worn through), and its cords' (1: popped).
    pub treads: [[f32; RIBS]; 4],
    pub cords: [f32; 4],
    pub damage: Damage,
    /// Each corner's brake pads' wear (0 new, 1 worn through).
    pub pads: [f32; 4],
    /// The clutch's wear, and each forward gear's (0 new, 1 worn out).
    pub clutch: f32,
    pub gears: [f32; MAX_GEARS],
    /// The front drive shafts', the rear ones' and the prop shaft's wear (0 new, 1 broken).
    pub shafts: [f32; SHAFTS],
}

impl Condition {
    pub fn of(car: &Car) -> Self {
        Self {
            fuel: car.fuel.litres(),
            grade: car.fuel.grade(),
            treads: car.corners.each_ref().map(|corner| corner.tread.wear),
            cords: car.corners.each_ref().map(|corner| corner.tread.cords),
            damage: car.drivetrain.engine.damage,
            pads: car.corners.each_ref().map(|corner| corner.brake.wear),
            clutch: car.drivetrain.clutch_wear,
            gears: car.drivetrain.gear_wear,
            shafts: car.drivetrain.shaft_wear,
        }
    }

    /// Gives `car` this condition (as much fuel as fits its tank).
    pub fn apply(&self, car: &mut Car) {
        car.fuel = Fuel::with(self.fuel, self.grade);
        car.fuel.fit(&car.setup.tank);
        car.load_fuel();
        for ((corner, wear), cords) in car.corners.iter_mut().zip(self.treads).zip(self.cords) {
            corner.tread.wear = wear;
            corner.tread.cords = cords;
        }
        for (corner, wear) in car.corners.iter_mut().zip(self.pads) {
            corner.brake.wear = wear;
        }
        car.drivetrain.engine.damage = self.damage;
        car.drivetrain.clutch_wear = self.clutch;
        car.drivetrain.gear_wear = self.gears;
        car.drivetrain.shaft_wear = self.shafts;
    }

    /// Puts the wear on the parts of `car` (a car's tree) that carry it (`Item::wear`): the
    /// engine's on the parts of it each kind of wear is in (pistons, rods, the head's
    /// valves, the internals' scuffing, the head gasket, the crank's bearings, the turbo), each tire's tread on the
    /// tire at its corner, each shaft's on that shaft (`items::shafts`).
    pub fn put_on(&self, catalogue: &Catalogue, car: &mut Item) {
        let damage = &self.damage;
        each_mut(car, &mut |item| {
            let def = item.def(catalogue);
            let cold = usize::from(def.kind == Kind::Piping(Stage::Cold));
            // Treads, pads and shafts by the corner or the shaft's place (below).
            let placed =
                |wear: &Wear| matches!(wear, Wear::Tread | Wear::Cords | Wear::Pads | Wear::Shaft);
            if def.wear.is_empty() || def.wear.iter().any(placed) {
                return;
            }
            let per = |of: fn(&crate::physics::engine::damage::CylinderWear) -> f32| {
                damage.cylinders.iter().map(of).collect()
            };
            item.set_wear(def, |wear| match wear {
                Wear::Pistons => per(|c| c.piston),
                Wear::Rods => per(|c| c.rod),
                Wear::Valves => per(|c| c.valves),
                Wear::Scuff => per(|c| c.scuff),
                Wear::HeadGasket => vec![damage.head_gasket],
                Wear::Bearings => vec![damage.bearings],
                Wear::Turbo => vec![damage.turbo],
                Wear::Clutch => vec![self.clutch],
                Wear::Gears => self.gears.to_vec(),
                Wear::Coupler => vec![damage.popped[cold]],
                Wear::Tread | Wear::Cords | Wear::Pads | Wear::Shaft => Vec::new(),
            });
        });
        for (corner, tire) in tires_mut(catalogue, car) {
            if let (Some(tread), Some(&cords)) = (self.treads.get(corner), self.cords.get(corner)) {
                let def = &catalogue.defs[tire.def];
                tire.set_wear(def, |wear| match wear {
                    Wear::Tread => tread.to_vec(),
                    Wear::Cords => vec![cords],
                    _ => Vec::new(),
                });
            }
        }
        for (corner, pads) in pads_mut(catalogue, car) {
            if let Some(&wear) = self.pads.get(corner) {
                pads.wear = trimmed(vec![wear]);
            }
        }
        for (shaft, wear) in self.shafts.iter().enumerate() {
            if let Some(item) = shaft_mut(catalogue, car, shaft) {
                item.wear = trimmed(vec![*wear]);
            }
        }
    }

    /// The condition of a car whose parts carry `car`'s wear (see `put_on`), with `fuel`
    /// litres of `grade` in the tank.
    pub fn of_parts(catalogue: &Catalogue, car: &Item, fuel: f32, grade: Grade) -> Self {
        let mut damage = Damage::default();
        let (mut clutch, mut gears) = (0.0, [0.0; MAX_GEARS]);
        for item in car.all() {
            let def = item.def(catalogue);
            for &wear in &def.wear {
                let values = item.wear_of(def, wear);
                let at = |i: usize| values.get(i).copied().unwrap_or(0.0);
                for (i, cylinder) in damage.cylinders.iter_mut().enumerate() {
                    match wear {
                        Wear::Pistons => cylinder.piston = at(i),
                        Wear::Rods => cylinder.rod = at(i),
                        Wear::Valves => cylinder.valves = at(i),
                        Wear::Scuff => cylinder.scuff = at(i),
                        _ => {}
                    }
                }
                match wear {
                    Wear::HeadGasket => damage.head_gasket = at(0),
                    Wear::Bearings => damage.bearings = at(0),
                    // Any turbo failed fails the boost.
                    Wear::Turbo => damage.turbo = damage.turbo.max(at(0)),
                    Wear::Clutch => clutch = at(0),
                    Wear::Gears => gears = std::array::from_fn(at),
                    Wear::Coupler => {
                        let cold = usize::from(def.kind == Kind::Piping(Stage::Cold));
                        damage.popped[cold] = at(0);
                    }
                    _ => {}
                }
            }
        }
        let (mut treads, mut cords) = ([[0.0; RIBS]; 4], [0.0; 4]);
        let mut car = car.clone();
        for (corner, tire) in tires_mut(catalogue, &mut car) {
            let def = &catalogue.defs[tire.def];
            if let Some(tread) = treads.get_mut(corner) {
                let worn = tire.wear_of(def, Wear::Tread);
                for (rib, wear) in tread.iter_mut().enumerate() {
                    *wear = worn.get(rib).copied().unwrap_or(0.0);
                }
            }
            if let Some(cords) = cords.get_mut(corner) {
                *cords = tire
                    .wear_of(def, Wear::Cords)
                    .first()
                    .copied()
                    .unwrap_or(0.0);
            }
        }
        let mut pads = [0.0; 4];
        for (corner, worn) in pads_mut(catalogue, &mut car) {
            if let Some(wear) = pads.get_mut(corner) {
                *wear = worn.wear.first().copied().unwrap_or(0.0);
            }
        }
        let shafts = crate::items::shafts(catalogue, &car).map(|shaft| {
            shaft
                .and_then(|item| item.wear.first().copied())
                .unwrap_or(0.0)
        });
        Self {
            fuel,
            grade,
            treads,
            cords,
            damage,
            pads,
            clutch,
            gears,
            shafts,
        }
    }
}

/// Puts on `car` (a tree) the wear that came since it was made of a car worn as `was`, which
/// wears as `now` by now: on every part of it that's still the one there was (in the same
/// place, as worn as it was then).
pub fn wear_on(catalogue: &Catalogue, car: &mut Item, was: &Item, now: &Item) {
    if (car.def, car.variant) == (was.def, was.variant) && car.wear == was.wear {
        car.wear = now.wear.clone();
    }
    let kinds = |item: &Item| item.def(catalogue).slots.iter().map(|slot| slot.kind);
    let theirs: Vec<Kind> = kinds(was).collect();
    let mut seen: Vec<Kind> = Vec::new();
    let slots: Vec<Kind> = kinds(car).collect();
    for (kind, part) in slots.into_iter().zip(&mut car.slots) {
        // The slot as many of its kind on: on another part (a new block with the old one's
        // head on it) that's the same place.
        let nth = seen.iter().filter(|&&k| k == kind).count();
        seen.push(kind);
        let at = (theirs.iter().enumerate())
            .filter(|(_, k)| **k == kind)
            .nth(nth);
        if let (Some(part), Some((at, _))) = (part, at)
            && let (Some(Some(was)), Some(Some(now))) = (was.slots.get(at), now.slots.get(at))
        {
            wear_on(catalogue, part, was, now);
        }
    }
}

/// The shaft at `shaft`'s place (`drivetrain::SHAFTS`) in a car's tree: see
/// `items::shafts`.
fn shaft_mut<'a>(catalogue: &Catalogue, car: &'a mut Item, shaft: usize) -> Option<&'a mut Item> {
    let slot_of = |item: &Item, kind: Kind| {
        (catalogue.defs[item.def].slots.iter())
            .zip(&item.slots)
            .position(|(slot, fitted)| slot.kind == kind && fitted.is_some())
    };
    match shaft {
        FRONT_SHAFTS => {
            let at = slot_of(car, Kind::DriveShafts)?;
            car.slots[at].as_mut()
        }
        REAR_SHAFTS => {
            let at = slot_of(car, Kind::RearSubframe)?;
            let subframe = car.slots[at].as_mut()?;
            let at = slot_of(subframe, Kind::DriveShafts)?;
            subframe.slots[at].as_mut()
        }
        _ => {
            let at = slot_of(car, Kind::PropShaft)?;
            car.slots[at].as_mut()
        }
    }
}

/// The brake pads in a car's calipers, each with its corner.
fn pads_mut<'a>(catalogue: &Catalogue, car: &'a mut Item) -> Vec<(usize, &'a mut Item)> {
    at_corners_mut(catalogue, car, &[Kind::Caliper, Kind::Pads])
}

/// `f` on every item of the tree.
fn each_mut(item: &mut Item, f: &mut impl FnMut(&mut Item)) {
    f(item);
    for child in item.slots.iter_mut().flatten() {
        each_mut(child, f);
    }
}

/// The tires on a car's wheels, each with its corner.
fn tires_mut<'a>(catalogue: &Catalogue, car: &'a mut Item) -> Vec<(usize, &'a mut Item)> {
    at_corners_mut(catalogue, car, &[Kind::Hub, Kind::Wheel, Kind::Tire])
}

/// The parts at the end of the way `down` from a car's knuckles (each kind on the one before),
/// each with its corner.
fn at_corners_mut<'a>(
    catalogue: &Catalogue,
    car: &'a mut Item,
    down: &[Kind],
) -> Vec<(usize, &'a mut Item)> {
    fn on<'a>(catalogue: &Catalogue, item: &'a mut Item, kind: Kind) -> Option<&'a mut Item> {
        let slots = &catalogue.defs[item.def].slots;
        (slots.iter().zip(&mut item.slots))
            .find(|(slot, _)| slot.kind == kind)
            .and_then(|(_, item)| item.as_mut())
    }
    let slots = &catalogue.defs[car.def].slots;
    (slots.iter().zip(&mut car.slots))
        .filter(|(slot, _)| slot.kind == Kind::Knuckle)
        .enumerate()
        .filter_map(|(corner, (_, knuckle))| {
            let down = down.iter();
            let part = down.fold(knuckle.as_mut(), |item, &kind| on(catalogue, item?, kind));
            Some((corner, part?))
        })
        .collect()
}

/// Wear values without the zeros at the end (none: new), each within 0..1.
pub fn trimmed(mut values: Vec<f32>) -> Vec<f32> {
    for value in &mut values {
        *value = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
    values.truncate(crate::items::MOST_WEAR);
    while values.last() == Some(&0.0) {
        values.pop();
    }
    values
}

/// `spec` as built and in `condition`, as text.
pub fn write(catalogue: &Catalogue, spec: &CarSpec, condition: &Condition) -> String {
    let mut text = format!("# car-sim car\nversion {VERSION}\n");
    let Grade { octane, ethanol } = condition.grade;
    text += &format!("fuel {} {octane} {ethanol}\n", condition.fuel);
    let mut car = spec.car.clone();
    condition.put_on(catalogue, &mut car);
    write_item(catalogue, &car, 0, "-", &mut text);
    text += CARGO;
    text += "\n";
    for item in &spec.cargo {
        write_item(catalogue, item, 0, "-", &mut text);
    }
    text += TUNE;
    text += "\n";
    text += &spec.ecu.to_text_whole(&catalogue.defs[spec.car.def].name);
    text
}

/// Loose parts (each a tree, with what's fitted to it) as text, by the same rules as a
/// car's parts.
pub fn write_items(catalogue: &Catalogue, items: &[Item]) -> String {
    let mut text = String::new();
    for item in items {
        write_item(catalogue, item, 0, "-", &mut text);
    }
    text
}

/// Loose parts written by `write_items`, as `catalogue` has them now: parts gone from it
/// are left out, and so is anything that's no longer a whole part (`Item::fine`).
pub fn read_items(catalogue: &Catalogue, text: &str) -> Vec<Item> {
    let mut parts = Parts::default();
    for line in text.lines() {
        if let Some(rest) = line.trim_end().strip_prefix("part\t") {
            // A broken line is skipped.
            let _ = parts.line(catalogue, rest);
        }
    }
    let items = parts.finish(catalogue);
    let fine = |item: &Item| {
        item.def(catalogue).kind != crate::items::Kind::Chassis && item.fine(catalogue)
    };
    items.into_iter().filter(fine).collect()
}

/// A part read, not yet put into its parent's slot.
struct Read {
    depth: usize,
    /// The slot's name in its parent.
    slot: String,
    /// None for a part gone from the catalogue: it goes, with what's in it.
    item: Option<Item>,
    /// Its required slots saved empty (by name): left so by `fill_new_slots`.
    empty: Vec<String>,
}

/// Trees of parts as they're read, a line at a time.
#[derive(Default)]
struct Parts {
    stack: Vec<Read>,
    /// The trees read whole.
    roots: Vec<Item>,
    /// Fill each part's required slots new since it was saved (a car's parts, not loose
    /// ones: `fill_new_slots`).
    fill: bool,
}

impl Parts {
    /// A `part` line (after the word).
    fn line(&mut self, catalogue: &Catalogue, rest: &str) -> Result<(), String> {
        let fields: Vec<&str> = rest.split('\t').collect();
        let [depth, slot, id, paint, variant, knobs @ ..] = fields.as_slice() else {
            return Err(format!("a broken line: part\t{rest}"));
        };
        let depth: usize = depth
            .parse()
            .map_err(|_| format!("a broken line: part\t{rest}"))?;
        self.settle(catalogue, depth);
        let mut read = Read {
            depth,
            slot: slot.to_string(),
            item: None,
            empty: Vec::new(),
        };
        let id = (REPLACED.iter().find(|(old, _)| old == id)).map_or(*id, |(_, new)| *new);
        let Some(def) = crate::items::by_id(catalogue, id) else {
            bevy::log::warn!("A saved part {id} isn't in the catalogue any more");
            self.stack.push(read);
            return Ok(());
        };
        let made = &catalogue.defs[def];
        // A size not made any more goes as a part does; a place in a list of the code's
        // that isn't one is the first.
        let size = variant_of(made, variant);
        if size.is_none() && !made.variants.is_empty() {
            bevy::log::warn!("A saved part {id} isn't made in {variant} any more");
            self.stack.push(read);
            return Ok(());
        }
        let mut item = Item::new(catalogue, def, 0);
        // (By its name in cars saved before the paints had ids.)
        item.paint = made.painted.then(|| {
            (catalogue
                .paints
                .iter()
                .position(|p| p.id == *paint || p.name == *paint))
            .unwrap_or_else(|| catalogue.chassis.first().map_or(0, |c| c.paint))
        });
        item.variant = size.unwrap_or(0);
        for (name, value) in knobs.iter().filter_map(|knob| knob.split_once('=')) {
            if name == EMPTY {
                read.empty.push(value.to_string());
                continue;
            }
            if name == SHAPE && made.made() {
                item.shape = Shape::parse(value).map(Box::new);
                continue;
            }
            if name == WEAR && made.knobs.iter().all(|k| k.name != WEAR) {
                let values = value.split(',').map(|w| w.parse().unwrap_or(0.0)).collect();
                item.wear = if !made.wear.is_empty() {
                    trimmed(values)
                } else {
                    Vec::new()
                };
                continue;
            }
            set_knob(catalogue, &mut item, name, value);
        }
        // (A made part without a shape it can have is none.)
        if item.shape_fits(catalogue) {
            read.item = Some(item);
        } else {
            bevy::log::warn!("A saved part {id} has no shape it could be made to");
        }
        self.stack.push(read);
        Ok(())
    }

    /// Puts every part on the stack at `depth` or deeper into its parent's slot (by the
    /// slot's name: the first free one called so that takes it, else any free one that
    /// takes it), a tree's root among the roots. A part without a slot for it, or whose
    /// parent is gone, goes.
    fn settle(&mut self, catalogue: &Catalogue, depth: usize) {
        while self.stack.last().is_some_and(|read| read.depth >= depth) {
            let read = self.stack.pop().expect("a part");
            let Some(mut item) = read.item else {
                continue;
            };
            if self.fill {
                // Inside the long block it's in, if any (or is).
                let engine = (self.stack.iter().rev())
                    .filter_map(|read| read.item.as_ref())
                    .find_map(|item| match catalogue.defs[item.def].does {
                        Does::Block { family, version } => Some((family, version)),
                        _ => None,
                    });
                fill_new_slots(catalogue, &mut item, engine, &read.empty);
            }
            let Some(parent) = self.stack.last_mut() else {
                self.roots.push(item);
                continue;
            };
            let Some(holder) = &mut parent.item else {
                continue;
            };
            let slots = &catalogue.defs[holder.def].slots;
            let def = &catalogue.defs[item.def];
            let named = slots.iter().any(|s| s.name == read.slot && s.takes(def));
            let free = (slots.iter().zip(&holder.slots)).position(|(s, fitted)| {
                fitted.is_none() && s.takes(def) && (!named || s.name == read.slot)
            });
            match free {
                Some(place) => holder.slots[place] = Some(item),
                None => bevy::log::warn!("A saved part {} has no slot any more", def.id),
            }
        }
    }

    /// The trees read.
    fn finish(mut self, catalogue: &Catalogue) -> Vec<Item> {
        self.settle(catalogue, 0);
        self.roots
    }
}

/// `item`'s knob called `name` set to `value`, if it has one.
fn set_knob(catalogue: &Catalogue, item: &mut Item, name: &str, value: &str) {
    let knobs = &catalogue.defs[item.def].knobs;
    let place = knobs.iter().position(|k| k.name == name);
    if let (Some(place), Ok(value)) = (place, value.parse::<f32>()) {
        item.knobs[place] = value;
    }
}

/// Every engine part, horn, sound deadening, bushings, top mounts and cluster slot of `item` (a
/// part read, inside a long block of the engine version `engine` (family, version) if it's in
/// one) that must be filled and isn't, unless saved empty (named in `empty`), was added since
/// the car was saved, and is filled: an engine part slot inside a long block with that engine
/// version's factory part (its own injectors), one elsewhere with the slot's "None", a cluster's
/// with the nearest trim's (`Cluster::factory_for`), the others with its chassis' base trim's;
/// each part put in filled so all through. Its parts already fitted were seen to as they were
/// read.
fn fill_new_slots(
    catalogue: &Catalogue,
    item: &mut Item,
    engine: Option<(usize, usize)>,
    empty: &[String],
) {
    fill_slots_in(catalogue, item, engine, empty, false);
}

/// An engine without a turbo has "None" for its diverter valve
/// (its block's file lists none), but nothing takes the valve out with the
/// turbo: a car read with the stock (recirculating) valve and no turbo (taken off since
/// the valve went in), where it does nothing, gets "None" in its place (the valve is
/// gone). A vented valve stays.
fn drop_idle_charge_parts(catalogue: &Catalogue, car: &mut Item) {
    use crate::catalogue::DIVERTER;
    let turbo = (car.all().iter()).any(|item| {
        let def = item.def(catalogue);
        !def.absent && def.kind == Kind::Turbo
    });
    let slots = car.def(catalogue).slots.clone();
    for (slot, place) in slots.iter().zip(&mut car.slots) {
        let Kind::EnginePart(s) = slot.kind else {
            continue;
        };
        let idle = s == DIVERTER && !turbo;
        let recirculates = |item: &Item| match item.def(catalogue).does {
            Does::EnginePart { slot, part } => {
                let part = &catalogue.slots[slot].parts[part];
                !item.def(catalogue).absent && !part.effects.contains(&Effect::Vented)
            }
            _ => false,
        };
        if !idle || !place.as_ref().is_some_and(recirculates) {
            continue;
        }
        let none = (catalogue.defs.iter()).position(|def| def.absent && slot.takes(def));
        if let Some(none) = none {
            *place = Some(Item::new(catalogue, none, 0));
        }
    }
}

/// `fill_new_slots` in `item`, inside a long block of the engine version `engine`
/// (family, version) if it's in one, but in the slots named in `empty`; in what's fitted
/// to it too if `deep`.
fn fill_slots_in(
    catalogue: &Catalogue,
    item: &mut Item,
    engine: Option<(usize, usize)>,
    empty: &[String],
    deep: bool,
) {
    let engine = match catalogue.defs[item.def].does {
        Does::Block { family, version } => Some((family, version)),
        _ => engine,
    };
    let slots = catalogue.defs[item.def].slots.clone();
    let cluster = (slots.iter().any(|slot| slot.kind == Kind::Cluster))
        .then(|| crate::cluster::Cluster::factory_for(catalogue, item))
        .flatten();
    for (slot, place) in slots.iter().zip(&mut item.slots) {
        let first = match (place.as_mut(), slot.kind) {
            (Some(child), _) => {
                if deep {
                    fill_slots_in(catalogue, child, engine, &[], true);
                }
                continue;
            }
            _ if empty.contains(&slot.name) => continue,
            (None, Kind::EnginePart(s)) if slot.required => {
                let part = engine.and_then(|(family, version)| {
                    let preset = &catalogue
                        .families
                        .get(family)?
                        .versions
                        .get(version)?
                        .preset;
                    preset.chosen.get(s).copied()
                });
                let part = part.or(catalogue.slots[s].none);
                // Pistons made for the block.
                let block = engine.and_then(|(family, version)| {
                    let block = Does::Block { family, version };
                    catalogue.defs.iter().find(|def| def.does == block)
                });
                (catalogue.defs.iter()).position(|def| {
                    part.is_some_and(|part| def.does == Does::EnginePart { slot: s, part })
                        && slot.takes(def)
                        && block
                            .is_none_or(|block| crate::items::made_for_block(catalogue, def, block))
                })
            }
            // The horn and the sound deadening the chassis' base trim has (any that
            // fits otherwise).
            (None, kind @ (Kind::Horn | Kind::Deadening | Kind::Bushings | Kind::TopMounts))
                if slot.required =>
            {
                let stock = (catalogue.trims.iter())
                    .find(|trim| trim.base && trim.car.def == item.def)
                    .and_then(|trim| {
                        let slots = &catalogue.defs[trim.car.def].slots;
                        (slots.iter().zip(&trim.car.slots))
                            .find(|(slot, _)| slot.kind == kind)
                            .and_then(|(_, part)| part.as_ref())
                            .map(|part| part.def)
                    });
                stock.or_else(|| (catalogue.defs.iter()).position(|def| slot.takes(def)))
            }
            // The factory cluster of the chassis' trim nearest the car.
            (None, Kind::Cluster) if slot.required => cluster,
            _ => None,
        };
        if let Some(def) = first {
            let mut new = Item::new(catalogue, def, 0);
            fill_slots_in(catalogue, &mut new, engine, &[], true);
            *place = Some(new);
        }
    }
}

/// What a size is saved as: a variant's name, else its place in a list of the code's.
fn variant_text(def: &crate::items::PartDef, variant: usize) -> String {
    (def.variants.get(variant)).map_or_else(|| variant.to_string(), |made| made.name.clone())
}

fn variant_of(def: &crate::items::PartDef, text: &str) -> Option<usize> {
    if !def.variants.is_empty() {
        return def.variants.iter().position(|variant| variant.name == text);
    }
    text.parse().ok()
}

fn write_item(catalogue: &Catalogue, item: &Item, depth: usize, slot: &str, text: &mut String) {
    let def = item.def(catalogue);
    let paint = item
        .paint
        .and_then(|paint| catalogue.paints.get(paint))
        .map_or("-", |paint| paint.id.as_str());
    *text += &format!(
        "part\t{depth}\t{slot}\t{}\t{paint}\t{}",
        def.id,
        variant_text(def, item.variant)
    );
    for (knob, value) in def.knobs.iter().zip(&item.knobs) {
        *text += &format!("\t{}={value}", knob.name);
    }
    if !item.wear.is_empty() {
        let wear: Vec<String> = item.wear.iter().map(f32::to_string).collect();
        *text += &format!("\t{WEAR}={}", wear.join(","));
    }
    if let Some(shape) = &item.shape {
        *text += &format!("\t{SHAPE}={}", shape.text());
    }
    // A required slot left empty stays so (not filled as one new since: `fill_new_slots`).
    for (slot, fitted) in def.slots.iter().zip(&item.slots) {
        if slot.required && fitted.is_none() {
            *text += &format!("\t{EMPTY}={}", slot.name);
        }
    }
    *text += "\n";
    for (slot, fitted) in def.slots.iter().zip(&item.slots) {
        if let Some(fitted) = fitted {
            write_item(catalogue, fitted, depth + 1, &slot.name, text);
        }
    }
}

/// Reads a car written by `write`, as `catalogue` has its parts now: what it's built of
/// (checked as a car from a player's game is) and its condition. Only a car saved in
/// this format (`VERSION`) reads: any other version, or none, is an error.
pub fn read(catalogue: &Shared, text: &str) -> Result<(CarSpec, Condition), String> {
    let (car_text, tune) = match text.split_once(&format!("\n{TUNE}\n")) {
        Some((car, tune)) => (car, tune),
        None => (text, ""),
    };
    let version = (car_text.lines())
        .find_map(|line| line.trim_end().strip_prefix("version "))
        .map(str::trim);
    if version.and_then(|v| v.parse().ok()) != Some(VERSION) {
        return Err(format!(
            "a car saved in another format (version {})",
            version.unwrap_or("unknown")
        ));
    }
    let mut fuel = None;
    // The car's parts (filling slots new since), then (from the `cargo` line on) what it
    // carries.
    let mut car_parts = Parts {
        fill: true,
        ..Parts::default()
    };
    let mut cargo_parts: Option<Parts> = None;
    for line in car_text.lines() {
        let line = line.trim_end();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line == CARGO {
            cargo_parts.get_or_insert_with(Parts::default);
            continue;
        }
        if let Some(rest) = line.strip_prefix("part\t") {
            cargo_parts
                .as_mut()
                .unwrap_or(&mut car_parts)
                .line(catalogue, rest)?;
            continue;
        }
        let mut words = line.split_whitespace();
        let key = words.next().unwrap_or_default();
        let numbers: Vec<f32> = words.filter_map(|w| w.parse().ok()).collect();
        if let ("fuel", [litres, octane, ethanol]) = (key, numbers.as_slice()) {
            let grade = Grade {
                octane: *octane,
                ethanol: *ethanol,
            };
            fuel = Some((*litres, grade));
        }
    }
    let mut car = car_parts
        .finish(catalogue)
        .into_iter()
        .next()
        .ok_or("no chassis")?;
    drop_idle_charge_parts(catalogue, &mut car);
    let loose = |item: &Item| {
        item.def(catalogue).kind != crate::items::Kind::Chassis && item.fine(catalogue)
    };
    let cargo = cargo_parts.map_or_else(Vec::new, |parts| parts.finish(catalogue));
    let cargo: Vec<Item> = cargo.into_iter().filter(loose).collect();
    let cargo = crate::cargo::fitting(catalogue, &car, cargo);
    let (build, parts) = car
        .resolve(catalogue)
        .map_err(|e| format!("not a car: {}", e.0))?;
    // (A factory ECU's own maps are what it has where the text says nothing.)
    let mut ecu = match &parts.ecu_def().tune {
        Some(tune) => tune.clone(),
        None => Ecu::blank(&parts.hardware(), parts.ecu_model()),
    };
    ecu.model = parts.ecu_model();
    ecu.read_text(tune);
    let spec = CarSpec {
        car,
        build,
        parts,
        ecu,
        cargo,
    };
    // Checked as a car from a player's game.
    let spec: CarSpec = decode_with(&encode(&spec), Some(catalogue)).ok_or(
        "not a car the catalogue allows (a part in the wrong place, a setting out of range)",
    )?;
    let pump = Grade::petrol(spec.parts.octane());
    let (litres, grade) = fuel.unwrap_or((spec.build.chassis().tank.litres, pump));
    let finite = |x: f32| x.is_finite().then_some(x);
    let litres = finite(litres).unwrap_or(0.0).max(0.0);
    let grade = match grade.is_finite() {
        true => grade.held(),
        false => Grade::PUMP,
    };
    // The wear is on the parts.
    let condition = Condition::of_parts(catalogue, &spec.car, litres, grade);
    Ok((spec, condition))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::terrain::Terrain;

    fn car(chassis: usize, option: usize) -> (CarSpec, Car) {
        car_in(&crate::catalogue::builtin(), chassis, option)
    }

    /// `car` of `catalogue`'s.
    fn car_in(
        catalogue: &crate::catalogue::Shared,
        chassis: usize,
        option: usize,
    ) -> (CarSpec, Car) {
        let setup = CarSetup::factory_in(catalogue, chassis, option);
        let spec = CarSpec::of(&setup);
        let car = Car::spawn_at(setup, &Terrain::flat(), 0.0, 0.0, 0.0);
        (spec, car)
    }

    /// Every stock car, worn, comes back as it was.
    #[test]
    fn a_saved_car_reads_back_as_it_was() {
        // (With parts for hardware the factory doesn't fit: the programmable ECU.)
        let catalogue = crate::catalogue::with_every_variant();
        for (chassis, made) in catalogue.chassis.iter().enumerate() {
            for (option, programmable) in
                (0..made.engines.len()).flat_map(|o| [(o, false), (o, true)])
            {
                let (mut spec, mut car) = car_in(&catalogue, chassis, option);
                // A programmable ECU with a tune of its own,
                // a painted bonnet, some wear and fuel burnt.
                if programmable {
                    let hardware = spec.parts.hardware();
                    spec.parts.ecu = (catalogue.ecus.iter())
                        .position(|e| {
                            let drives = e.model.injection.direct() || hardware.direct.is_none();
                            !e.model.flashed && e.model.cylinders >= hardware.cylinders && drives
                        })
                        .unwrap();
                    spec.ecu.model = spec.parts.ecu_model();
                    spec.car = crate::items::assemble(
                        &catalogue,
                        Some(&spec.car),
                        &spec.build,
                        &spec.parts,
                    )
                    .unwrap();
                    // (Its injection's throttle is wider than the carburettor's: the inlet
                    // pipe that's in the car doesn't meet it.)
                    let (_, resolved) = spec.car.resolve(&catalogue).unwrap();
                    spec.parts.intake = resolved.intake;
                    spec.ecu.intake = spec.parts.hardware().intake.calibrated();
                    spec.ecu.rev_limit -= 123.5;
                    spec.ecu.spark.set_cell(&[3, 4], 17.25);
                }
                // And a silencer in the trunk (a formula car has none).
                let silencer =
                    crate::items::by_id(&catalogue, "vireo.exhaust.b16.silencer").unwrap();
                if !made.hold.areas.is_empty() {
                    spec.cargo = vec![Item::new(&catalogue, silencer, 0)];
                }
                car.fuel = Fuel::with(17.3, crate::physics::fuel::Grade::petrol(97.5));
                car.corners[2].tread.wear = [0.1, 0.2, 0.3, 0.2, 0.15];
                car.drivetrain.engine.damage.cylinders[1].piston = 0.4;
                car.drivetrain.engine.damage.head_gasket = 0.05;
                let text = write(&catalogue, &spec, &Condition::of(&car));
                let (read, condition) = read(&catalogue, &text).expect("reads back");
                // The wear on the parts.
                Condition::of(&car).put_on(&catalogue, &mut spec.car);
                assert_eq!(read, spec, "{text}");
                assert_eq!(condition, Condition::of(&car));
            }
        }
    }

    /// The shafts' wear comes back as saved, on the shafts.
    #[test]
    fn shaft_wear_reads_back() {
        let catalogue = crate::catalogue::builtin();
        let bothy = (catalogue.trims.iter())
            .find(|t| t.id == "bothy.2-4-awd")
            .unwrap();
        let setup = CarSetup::of_trim(&catalogue, &bothy.id).unwrap();
        let spec = CarSpec::of(&setup);
        let mut car = Car::spawn_at(setup, &Terrain::flat(), 0.0, 0.0, 0.0);
        car.drivetrain.shaft_wear = [1.0, 0.25, 0.5];
        let text = write(&catalogue, &spec, &Condition::of(&car));
        // Read with the wear on the parts.
        let worn = |shafts| {
            let mut worn = spec.clone();
            let condition = Condition {
                shafts,
                ..Condition::of(&car)
            };
            condition.put_on(&catalogue, &mut worn.car);
            worn
        };
        let (back, condition) = read(&catalogue, &text).expect("reads back");
        assert_eq!(back, worn([1.0, 0.25, 0.5]));
        assert_eq!(condition.shafts, [1.0, 0.25, 0.5]);
    }

    #[test]
    fn the_wear_goes_onto_the_parts_it_is_in() {
        let catalogue = crate::catalogue::builtin();
        let (spec, mut car) = car(0, 0);
        let damage = &mut car.drivetrain.engine.damage;
        damage.cylinders[1].piston = 0.4;
        damage.cylinders[2].rod = 0.3;
        damage.cylinders[0].valves = 0.2;
        damage.bearings = 0.1;
        damage.cylinders[3].scuff = 0.5;
        car.corners[3].tread.wear = [0.1, 0.2, 0.3, 0.2, 0.15];
        // The front left tire has popped.
        car.corners[0].tread.wear = [1.0; RIBS];
        car.corners[0].tread.cords = 1.0;
        let condition = Condition::of(&car);
        let mut tree = spec.car.clone();
        condition.put_on(&catalogue, &mut tree);
        let worn = |id: &str| {
            (tree.all().into_iter())
                .find(|item| item.def(&catalogue).id == id)
                .map(|item| item.wear.clone())
                .unwrap()
        };
        // The pistons' knock damage, then their scuffing, a value for each of the four.
        assert_eq!(
            worn("b-series.pistons.b16"),
            [0.0, 0.4, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5]
        );
        assert_eq!(worn("b-series.connecting-rods.b16"), [0.0, 0.0, 0.3]);
        assert_eq!(worn("b-series.head.b16"), [0.2]);
        assert_eq!(worn("b-series.crankshaft.b16"), [0.1]);
        assert!(worn("b-series.head-gasket.stock").is_empty());
        let tires = tires_mut(&catalogue, &mut tree);
        assert_eq!(tires[0].1.wear, [1.0; RIBS + 1]);
        assert_eq!(tires[3].1.wear, [0.1, 0.2, 0.3, 0.2, 0.15]);
        // A popped tire is worth nothing.
        assert_eq!(crate::trade::worn_value(&catalogue, tires[0].1), 0);
        let back = Condition::of_parts(&catalogue, &tree, condition.fuel, condition.grade);
        assert_eq!(back, condition);
        // Both kinds of the pistons' wear come back from a save and over the wire.
        let (saved, read_back) = read(&catalogue, &write(&catalogue, &spec, &condition)).unwrap();
        assert_eq!(saved.car, tree);
        assert_eq!(read_back.damage, condition.damage);
        assert_eq!(read_back.cords, [1.0, 0.0, 0.0, 0.0]);
        let mut again = Car::spawn_at(car.setup.clone(), &Terrain::flat(), 0.0, 0.0, 0.0);
        read_back.apply(&mut again);
        assert!(again.corners[0].tread.popped() && !again.corners[1].tread.popped());
        let wire: Item =
            crate::net::wire::decode_with(&crate::net::wire::encode(&tree), Some(&catalogue))
                .unwrap();
        assert_eq!(wire, tree);
    }

    #[test]
    fn a_part_gone_from_the_catalogue_goes_from_the_car() {
        let catalogue = crate::catalogue::builtin();
        let (spec, car) = car(0, 0);
        let text = write(&catalogue, &spec, &Condition::of(&car));
        // The passenger seat isn't there any more: the car comes without it.
        let seat = (spec.car.slots.iter().flatten())
            .map(|item| &catalogue.defs[item.def])
            .find(|def| matches!(def.kind, crate::items::Kind::Seat(_)))
            .unwrap();
        let line = text
            .lines()
            .find(|line| line.contains("Passenger seat"))
            .expect("a passenger seat");
        let gone = text.replace(line, &line.replace(&seat.id, "seat.gone"));
        let (read, _) = read(&catalogue, &gone).expect("still a car");
        assert!(read.car.all().len() < spec.car.all().len());
        // An engine gone leaves a car without one.
        let engine = text.lines().find(|l| l.contains("\tEngine\t")).unwrap();
        let id = engine.split('\t').nth(3).unwrap();
        let broken = text.replace(engine, &engine.replace(id, "engine.gone"));
        let (engineless, _) = super::read(&catalogue, &broken).expect("a car without an engine");
        assert_eq!(
            engineless.parts.fitted,
            crate::physics::engine::parts::Fitted::Absent
        );
    }

    #[test]
    fn loose_parts_read_back() {
        let catalogue = crate::catalogue::builtin();
        let car = &crate::catalogue::trim(&catalogue, "vireo.2-0").car;
        let wheel = car.find(&catalogue, crate::items::Kind::Wheel).unwrap();
        let engine = car.find(&catalogue, crate::items::Kind::LongBlock).unwrap();
        let items = vec![wheel.clone(), engine.clone()];
        let text = write_items(&catalogue, &items);
        assert_eq!(read_items(&catalogue, &text), items);
        // A car isn't a loose part.
        assert!(
            read_items(
                &catalogue,
                &write_items(&catalogue, std::slice::from_ref(car))
            )
            .is_empty()
        );
    }

    /// A car saved in any format but today's is refused, with its version.
    #[test]
    fn a_car_saved_in_another_format_is_refused() {
        let catalogue = crate::catalogue::builtin();
        let (spec, car) = car(0, 0);
        let text = write(&catalogue, &spec, &Condition::of(&car));
        let now = format!("version {VERSION}\n");
        assert!(text.contains(&now));
        assert!(read(&catalogue, &text).is_ok());
        for other in [1, 2, VERSION - 1, VERSION + 1] {
            let old = text.replace(&now, &format!("version {other}\n"));
            let why = read(&catalogue, &old).unwrap_err();
            let expected = format!("a car saved in another format (version {other})");
            assert_eq!(why, expected);
        }
        // Without a version, or with one that's no number.
        let why = read(&catalogue, &text.replace(&now, "")).unwrap_err();
        assert_eq!(why, "a car saved in another format (version unknown)");
        let why = read(&catalogue, &text.replace(&now, "version four\n")).unwrap_err();
        assert_eq!(why, "a car saved in another format (version four)");
    }

    /// A car saved before a required engine part's slot was there gets its engine's
    /// factory part (a long block's own injectors and their pump).
    #[test]
    fn a_new_required_slot_is_filled_with_the_factory_part() {
        let catalogue = crate::catalogue::builtin();
        let trim = (catalogue.trims.iter())
            .find(|t| t.id == "harlow.2-3t")
            .unwrap();
        let setup = CarSetup::of_trim(&catalogue, &trim.id).unwrap();
        let spec = CarSpec::of(&setup);
        let car = Car::spawn_at(setup, &Terrain::flat(), 0.0, 0.0, 0.0);
        let text = write(&catalogue, &spec, &Condition::of(&car));
        let new = [
            "\tDirect injectors\t",
            "\tHigh-pressure pump\t",
            "\tKnock sensor\t",
        ];
        let before: Vec<&str> = (text.lines())
            .filter(|line| !new.iter().any(|slot| line.contains(slot)))
            .collect();
        assert_eq!(before.len() + 3, text.lines().count());
        let (read, _) = read(&catalogue, &(before.join("\n") + "\n")).expect("a car");
        assert_eq!(read, spec);
    }

    /// A car saved before the sound deadening's slot was there gets its chassis' stock
    /// deadening; one saved with it taken out comes back without.
    #[test]
    fn sound_deadening_is_filled_in_only_where_it_was_never_taken_out() {
        use crate::items::Kind;
        // (With the light deadening, which no trim of the Vireo's has.)
        let catalogue = crate::catalogue::with_every_variant();
        let (spec, car) = car_in(&catalogue, 0, 0);
        assert!(spec.car.find(&catalogue, Kind::Deadening).is_some());
        let text = write(&catalogue, &spec, &Condition::of(&car));
        let before: Vec<&str> = (text.lines())
            .filter(|line| !line.contains("\tSound deadening\t"))
            .collect();
        assert_eq!(before.len() + 1, text.lines().count());
        let (read_back, _) = read(&catalogue, &(before.join("\n") + "\n")).expect("a car");
        assert_eq!(read_back, spec);
        // Taken out.
        let mut tree = spec.car.clone();
        let slots = tree.def(&catalogue).slots.clone();
        for (slot, place) in slots.iter().zip(&mut tree.slots) {
            if slot.kind == Kind::Deadening {
                *place = None;
            }
        }
        let setup = CarSetup::looked_at(&catalogue, &tree, &[]).expect("a car");
        assert_eq!(setup.build.deadening, 0.0);
        // Lighter by what it weighs.
        let deadening = (catalogue.defs.iter())
            .find(|def| def.kind == Kind::Deadening && def.id == "vireo.sound-deadening")
            .expect("the Vireo's")
            .mass;
        let full = car.setup.mass_with(0.0);
        let lighter = full - setup.mass_with(0.0);
        assert!(
            (lighter - deadening).abs() < 0.01,
            "{lighter} kg, {deadening} kg"
        );
        let bare = CarSpec::of(&setup);
        let car = Car::spawn_at(setup, &Terrain::flat(), 0.0, 0.0, 0.0);
        let text = write(&catalogue, &bare, &Condition::of(&car));
        let (read_back, _) = read(&catalogue, &text).expect("a car");
        // (A car only looked at has no engine maps: its tree and build are what count.)
        assert_eq!(read_back.car, bare.car);
        assert_eq!(read_back.build.deadening, 0.0);
        // The light one: lighter than the full one, part of its deadening.
        let mut tree = spec.car.clone();
        let light = crate::items::by_id(&catalogue, "vireo.sound-deadening.light")
            .expect("the Vireo's light one");
        for (slot, place) in slots.iter().zip(&mut tree.slots) {
            if slot.kind == Kind::Deadening {
                *place = Some(crate::items::Item::new(&catalogue, light, 0));
            }
        }
        let setup = CarSetup::looked_at(&catalogue, &tree, &[]).expect("a car");
        assert!(setup.build.deadening > 0.0 && setup.build.deadening < 1.0);
        let lighter = full - setup.mass_with(0.0);
        assert!(lighter > 0.0 && lighter < deadening, "{lighter} kg");
    }

    /// A car saved before the instrument cluster's slot was there gets the factory
    /// cluster of its own trim (the Harlow 2.3T automatic's reads further than the
    /// manual's); one saved with its cluster taken out comes back without.
    #[test]
    fn saved_cars_get_their_trims_factory_cluster() {
        use crate::cluster::Cluster;
        let catalogue = crate::catalogue::builtin();
        let without = |text: &str| {
            let before: Vec<&str> = (text.lines())
                .filter(|line| !line.contains("\tInstrument cluster\t"))
                .collect();
            assert_eq!(before.len() + 1, text.lines().count());
            before.join("\n") + "\n"
        };
        let speedos: Vec<u16> = ["harlow.2-3t", "harlow.2-3t-auto", "harlow.5-0"]
            .into_iter()
            .map(|trim| {
                let setup = CarSetup::of_trim(&catalogue, trim).unwrap();
                let spec = CarSpec::of(&setup);
                let car = Car::spawn_at(setup, &Terrain::flat(), 0.0, 0.0, 0.0);
                let text = write(&catalogue, &spec, &Condition::of(&car));
                let (read_back, _) = read(&catalogue, &without(&text)).expect("a car");
                assert_eq!(read_back.car, spec.car, "{trim}");
                Cluster::of(&catalogue, &read_back.car).unwrap().speedo
            })
            .collect();
        assert!(
            speedos[1] > speedos[0] && speedos[2] > speedos[0],
            "{speedos:?}"
        );
        // Taken out, it stays out.
        let (spec, car) = car(6, 0);
        let mut tree = spec.car.clone();
        let slots = tree.def(&catalogue).slots.clone();
        for (slot, place) in slots.iter().zip(&mut tree.slots) {
            if slot.kind == Kind::Cluster {
                *place = None;
            }
        }
        let bare = CarSpec { car: tree, ..spec };
        let text = write(&catalogue, &bare, &Condition::of(&car));
        let (read_back, _) = read(&catalogue, &text).expect("a car");
        assert!(Cluster::of(&catalogue, &read_back.car).is_none());
    }

    /// The fenders of the Pipit's old widebody kit come back as its one fender, on a car and loose;
    /// the flares that were welded on are part of its shell now.
    #[test]
    fn an_old_widebody_pipit_has_the_wide_body_everyone_has() {
        let catalogue = crate::catalogue::builtin();
        let old = include_str!("catalogue/testdata/saved/pipit.1-6-r4.car");
        assert_eq!(old.matches("\tpipit.fender.wide\t").count(), 2);
        assert_eq!(old.matches("\tpipit.flares.rear\t").count(), 1);
        let (spec, _) = read(&catalogue, old).expect("a car");
        assert_eq!(
            spec.car,
            crate::catalogue::trim(&catalogue, "pipit.1-6-r4").car
        );
        let fender = Kind::Body(crate::items::Panel::Fender);
        let fender = spec.car.find(&catalogue, fender).unwrap();
        let text = write_items(&catalogue, std::slice::from_ref(fender));
        let loose = text.replace("\tpipit.fender\t", "\tpipit.fender.wide\t");
        assert_ne!(loose, text);
        assert_eq!(read_items(&catalogue, &loose), std::slice::from_ref(fender));
    }

    /// What's in a part gone from the catalogue goes with it.
    #[test]
    fn what_is_in_a_part_gone_goes_with_it() {
        let catalogue = crate::catalogue::builtin();
        let car = &crate::catalogue::trim(&catalogue, "vireo.2-0").car;
        let wheel = car.find(&catalogue, Kind::Wheel).unwrap();
        assert!(wheel.find(&catalogue, Kind::Tire).is_some());
        let text = write_items(&catalogue, std::slice::from_ref(wheel));
        assert_eq!(read_items(&catalogue, &text), std::slice::from_ref(wheel));
        let id = &wheel.def(&catalogue).id;
        let gone = text.replacen(&format!("\t{id}\t"), "\twheel.gone\t", 1);
        assert_ne!(gone, text);
        assert!(read_items(&catalogue, &gone).is_empty());
        // A tire of a size not made any more goes alone, its rim stays.
        let size = wheel.find(&catalogue, Kind::Tire).unwrap().tire(&catalogue);
        let gone = text.replacen(&size.unwrap().label(), "95/90 R9", 1);
        let read = read_items(&catalogue, &gone);
        assert!(read[0].find(&catalogue, Kind::Tire).is_none());
        assert!(read[0].find(&catalogue, Kind::Rim).is_some());
    }
}
