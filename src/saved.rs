//! A car as the server keeps it between sessions: text, readable whatever the catalogue
//! has become. What it's built of goes by the definitions' string ids, slot and knob names,
//! paint names and sizes' labels (a definition gone takes its item with it, a knob gone
//! is dropped, a new one starts where it starts), each part's wear (the engine's on the
//! parts it's in, the tires' on the tires: see `Condition::put_on`), then the ECU's tune
//! (all of it). The fuel is the car's own.
//!
//! ```text
//! # car-sim car
//! version 2
//! fuel 31.5 96.2
//! part 0 -  vireo  putty  0  Brake force=1 …  (tab-separated: depth, slot, id, paint,
//! part 1 Front bumper  vireo.bumper.front …    variant, knobs as name=value, and its
//! part 3 Pistons  pistons.stock  -  0  wear=0.1,0,0.02   wear if it has any)
//! cargo                                      (then the loose parts it carries, each a
//! part 0 -  silencer.stock  -  0              tree from depth 0)
//! tune
//! # car-sim ECU tune …
//! ```
//!
//! Catalogue changes a saved car survives by itself: a definition gone (its item and
//! what's in it are dropped), a knob gone or new, a slot renamed (its part goes into the
//! first free slot of its kind), a required engine part or steering knuckle slot new
//! (filled with the engine version's factory part where it's in a long block, else its
//! first part). A definition renamed goes into `RENAMED`; anything else
//! that changes how a car is saved bumps `VERSION` and reads the older version's text
//! into the new. (Version 4 came with the injectors' and knock sensor's slots: older cars get
//! their engine's factory ones, and a server from before doesn't load a car with them.)

use crate::car::Car;
use crate::catalogue::{Catalogue, Shared};
use crate::items::{Does, Item, Kind, Wear};
use crate::net::wire::{decode_with, encode};
use crate::physics::drivetrain::{FRONT_SHAFTS, MAX_GEARS, REAR_SHAFTS, SHAFTS};
use crate::physics::engine::damage::Damage;
use crate::physics::engine::ecu::Ecu;
use crate::physics::fuel::Fuel;
use crate::physics::tire::RIBS;
use crate::spec::CarSpec;
use crate::wheels::{Rim, TireSize};

/// The format's version.
const VERSION: u32 = 4;

/// Definitions renamed since cars were saved: (old id, new id).
const RENAMED: [(&str, &str); 2] = [
    ("tessel.tunnel-kit", "tessel.tunnel"),
    ("aldine.tunnel-kit", "aldine.tunnel"),
];

/// Each part's wear is a field `wear=…` after its knobs.
const WEAR: &str = "wear";

/// Where the loose parts carried begin.
const CARGO: &str = "cargo";

/// Where the tune begins: everything after this line.
const TUNE: &str = "tune";

/// How worn a car is and what's in its tank: what a car built anew from what it's built
/// of doesn't know.
#[derive(Clone, Debug, PartialEq)]
pub struct Condition {
    pub fuel: f32,
    pub octane: f32,
    /// Each corner's ribs' wear (0 new, 1 worn through).
    pub treads: [[f32; RIBS]; 4],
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
            octane: car.fuel.octane(),
            treads: car.corners.each_ref().map(|corner| corner.tread.wear),
            damage: car.drivetrain.engine.damage,
            pads: car.corners.each_ref().map(|corner| corner.brake.wear),
            clutch: car.drivetrain.clutch_wear,
            gears: car.drivetrain.gear_wear,
            shafts: car.drivetrain.shaft_wear,
        }
    }

    /// Gives `car` this condition (as much fuel as fits its tank).
    pub fn apply(&self, car: &mut Car) {
        car.fuel = Fuel::with(self.fuel, self.octane);
        car.fuel.fit(&car.setup.tank);
        car.load_fuel();
        for (corner, wear) in car.corners.iter_mut().zip(self.treads) {
            corner.tread.wear = wear;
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
    /// valves, the head gasket, the crank's bearings, the turbo), each tire's tread on the
    /// tire at its corner, each shaft's on that shaft (`items::shafts`).
    pub fn put_on(&self, catalogue: &Catalogue, car: &mut Item) {
        let damage = &self.damage;
        each_mut(car, &mut |item| {
            let Some(wear) = item.def(catalogue).wear else {
                return;
            };
            let per = |of: fn(&crate::physics::engine::damage::CylinderWear) -> f32| {
                damage.cylinders.iter().map(of).collect()
            };
            let values: Vec<f32> = match wear {
                Wear::Pistons => per(|c| c.piston),
                Wear::Rods => per(|c| c.rod),
                Wear::Valves => per(|c| c.valves),
                Wear::HeadGasket => vec![damage.head_gasket],
                Wear::Bearings => vec![damage.bearings],
                Wear::Turbo => vec![damage.turbo],
                Wear::Clutch => vec![self.clutch],
                Wear::Gears => self.gears.to_vec(),
                // By the corner or the shaft's place (below).
                Wear::Tread | Wear::Pads | Wear::Shaft => return,
            };
            item.wear = trimmed(values);
        });
        for (corner, tire) in tires_mut(catalogue, car).into_iter().enumerate() {
            if let Some(tread) = self.treads.get(corner) {
                tire.wear = trimmed(tread.to_vec());
            }
        }
        for (corner, brake) in brakes_mut(catalogue, car).into_iter().enumerate() {
            if let Some(&wear) = self.pads.get(corner) {
                brake.wear = trimmed(vec![wear]);
            }
        }
        for (shaft, wear) in self.shafts.iter().enumerate() {
            if let Some(item) = shaft_mut(catalogue, car, shaft) {
                item.wear = trimmed(vec![*wear]);
            }
        }
    }

    /// The condition of a car whose parts carry `car`'s wear (see `put_on`), with `fuel`
    /// litres of `octane` in the tank.
    pub fn of_parts(catalogue: &Catalogue, car: &Item, fuel: f32, octane: f32) -> Self {
        let mut damage = Damage::default();
        let (mut clutch, mut gears) = (0.0, [0.0; MAX_GEARS]);
        for item in car.all() {
            let Some(wear) = item.def(catalogue).wear else {
                continue;
            };
            let at = |i: usize| item.wear.get(i).copied().unwrap_or(0.0);
            for (i, cylinder) in damage.cylinders.iter_mut().enumerate() {
                match wear {
                    Wear::Pistons => cylinder.piston = at(i),
                    Wear::Rods => cylinder.rod = at(i),
                    Wear::Valves => cylinder.valves = at(i),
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
                _ => {}
            }
        }
        let mut treads = [[0.0; RIBS]; 4];
        let mut car = car.clone();
        for (corner, tire) in tires_mut(catalogue, &mut car).into_iter().enumerate() {
            if let Some(tread) = treads.get_mut(corner) {
                for (rib, wear) in tread.iter_mut().enumerate() {
                    *wear = tire.wear.get(rib).copied().unwrap_or(0.0);
                }
            }
        }
        let mut pads = [0.0; 4];
        for (corner, brake) in brakes_mut(catalogue, &mut car).into_iter().enumerate() {
            if let Some(wear) = pads.get_mut(corner) {
                *wear = brake.wear.first().copied().unwrap_or(0.0);
            }
        }
        let shafts = crate::items::shafts(catalogue, &car).map(|shaft| {
            shaft
                .and_then(|item| item.wear.first().copied())
                .unwrap_or(0.0)
        });
        Self {
            fuel,
            octane,
            treads,
            damage,
            pads,
            clutch,
            gears,
            shafts,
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

/// The brakes at a car's corners, in the order of its brake slots.
fn brakes_mut<'a>(catalogue: &Catalogue, car: &'a mut Item) -> Vec<&'a mut Item> {
    let slots = &catalogue.defs[car.def].slots;
    (slots.iter().zip(&mut car.slots))
        .filter(|(slot, _)| slot.kind == Kind::Brake)
        .filter_map(|(_, brake)| brake.as_mut())
        .collect()
}

/// `f` on every item of the tree.
fn each_mut(item: &mut Item, f: &mut impl FnMut(&mut Item)) {
    f(item);
    for child in item.slots.iter_mut().flatten() {
        each_mut(child, f);
    }
}

/// The tires on a car's wheels, in the order of its wheel slots (its corners).
fn tires_mut<'a>(catalogue: &Catalogue, car: &'a mut Item) -> Vec<&'a mut Item> {
    let slots = &catalogue.defs[car.def].slots;
    let mut tires = Vec::new();
    for (slot, wheel) in slots.iter().zip(&mut car.slots) {
        if slot.kind != Kind::Wheel {
            continue;
        }
        let Some(wheel) = wheel else {
            continue;
        };
        let inner = &catalogue.defs[wheel.def].slots;
        let tire = (inner.iter().zip(&mut wheel.slots))
            .find(|(slot, _)| slot.kind == Kind::Tire)
            .and_then(|(_, tire)| tire.as_mut());
        if let Some(tire) = tire {
            tires.push(tire);
        }
    }
    tires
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
    text += &format!("fuel {} {}\n", condition.fuel, condition.octane);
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
    /// None for a part gone from the catalogue (V1's engine container): its knobs, by
    /// name, pass on to what was fitted to it.
    item: Option<Item>,
    knobs: Vec<(String, f32)>,
    /// Parts below it with no slot for them where they were (a slot gone, a holder gone, a
    /// tree saved in an older shape): put into the first free slot under it that takes
    /// them, else further up.
    orphans: Vec<Item>,
}

/// Trees of parts as they're read, a line at a time.
#[derive(Default)]
struct Parts {
    stack: Vec<Read>,
    /// The trees read whole.
    roots: Vec<Item>,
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
        let id = (RENAMED.iter())
            .find(|(old, _)| old == id)
            .map_or(*id, |(_, new)| new);
        let knobs: Vec<(String, &str)> = (knobs.iter())
            .filter_map(|knob| knob.split_once('='))
            .map(|(name, value)| (name.to_string(), value))
            .collect();
        let mut read = Read {
            depth,
            slot: slot.to_string(),
            item: None,
            knobs: Vec::new(),
            orphans: Vec::new(),
        };
        let Some(def) = catalogue.defs.iter().position(|def| def.id == id) else {
            // V1's engine container is gone: what was on it finds its place.
            if id != "engine" {
                bevy::log::warn!("A saved part {id} isn't in the catalogue any more");
            }
            read.knobs = (knobs.iter())
                .filter_map(|(name, value)| Some((name.clone(), value.parse().ok()?)))
                .collect();
            self.stack.push(read);
            return Ok(());
        };
        let made = &catalogue.defs[def];
        let mut item = Item::new(catalogue, def, 0);
        item.paint = made.painted.then(|| {
            (catalogue.paints.iter().position(|p| p.name == *paint))
                .unwrap_or_else(|| catalogue.chassis.first().map_or(0, |c| c.paint))
        });
        item.variant = variant_of(made, variant).unwrap_or(0);
        for (name, value) in &knobs {
            if name == WEAR && made.knobs.iter().all(|k| k.name != WEAR) {
                let values = value.split(',').map(|w| w.parse().unwrap_or(0.0)).collect();
                item.wear = if made.wear.is_some() {
                    trimmed(values)
                } else {
                    Vec::new()
                };
                continue;
            }
            set_knob(catalogue, &mut item, name, value);
        }
        read.item = Some(item);
        self.stack.push(read);
        Ok(())
    }

    /// Puts every part on the stack at `depth` or deeper into its parent's slot (by the
    /// slot's name: the first free one called so that takes it, else any free one that
    /// takes it), its orphans first into its own tree, a tree's root among the roots. A
    /// part without a slot for it, or whose parent is gone, is its parent's orphan.
    fn settle(&mut self, catalogue: &Catalogue, depth: usize) {
        while self.stack.last().is_some_and(|read| read.depth >= depth) {
            let read = self.stack.pop().expect("a part");
            let (item, mut orphans) = match read.item {
                Some(mut item) => {
                    let left = adopt(catalogue, &mut item, read.orphans);
                    (Some(item), left)
                }
                None => (None, read.orphans),
            };
            let Some(parent) = self.stack.last_mut() else {
                match item {
                    Some(item) => {
                        for orphan in orphans {
                            bevy::log::warn!(
                                "A saved part {} has no slot any more",
                                catalogue.defs[orphan.def].id
                            );
                        }
                        self.roots.push(item);
                    }
                    // A loose part gone (version 1's engine container): what was on it is
                    // loose, each on the first of the others that takes it.
                    None => {
                        let mut loose: Vec<Item> = Vec::new();
                        'orphans: for orphan in orphans {
                            let mut orphan = orphan;
                            for root in &mut loose {
                                match place(catalogue, root, orphan) {
                                    Ok(()) => continue 'orphans,
                                    Err(back) => orphan = back,
                                }
                            }
                            loose.push(orphan);
                        }
                        self.roots.extend(loose);
                    }
                }
                continue;
            };
            if let Some(mut item) = item {
                match &mut parent.item {
                    Some(holder) => {
                        let slots = &catalogue.defs[holder.def].slots;
                        let def = &catalogue.defs[item.def];
                        let named = slots.iter().any(|s| s.name == read.slot && s.takes(def));
                        let free = (slots.iter().zip(&holder.slots)).position(|(s, fitted)| {
                            fitted.is_none() && s.takes(def) && (!named || s.name == read.slot)
                        });
                        match free {
                            Some(place) => holder.slots[place] = Some(item),
                            None => orphans.insert(0, item),
                        }
                    }
                    // A gone holder's knobs pass on to what was fitted to it.
                    None => {
                        for (name, value) in &parent.knobs {
                            set_knob(catalogue, &mut item, name, &value.to_string());
                        }
                        orphans.insert(0, item);
                    }
                }
            }
            parent.orphans.extend(orphans);
        }
    }

    /// The trees read.
    fn finish(mut self, catalogue: &Catalogue) -> Vec<Item> {
        self.settle(catalogue, 0);
        self.roots
    }
}

/// `orphans` into the first free slots of `tree` that take them (depth first; again while
/// any finds a place, as one may go on another), else on a carrier made for them
/// (`carry`): those left.
fn adopt(catalogue: &Catalogue, tree: &mut Item, orphans: Vec<Item>) -> Vec<Item> {
    let mut orphans = orphans;
    loop {
        let before = orphans.len();
        let mut left = Vec::new();
        for orphan in orphans {
            if let Err(orphan) = place(catalogue, tree, orphan) {
                left.push(orphan);
            }
        }
        orphans = left;
        if orphans.len() == before {
            // None placed: one on a carrier, then the others again.
            let Some(at) = (0..orphans.len()).find(|&i| carry(catalogue, tree, &orphans[i])) else {
                return orphans;
            };
            orphans.remove(at);
        }
    }
}

/// What older trees lack that a part needs to hang on: a front subframe and engine mounts
/// (version 2 had the engine on the shell, and the gearbox and clutch beside it).
const CARRIERS: [Kind; 2] = [Kind::FrontSubframe, Kind::EngineMounts];

/// `orphan` into `tree` on new carriers (`CARRIERS`), the fewest that make a place for it
/// (engine mounts into an engine subframe's free slot before a front subframe with mounts
/// on it): whether it found one.
fn carry(catalogue: &Catalogue, tree: &mut Item, orphan: &Item) -> bool {
    let carriers: Vec<usize> = (catalogue.defs.iter().enumerate())
        .filter(|(_, def)| CARRIERS.contains(&def.kind))
        .map(|(d, _)| d)
        .collect();
    // Each carrier with a slot taking `item`, holding it.
    let wrap = |item: &Item| -> Vec<Item> {
        let made = item.def(catalogue);
        (carriers.iter())
            .filter_map(|&d| {
                let at = (catalogue.defs[d].slots.iter()).position(|slot| slot.takes(made))?;
                let mut carrier = Item::new(catalogue, d, 0);
                carrier.slots[at] = Some(item.clone());
                Some(carrier)
            })
            .collect()
    };
    let mut chains = wrap(orphan);
    for _ in 0..CARRIERS.len() {
        for chain in &chains {
            if place(catalogue, tree, chain.clone()).is_ok() {
                return true;
            }
        }
        chains = chains.iter().flat_map(&wrap).collect();
    }
    false
}

/// Every empty slot of `item`'s tree that must be filled with a carrier (`CARRIERS`: a
/// front subframe, on a car whose engine sits in an engine subframe) filled with the
/// first that goes in.
fn fill_carriers(catalogue: &Catalogue, item: &mut Item) {
    let slots = catalogue.defs[item.def].slots.clone();
    for (slot, place) in slots.iter().zip(&mut item.slots) {
        match place {
            Some(child) => fill_carriers(catalogue, child),
            None if slot.required && CARRIERS.contains(&slot.kind) => {
                *place = (catalogue.defs.iter())
                    .position(|def| slot.takes(def))
                    .map(|d| Item::new(catalogue, d, 0));
            }
            None => {}
        }
    }
}

/// `item` into the first free slot of `tree` that takes it (depth first), or back.
fn place(catalogue: &Catalogue, tree: &mut Item, item: Item) -> Result<(), Item> {
    let def = &catalogue.defs[item.def];
    let slots = &catalogue.defs[tree.def].slots;
    if let Some(at) = (slots.iter().zip(&tree.slots))
        .position(|(slot, fitted)| fitted.is_none() && slot.takes(def))
    {
        tree.slots[at] = Some(item);
        return Ok(());
    }
    let mut item = item;
    for child in tree.slots.iter_mut().flatten() {
        match place(catalogue, child, item) {
            Ok(()) => return Ok(()),
            Err(back) => item = back,
        }
    }
    Err(item)
}

/// `item`'s knob called `name` set to `value`, if it has one.
fn set_knob(catalogue: &Catalogue, item: &mut Item, name: &str, value: &str) {
    let knobs = &catalogue.defs[item.def].knobs;
    let place = knobs.iter().position(|k| k.name == name);
    if let (Some(place), Ok(value)) = (place, value.parse::<f32>()) {
        item.knobs[place] = value;
    }
}

/// Every engine part slot and steering knuckle slot of `item`'s tree that must be filled
/// and isn't (one added since the car was saved) filled: an engine part slot inside a
/// long block with that engine version's factory part (its own injectors), one elsewhere
/// with its first part (the stock one), a knuckle slot with the standard knuckle.
fn fill_new_slots(catalogue: &Catalogue, item: &mut Item) {
    fill_slots_in(catalogue, item, None);
}

/// `fill_new_slots` in `item`, inside a long block of the engine version `engine`
/// (family, version) if it's in one.
fn fill_slots_in(catalogue: &Catalogue, item: &mut Item, engine: Option<(usize, usize)>) {
    let engine = match catalogue.defs[item.def].does {
        Does::Block { family, version } => Some((family, version)),
        _ => engine,
    };
    let slots = catalogue.defs[item.def].slots.clone();
    for (slot, place) in slots.iter().zip(&mut item.slots) {
        let first = match (place.as_mut(), slot.kind) {
            (Some(child), _) => {
                fill_slots_in(catalogue, child, engine);
                continue;
            }
            (None, Kind::EnginePart(s)) if slot.required => {
                let factory = engine.and_then(|(family, version)| {
                    let preset = &catalogue
                        .families
                        .get(family)?
                        .versions
                        .get(version)?
                        .preset;
                    preset.chosen.get(s).copied()
                });
                let does = Does::EnginePart {
                    slot: s,
                    part: factory.unwrap_or(0),
                };
                catalogue.defs.iter().position(|def| def.does == does)
            }
            (None, Kind::Knuckle) if slot.required => {
                (catalogue.defs.iter()).position(|def| slot.takes(def))
            }
            _ => None,
        };
        if let Some(def) = first {
            *place = Some(Item::new(catalogue, def, 0));
        }
    }
}

/// What a size is saved as: rims' and tires' labels (their lists may grow), else its place.
fn variant_text(def: &crate::items::PartDef, variant: usize) -> String {
    match def.does {
        Does::Rim => Rim::all().nth(variant).map(|rim| rim.label()),
        Does::Tire(_) => TireSize::all().nth(variant).map(|size| size.label()),
        _ => None,
    }
    .unwrap_or_else(|| variant.to_string())
}

fn variant_of(def: &crate::items::PartDef, text: &str) -> Option<usize> {
    match def.does {
        Does::Rim => Rim::all().position(|rim| rim.label() == text),
        Does::Tire(_) => TireSize::all().position(|size| size.label() == text),
        _ => text.parse().ok(),
    }
}

fn write_item(catalogue: &Catalogue, item: &Item, depth: usize, slot: &str, text: &mut String) {
    let def = item.def(catalogue);
    let paint = item
        .paint
        .and_then(|paint| catalogue.paints.get(paint))
        .map_or("-", |paint| paint.name.as_str());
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
    *text += "\n";
    for (slot, fitted) in def.slots.iter().zip(&item.slots) {
        if let Some(fitted) = fitted {
            write_item(catalogue, fitted, depth + 1, &slot.name, text);
        }
    }
}

/// Reads a car written by `write`, as `catalogue` has its parts now: what it's built of
/// (checked as a car from a player's game is) and its condition.
pub fn read(catalogue: &Shared, text: &str) -> Result<(CarSpec, Condition), String> {
    let (car_text, tune) = match text.split_once(&format!("\n{TUNE}\n")) {
        Some((car, tune)) => (car, tune),
        None => (text, ""),
    };
    let mut fuel = None;
    // The car's parts, then (from the `cargo` line on) what it carries.
    let mut car_parts = Parts::default();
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
        match (key, numbers.as_slice()) {
            ("version", [v]) if *v as u32 > VERSION => {
                return Err(format!("a car saved in another format (version {v})"));
            }
            ("fuel", [litres, octane]) => fuel = Some((*litres, *octane)),
            _ => {}
        }
    }
    let mut car = car_parts
        .finish(catalogue)
        .into_iter()
        .next()
        .ok_or("no chassis")?;
    fill_new_slots(catalogue, &mut car);
    fill_carriers(catalogue, &mut car);
    let loose = |item: &Item| {
        item.def(catalogue).kind != crate::items::Kind::Chassis && item.fine(catalogue)
    };
    let cargo = cargo_parts.map_or_else(Vec::new, |parts| parts.finish(catalogue));
    let cargo: Vec<Item> = cargo.into_iter().filter(loose).collect();
    let cargo = crate::cargo::fitting(catalogue, &car, cargo);
    let (build, parts) = car
        .resolve(catalogue)
        .map_err(|e| format!("not a car: {}", e.0))?;
    let mut ecu = Ecu::blank(&parts.hardware(), parts.ecu_model());
    ecu.read_text(tune);
    ecu.model = parts.ecu_model();
    // A locked ECU runs its own maps.
    if let (true, Some(tune)) = (ecu.model.locked, &parts.ecu_def().tune) {
        ecu = tune.clone();
    }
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
    let octane = crate::physics::fuel::PUMP_OCTANE;
    let (litres, octane) = fuel.unwrap_or((spec.build.chassis().tank.litres, octane));
    let finite = |x: f32| x.is_finite().then_some(x);
    let litres = finite(litres).unwrap_or(0.0).max(0.0);
    let octane = finite(octane)
        .unwrap_or(crate::physics::fuel::PUMP_OCTANE)
        .clamp(80.0, 110.0);
    // The wear is on the parts.
    let condition = Condition::of_parts(catalogue, &spec.car, litres, octane);
    Ok((spec, condition))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::terrain::Terrain;

    fn car(chassis: usize, option: usize) -> (CarSpec, Car) {
        let setup = CarSetup::factory(chassis, option);
        let spec = CarSpec::of(&setup);
        let car = Car::spawn_at(0, setup, &Terrain::flat(), 0.0, 0.0, 0.0);
        (spec, car)
    }

    /// Every stock car, worn, comes back as it was.
    #[test]
    fn a_saved_car_reads_back_as_it_was() {
        let catalogue = crate::catalogue::builtin();
        for (chassis, made) in catalogue.chassis.iter().enumerate() {
            for (option, programmable) in
                (0..made.engines.len()).flat_map(|o| [(o, false), (o, true)])
            {
                let (mut spec, mut car) = car(chassis, option);
                // A programmable ECU with a tune of its own (a locked one runs its own maps),
                // a painted bonnet, some wear and fuel burnt.
                if programmable {
                    let cylinders = spec.parts.hardware().cylinders;
                    spec.parts.ecu = (catalogue.ecus.iter())
                        .position(|e| !e.model.locked && e.model.cylinders >= cylinders)
                        .unwrap();
                    spec.ecu.model = spec.parts.ecu_model();
                    spec.car = crate::items::assemble(
                        &catalogue,
                        Some(&spec.car),
                        &spec.build,
                        &spec.parts,
                    )
                    .unwrap();
                    spec.ecu.rev_limit -= 123.5;
                    spec.ecu.spark.set_cell(&[3, 4], 17.25);
                }
                // And a silencer in the trunk.
                let silencer = (catalogue.defs.iter())
                    .position(|def| def.id == "silencer.sport")
                    .unwrap();
                spec.cargo = vec![Item::new(&catalogue, silencer, 0)];
                car.fuel = Fuel::with(17.3, 97.5);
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
        let mut car = Car::spawn_at(0, setup, &Terrain::flat(), 0.0, 0.0, 0.0);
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
        car.corners[3].tread.wear = [0.1, 0.2, 0.3, 0.2, 0.15];
        let condition = Condition::of(&car);
        let mut tree = spec.car.clone();
        condition.put_on(&catalogue, &mut tree);
        let worn = |id: &str| {
            (tree.all().into_iter())
                .find(|item| item.def(&catalogue).id == id)
                .map(|item| item.wear.clone())
                .unwrap()
        };
        assert_eq!(worn("pistons.stock"), [0.0, 0.4]);
        assert_eq!(worn("connecting-rods.stock"), [0.0, 0.0, 0.3]);
        assert_eq!(worn("b16.head"), [0.2]);
        assert_eq!(worn("crankshaft.stock"), [0.1]);
        assert!(worn("head-gasket.stock").is_empty());
        let back = Condition::of_parts(&catalogue, &tree, condition.fuel, condition.octane);
        assert_eq!(back, condition);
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
        // An engine gone is no car.
        let engine = text.lines().find(|l| l.contains("\tEngine\t")).unwrap();
        let id = engine.split('\t').nth(3).unwrap();
        let broken = text.replace(engine, &engine.replace(id, "engine.gone"));
        assert!(read_err(&catalogue, &broken));
    }

    #[test]
    fn loose_parts_read_back() {
        let catalogue = crate::catalogue::builtin();
        let car = &catalogue.trims[1].car;
        let wheel = car
            .fitted(&catalogue, crate::items::Kind::Wheel)
            .next()
            .unwrap();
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

    fn read_err(catalogue: &Shared, text: &str) -> bool {
        read(catalogue, text).is_err()
    }
}
