//! Changing a car at shops, as the server does it: a player's game asks for `Work`s (fit
//! a part into a slot, take one off, set a part's knob, paint a part, load a tune, make or
//! take apart a wheel), the server checks each against the rules (which shop does what,
//! what the shop sells, what fits) and does them all or none (`Bench`), and tells the
//! player the car it has now. The games use the same rules to show what can be done.
//!
//! - Which shop does what is its kind's file's (`shops::PartsShop`): it fits the parts of its
//!   trades, new from its stock or brought. In the repo's catalogue car workshops fit any but an
//!   engine's insides (the engine shop's) and a wheel's rim and tire (the tire shop's).
//! - A shop may only sell (user's decision for the tuning shops): a part bought (`Work::Buy`) goes into the
//!   trunk, is held at the shop, or is shipped to a shop that keeps parts, and a car
//!   workshop fits it.
//! - Anything comes off but a welded part: a car lacking a part it needs doesn't run or
//!   drive (`items::engine_lacks`, `items::driveline`); only what can't exist is refused
//!   (`finish`).
//! - Besides, a shop does the jobs its file gives it (`shops::Job`): rebores (a block bored over
//!   runs only on pistons of its size), engines built (what's on an old part all moves over to a
//!   new one; also those brought in the trunk or held there, a path starting `IN_TRUNK` or
//!   `HELD`), loose wheels made of a rim and a tire, and taken apart.
//! - Alignment shops set the uprights', dampers' and tires' knobs (brakes, camber and toe,
//!   pressure), dynos the engine's (cam timing, boost) and the ECU's tune, paint shops
//!   paint any painted part.
//! - A new part is one the shop sells (its list in the shops file), made for the car's
//!   chassis (and an engine's part for the engine's family: exhaust manifolds); parts
//!   brought come from the trunk or what the shop holds for the player.
//! - Turbos go on an exhaust manifold's mounts: on every mount the same turbo, or none
//!   (`mounts` are the paths to fill at once); a turbo and a supercharger exclude each
//!   other (`items::engine_misfit`). Another manifold takes the turbos over only onto as
//!   many mounts; else they stay on the old one.
//! - The gearbox drives only bolted to the engine (`items::drivetrain_misfit`,
//!   `Catalogue::bolts`): of the same bellhousing pattern.
//! - A new part in the place of one with parts on it takes over what goes into its empty
//!   slots (`take_over`); where both have something in a slot, the player picks which
//!   stays (`Work::Fit`'s `keep`, offered by `choices`). A gearbox that comes on a new
//!   part (a whole engine's transverse one) stays out where the car keeps a gearbox of
//!   its own elsewhere or the engine lies along the car (`stays_out`).
//! - What comes off goes into the trunk while there's room, else the shop holds it (up to
//!   `SHOP_HOLD`), else it's thrown away. A part standing for nothing (no turbo) is never
//!   kept.

use crate::catalogue::{Catalogue, Shared};
use crate::items::{Craft, Does, Item, Kind, PartDef, SlotDef};
use crate::net::wire::{Reader, Wire, tagged};
use crate::owned::{SHOP_HOLD, name};
use crate::physics::engine::ecu::Ecu;
use crate::physics::tubes::Shape;
use crate::shops::{Job, Prices, Shop, ShopKind, Trades};
use crate::spec::CarSpec;
use crate::wheels::Wheel;

/// Where a slot is: the places of the slots from the car down (the car itself: none), or
/// from a loose part: `[IN_TRUNK, i, …]` from the trunk's part `i`, `[HELD, i, …]` from the
/// part `i` the shop holds for the player.
pub type Path = Vec<u8>;

/// A path's first place for a loose part in the trunk, and one held at the shop.
pub const IN_TRUNK: u8 = 0xfe;
pub const HELD: u8 = 0xff;

/// The longest path (a loose part's two places, then the slots down).
const LONGEST_PATH: usize = 12;

/// The most works in one request, and slots in one fit.
const MOST_WORKS: usize = 64;
const MOST_SLOTS: usize = 8;

/// Where a part comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Supply {
    /// New from the shop: a part (`Catalogue::defs`) in a size (`variant`), painted
    /// `paint` if it's painted.
    Part {
        def: u16,
        variant: u16,
        paint: u16,
    },
    /// New from the shop, put together (`Catalogue::assemblies`).
    Assembly(u16),
    /// Brought: in the trunk, or held for the player at this shop.
    Trunk(u16),
    Held(u16),
    /// A wheel made of a rim and a tire (at a tire shop).
    Wheel(Box<Supply>, Box<Supply>),
    /// Made here to `shape` (a definition that's only made: `PartDef::made`), of tube.
    Made {
        def: u16,
        shape: Box<Shape>,
    },
}

impl Supply {
    /// Whether it's new from the shop (a wheel if its rim and tire are), so there's one
    /// for every place asked for.
    pub fn is_new(&self) -> bool {
        match self {
            Supply::Part { .. } | Supply::Assembly(_) | Supply::Made { .. } => true,
            Supply::Trunk(_) | Supply::Held(_) => false,
            Supply::Wheel(rim, tire) => rim.is_new() && tire.is_new(),
        }
    }
}

/// Where a part bought goes (`Work::Buy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dest {
    /// Into the trunk (refused where it doesn't fit).
    Trunk,
    /// Held at this shop for the player (up to `SHOP_HOLD`).
    Here,
    /// Shipped (free) to another shop that keeps parts, by its place in the server's list
    /// (the garage park too), held there: the server checks it (`stash::try_work`), as
    /// `Stash::Ship` (`SHOP_HOLD`, `ShopKind::room_for`, `GARAGE_PARTS`).
    Ship(u16),
}

/// What a player asks done to their car.
#[derive(Clone, Debug, PartialEq)]
pub enum Work {
    /// A part into each of `slots` (several only of new parts, one each). `keep`: places
    /// of the new part's slots where both it and the part it takes the place of have
    /// something and the old part's stays, moving onto the new one; what the new part
    /// brought there comes off (the car's gearbox kept on a new engine, `take_over`).
    Fit {
        slots: Vec<Path>,
        supply: Supply,
        keep: Vec<u8>,
    },
    /// The part in `slot` off (an optional one, or one with a part standing for nothing).
    Remove { slot: Path },
    /// Knob `knob` of the part at `at` set to `value`.
    Knob { at: Path, knob: u8, value: f32 },
    /// The part at `at` painted.
    Paint { at: Path, paint: u16 },
    /// The ECU's tune.
    Tune(Box<Ecu>),
    /// A loose wheel made of a rim and a tire (`Supply::Wheel`), into the trunk.
    MakeWheel(Supply),
    /// A loose wheel in the trunk taken apart into its rim and tire.
    Split { item: u16 },
    /// The block at `at` bored over to oversize `size` (`items::OVERSIZES`): it needs
    /// pistons of that size then (fitted in the same request).
    Rebore { at: Path, size: u8 },
    /// A new part (`Supply::Part` or `Assembly`, one the shop sells) bought, not fitted:
    /// into the trunk, held here, or shipped (see `Dest`). Tuning shops only sell so.
    Buy { supply: Supply, to: Dest },
    /// The charge pipe at `at`, which came off its joints, put back on them.
    PutBack { at: Path },
}

/// The kind of slot at `path` in `car` (or a loose part), and the kind of what holds it
/// (none: it's a car's own).
pub fn slot_kinds(catalogue: &Catalogue, car: &Item, path: &[u8]) -> Option<(Kind, Option<Kind>)> {
    let (&last, rest) = path.split_last()?;
    let mut holder = car;
    for &place in rest {
        holder = holder.slots.get(usize::from(place))?.as_ref()?;
    }
    let slot = holder.def(catalogue).slots.get(usize::from(last))?;
    let holder_kind = Some(holder.def(catalogue).kind).filter(|&kind| kind != Kind::Chassis);
    Some((slot.kind, holder_kind))
}

/// The tree `path` is in (the car, or a loose part in the trunk or held at the shop) and
/// the rest of the path, from that tree down.
pub fn root_of<'a, 'p>(
    car: &'a Item,
    cargo: &'a [Item],
    held: &'a [Item],
    path: &'p [u8],
) -> Option<(&'a Item, &'p [u8])> {
    match path {
        [IN_TRUNK, i, rest @ ..] => Some((cargo.get(usize::from(*i))?, rest)),
        [HELD, i, rest @ ..] => Some((held.get(usize::from(*i))?, rest)),
        _ => Some((car, path)),
    }
}

/// Whether `path` is in a loose part.
pub fn loose(path: &[u8]) -> bool {
    matches!(path.first(), Some(&IN_TRUNK | &HELD))
}

/// `slot_kinds` and `item_at` for a path that may be in a loose part.
pub fn slot_kinds_in(
    catalogue: &Catalogue,
    (car, cargo, held): (&Item, &[Item], &[Item]),
    path: &[u8],
) -> Option<(Kind, Option<Kind>)> {
    let (root, rest) = root_of(car, cargo, held, path)?;
    slot_kinds(catalogue, root, rest)
}

pub fn item_in<'a>(
    (car, cargo, held): (&'a Item, &'a [Item], &'a [Item]),
    path: &[u8],
) -> Option<&'a Item> {
    let (root, rest) = root_of(car, cargo, held, path)?;
    item_at(root, rest)
}

pub use crate::items::bores_mismatch;

/// A bore size, for people: "stock bore", "bore +0.50 mm".
pub fn bore_name(size: usize) -> String {
    match crate::items::OVERSIZES.get(size) {
        Some(&mm) if mm > 0.0 => format!("bore +{mm:.2} mm"),
        _ => "stock bore".into(),
    }
}

/// The part at `path` (the car itself at none).
pub fn item_at<'a>(car: &'a Item, path: &[u8]) -> Option<&'a Item> {
    let mut item = car;
    for &place in path {
        item = item.slots.get(usize::from(place))?.as_ref()?;
    }
    Some(item)
}

fn slot_mut<'a>(car: &'a mut Item, path: &[u8]) -> Option<&'a mut Option<Item>> {
    let (&last, rest) = path.split_last()?;
    let mut holder = car;
    for &place in rest {
        holder = holder.slots.get_mut(usize::from(place))?.as_mut()?;
    }
    holder.slots.get_mut(usize::from(last))
}

pub fn item_mut<'a>(car: &'a mut Item, path: &[u8]) -> Option<&'a mut Item> {
    let mut item = car;
    for &place in path {
        item = item.slots.get_mut(usize::from(place))?.as_mut()?;
    }
    Some(item)
}

/// Whether a shop of `kind` fits parts into `slot`: its trade (`SlotDef::craft`). One that only
/// sells fits nothing (`lists_into`).
pub fn fits_into(kind: &ShopKind, slot: &SlotDef) -> bool {
    lists_into(kind, slot) && !kind.only_sells()
}

/// Whether a shop of `kind` lists what it sells for `slot` (its parts list and fitting
/// dialog): where it fits parts, or sells them for another shop to fit.
pub fn lists_into(kind: &ShopKind, slot: &SlotDef) -> bool {
    (kind.parts()).is_some_and(|shop| shop.trades.all().contains(&slot.craft))
}

/// Whether what's in `slot` moves onto a new part as a shop of `kind` fits that: its own trade, or
/// all there is where it builds engines.
fn moves(kind: &ShopKind, slot: &SlotDef) -> bool {
    fits_into(kind, slot) || kind.does(Job::Engines)
}

/// The slot at `path` in `car` (or a loose part).
pub fn slot_at<'a>(catalogue: &'a Catalogue, car: &Item, path: &[u8]) -> Option<&'a SlotDef> {
    let (&last, rest) = path.split_last()?;
    let holder = item_at(car, rest)?;
    holder.def(catalogue).slots.get(usize::from(last))
}

/// `slot_at` for a path that may be in a loose part.
pub fn slot_in<'a>(
    catalogue: &'a Catalogue,
    (car, cargo, held): (&Item, &[Item], &[Item]),
    path: &[u8],
) -> Option<&'a SlotDef> {
    let (root, rest) = root_of(car, cargo, held, path)?;
    slot_at(catalogue, root, rest)
}
/// Knob `n` of the part at `path` in `car` (itself: an empty one) set to `value`, if it's there.
pub fn set_knob_at(car: &mut Item, path: &[u8], n: u8, value: f32) {
    if let Some(knob) = item_mut(car, path).and_then(|part| part.knobs.get_mut(usize::from(n))) {
        *knob = value;
    }
}

/// Which kind of shop sets the knobs of a part of `kind`.
pub fn knobs_at(kind: Kind, shop: &ShopKind) -> bool {
    match kind {
        Kind::Knuckle
        | Kind::Damper
        | Kind::Tire
        | Kind::Body(crate::items::Panel::RearSpoiler)
        | Kind::TopMounts
        | Kind::BrakeValve => *shop == ShopKind::Alignment,
        // The engine's cam gears and boost, a carburettor's jets and advance.
        Kind::LongBlock | Kind::Ecu => *shop == ShopKind::Dyno,
        _ => false,
    }
}

/// The chassis' name the car is (for what parts are made for).
fn chassis_name<'a>(catalogue: &'a Catalogue, car: &Item) -> &'a str {
    match car.def(catalogue).does {
        Does::Chassis(c) => &catalogue.chassis[c].name,
        _ => "",
    }
}

/// The engine family and version of the engine on the way down `path` (in the car or a
/// loose part), if there's one.
pub fn engine_on(
    catalogue: &Catalogue,
    tree: (&Item, &[Item], &[Item]),
    path: &[u8],
) -> Option<(usize, usize)> {
    let (root, rest) = root_of(tree.0, tree.1, tree.2, path)?;
    (0..=rest.len())
        .filter_map(|n| item_at(root, &rest[..n]))
        .find_map(|item| match item.def(catalogue).does {
            Does::Block { family, version } => Some((family, version)),
            _ => None,
        })
}

/// The slots below `item` (at `path`) that a shop of `shop` kind works on: its own, and
/// those on what's fitted to slots it doesn't work on (an intake manifold on the head, at a
/// workshop), with their paths and what's in them.
pub fn worked_on<'a>(
    catalogue: &'a Catalogue,
    shop: &ShopKind,
    item: &'a Item,
    path: &[u8],
) -> Vec<(Path, &'a SlotDef, Option<&'a Item>)> {
    let mut out = Vec::new();
    for (i, (slot, fitted)) in item
        .def(catalogue)
        .slots
        .iter()
        .zip(&item.slots)
        .enumerate()
    {
        let mut deeper = path.to_vec();
        deeper.push(i as u8);
        if fits_into(shop, slot) {
            out.push((deeper, slot, fitted.as_ref()));
        } else if let Some(fitted) = fitted {
            out.extend(worked_on(catalogue, shop, fitted, &deeper));
        }
    }
    out
}

/// The turbo mounts of the manifold holding the mount at `path`, if it's a mount: a shop
/// fits a turbo on all of them at once.
pub fn mounts(catalogue: &Catalogue, tree: (&Item, &[Item], &[Item]), path: &[u8]) -> Vec<Path> {
    let Some((Kind::Turbo, _)) = slot_kinds_in(catalogue, tree, path) else {
        return Vec::new();
    };
    let (holder_path, _) = path.split_at(path.len() - 1);
    let Some(manifold) = item_in(tree, holder_path) else {
        return Vec::new();
    };
    (manifold.def(catalogue).slots.iter().enumerate())
        .filter(|(_, slot)| slot.kind == Kind::Turbo)
        .map(|(i, _)| {
            let mut mount = holder_path.to_vec();
            mount.push(i as u8);
            mount
        })
        .collect()
}

/// What a shop sells that goes into `slot`: part definitions and assemblies, by their
/// places.
pub fn wares(catalogue: &Catalogue, shop: &Shop, slot: &SlotDef) -> Vec<Supply> {
    let parts = (catalogue.defs.iter().enumerate())
        .filter(|(_, def)| slot.takes(def) && !def.absent && !def.made() && shop.sells(&def.id))
        .map(|(def, _)| Supply::Part {
            def: def as u16,
            variant: 0,
            paint: 0,
        });
    let assemblies = (catalogue.assemblies.iter().enumerate())
        .filter(|(_, a)| slot.takes(a.item.def(catalogue)) && shop.sells(&a.id))
        .map(|(a, _)| Supply::Assembly(a as u16));
    parts.chain(assemblies).collect()
}

/// What a shop sells of `kind`, for any slot of it (tires, rims).
pub fn wares_of(catalogue: &Catalogue, shop: &Shop, kind: Kind) -> Vec<Supply> {
    let slot = SlotDef {
        name: String::new(),
        kind,
        required: false,
        mount: None,
        craft: Craft::Wheels,
        stock: None,
    };
    wares(catalogue, shop, &slot)
}

/// The paints a new part may have on `car`: the paint shops' and the car's own.
pub fn new_paints(catalogue: &Catalogue, car: &Item) -> Vec<usize> {
    let mut paints = catalogue.shop_paints();
    if let Some(own) = car.paint.filter(|p| !paints.contains(p)) {
        paints.insert(0, own);
    }
    paints
}

/// A wheel's rim and tire as the simulation knows them, if it has both.
pub fn wheel_of(catalogue: &Catalogue, wheel: &Item) -> Option<Wheel> {
    let rim = wheel.fitted(catalogue, Kind::Rim).next()?;
    let tire = wheel.fitted(catalogue, Kind::Tire).next()?;
    let (&Does::Rim(design), &Does::Tire(compound)) =
        (&rim.def(catalogue).does, &tire.def(catalogue).does)
    else {
        return None;
    };
    Some(Wheel {
        rim: rim.rim(catalogue)?,
        design,
        tire: tire.tire(catalogue)?,
        compound,
    })
}

/// What of `old`, coming off, goes into `part`'s empty slots in its place, as a shop of
/// `shop` kind does it: what's in slots that take it and that the shop works on (a
/// gearbox's final drive and differential); one that builds engines (`Job::Engines`) moves
/// everything, so only there does a bare block get the old one's head, insides and
/// bolt-ons. Turbos move to another manifold only all together, onto as many mounts;
/// else they stay on the old one. In the places of `part`'s slots in `keep` (see
/// `Work::Fit`) what `old` has there that the slot takes goes in instead of what `part`
/// brought, which is returned (it comes off); a place where that can't be is refused.
fn take_over(
    catalogue: &Catalogue,
    part: &mut Item,
    old: &mut Item,
    shop: &ShopKind,
    keep: &[u8],
) -> Result<Vec<Item>, String> {
    let slots = &catalogue.defs[part.def].slots;
    let old_slots = &catalogue.defs[old.def].slots;
    // The first part fitted to `old` that goes into `slot`, taken off it.
    let holder = &catalogue.defs[part.def];
    let take_from = |old: &mut Item, slot: &SlotDef| {
        (old_slots.iter().zip(&mut old.slots))
            .find(|(_, i)| (i.as_ref()).is_some_and(|i| goes_into(catalogue, holder, slot, i)))
            .and_then(|(_, i)| i.take())
    };
    let mut off = Vec::new();
    for &place in keep {
        let place = usize::from(place);
        let slot = (slots.get(place))
            .filter(|_| part.slots.get(place).is_some_and(Option::is_some))
            .ok_or("The new part brings nothing there to leave out")?;
        if !moves(shop, slot) {
            return Err(format!(
                "{} don't work on the {}",
                shop.plural(),
                slot.name.to_lowercase()
            ));
        }
        let kept = take_from(old, slot).ok_or_else(|| {
            format!(
                "There's nothing on the old part to keep as the {}",
                slot.name.to_lowercase()
            )
        })?;
        off.extend(part.slots[place].replace(kept));
    }
    let mounts = |slots: &[SlotDef], items: &[Option<Item>]| {
        (slots.iter().zip(items))
            .filter(|(slot, item)| slot.kind == Kind::Turbo && item.is_some())
            .count()
    };
    let all_mounts = slots.iter().filter(|s| s.kind == Kind::Turbo).count();
    let turbos_move = mounts(old_slots, &old.slots) == all_mounts;
    for (slot, item) in slots.iter().zip(&mut part.slots) {
        // (Whoever swaps a hub puts the wheel back on.)
        let works = moves(shop, slot) || slot.kind == Kind::Wheel;
        if item.is_some() || slot.kind == Kind::Turbo && !turbos_move || !works {
            continue;
        }
        *item = take_from(old, slot);
    }
    Ok(off)
}

/// What of the part just fitted at `path` in `car` (a car's tree) stays out, as a shop
/// fits it, taken out of the car: a gearbox that came on it (a whole engine's transverse
/// one) where the car has a gearbox of its own elsewhere (an inline one on the shell:
/// one gearbox to a car, and the car keeps its), or a transverse one where the engine
/// lies along the car (it would drive nothing there).
fn stays_out(catalogue: &Catalogue, car: &mut Item, path: &[u8]) -> Vec<Item> {
    let Some(part) = item_at(car, path).filter(|_| !loose(path)) else {
        return Vec::new();
    };
    if part.def(catalogue).kind == Kind::Gearbox {
        return Vec::new();
    }
    let Some(inner) = path_of(catalogue, part, Kind::Gearbox) else {
        return Vec::new();
    };
    let Some(Does::Gearbox(g)) = item_at(part, &inner).map(|g| &g.def(catalogue).does) else {
        return Vec::new();
    };
    let transverse = catalogue.gearboxes[*g].kind == crate::chassis::GearboxKind::Transverse;
    let along = lies_along(catalogue, car);
    let others = car.find_all(catalogue, Kind::Gearbox).len() > 1;
    if !others && !(transverse && along) {
        return Vec::new();
    }
    slot_mut(car, &[path, &inner].concat())
        .and_then(Option::take)
        .into_iter()
        .collect()
}

/// A whole engine just fitted in `car` (a car's tree) comes with a clutch: where that doesn't go on
/// the car's gearbox and the one of the engine coming out (`old`) does, that one stays (an
/// automatic keeps its converter).
fn keep_clutch(catalogue: &Catalogue, car: &mut Item, old: &mut Item) {
    if old.def(catalogue).kind != Kind::LongBlock
        || crate::items::clutch_misfit(catalogue, car).is_none()
    {
        return;
    }
    let (Some(from), Some(to)) = (
        path_of(catalogue, old, Kind::Clutch),
        path_of(catalogue, car, Kind::Clutch),
    ) else {
        return;
    };
    let goes = |car: &Item, clutch: &Item| {
        slot_at(catalogue, car, &to).is_some_and(|slot| slot.takes(clutch.def(catalogue)))
    };
    let Some(theirs) = slot_mut(old, &from).and_then(|place| place.take_if(|own| goes(car, own)))
    else {
        return;
    };
    let mut swapped = Some(theirs);
    let mut swap = |car: &mut Item| {
        if let Some(place) = slot_mut(car, &to) {
            std::mem::swap(place, &mut swapped);
        }
    };
    swap(car);
    if crate::items::clutch_misfit(catalogue, car).is_some() {
        swap(car);
    }
    if let Some(place) = slot_mut(old, &from) {
        *place = swapped;
    }
}

/// What `car` (a car's tree) needs besides to drive, of what `shop` sells: a clutch and shafts that
/// go on its gearbox where those there don't, and a clutch or a differential where there's none.
/// The works that fit them, and what they are, for people.
pub fn drive_set(catalogue: &Catalogue, shop: &Shop, car: &Item) -> (Vec<Work>, Vec<&'static str>) {
    let holder = crate::items::powertrain(catalogue, car);
    let (mut works, mut names) = (Vec::new(), Vec::new());
    let mut add = |at: Path, what, goes: &dyn Fn(&PartDef) -> bool| {
        let Some(slot) = slot_at(catalogue, car, &at) else {
            return;
        };
        let supply = (wares(catalogue, shop, slot).into_iter()).find(|ware| {
            matches!(*ware, Supply::Part { def, .. }
                if goes(&catalogue.defs[usize::from(def)]))
        });
        if let Some(supply) = supply {
            works.push(Work::Fit {
                slots: vec![at],
                supply,
                keep: Vec::new(),
            });
            names.push(what);
        }
    };
    let made =
        (holder.find(catalogue, Kind::Gearbox)).and_then(|item| match item.def(catalogue).does {
            Does::Gearbox(g) => Some(&catalogue.gearboxes[g]),
            _ => None,
        });
    // Its own differential where a new gearbox or axle drive came without.
    let mut slots = Vec::new();
    empty(
        catalogue,
        car,
        Kind::Differential,
        &mut Vec::new(),
        &mut slots,
    );
    for at in slots {
        let stock = slot_at(catalogue, car, &at).and_then(|slot| slot.stock.clone());
        add(at, "differential", &|def| Some(&def.id) == stock.as_ref());
    }
    let clutch = (path_of(catalogue, car, Kind::Clutch))
        .filter(|at| item_at(car, at).is_none())
        .is_some();
    let misfit = crate::items::clutch_misfit(catalogue, car).is_some();
    if let (Some(gearbox), true, Some(at)) = (
        made,
        clutch || misfit,
        path_of(catalogue, car, Kind::Clutch),
    ) && crate::items::drivetrain_misfit(catalogue, car).is_none()
    {
        add(at, gearbox.shifts.takes(), &|def| {
            matches!(def.does, Does::Clutch(k)
                if crate::items::clutch_misfits(gearbox, &catalogue.clutches[k]).is_none())
        });
    }
    let misfits = crate::items::shaft_misfits(catalogue, car);
    for (shaft, (why, at)) in (misfits.iter().zip(shaft_paths(catalogue, car))).enumerate() {
        if let (Some(_), Some(at)) = (why, at) {
            let what = [
                "pair of front drive shafts",
                "pair of rear drive shafts",
                "prop shaft",
            ];
            add(at, what[shaft], &|def| {
                crate::items::shaft_goes(catalogue, car, shaft, def)
            });
        }
    }
    (works, names)
}

/// The places of `kind` in `item`'s tree that need a part and have none, into `out`.
fn empty(catalogue: &Catalogue, item: &Item, kind: Kind, at: &mut Path, out: &mut Vec<Path>) {
    for (i, (slot, fitted)) in (item.def(catalogue).slots.iter().zip(&item.slots)).enumerate() {
        at.push(i as u8);
        match fitted {
            Some(fitted) => empty(catalogue, fitted, kind, at, out),
            None if slot.kind == kind && slot.required => out.push(at.clone()),
            None => {}
        }
        at.pop();
    }
}

/// The places in `car` for its front drive shafts, its rear ones and its prop shaft (`items::shafts`).
pub fn shaft_paths(catalogue: &Catalogue, car: &Item) -> [Option<Path>; 3] {
    let slots = &car.def(catalogue).slots;
    let own = |kind: Kind| {
        slots
            .iter()
            .position(|slot| slot.kind == kind)
            .map(|n| n as u8)
    };
    let rear = own(Kind::RearSubframe).and_then(|at| {
        let subframe = car.slots[usize::from(at)].as_ref()?.def(catalogue);
        let shafts = (subframe.slots.iter()).position(|slot| slot.kind == Kind::DriveShafts)?;
        Some(vec![at, shafts as u8])
    });
    [
        own(Kind::DriveShafts).map(|at| vec![at]),
        rear,
        own(Kind::PropShaft).map(|at| vec![at]),
    ]
}

/// Whether the engine lies along `car` (its bay's, the engine subframe's if it has one).
pub fn lies_along(catalogue: &Catalogue, car: &Item) -> bool {
    let orientation = match &crate::items::powertrain(catalogue, car).def(catalogue).does {
        Does::EngineSubframe(bay) => bay.orientation,
        Does::Chassis(c) => catalogue.chassis[*c].bay.orientation,
        _ => crate::chassis::Orientation::Transverse,
    };
    orientation == crate::chassis::Orientation::Longitudinal
}

/// Whether `def` would drive nothing anywhere in `car`: a transverse gearbox where the
/// engine lies along the car (a shop still fits one on purpose, but doesn't offer it).
pub fn drives_nothing(catalogue: &Catalogue, car: &Item, def: &PartDef) -> bool {
    matches!(def.does, Does::Gearbox(g)
        if catalogue.gearboxes[g].kind == crate::chassis::GearboxKind::Transverse)
        && lies_along(catalogue, car)
}

/// What of the part at `path` in `car` (a car's tree) moves over onto `part` fitted there
/// in its place as a shop of `shop` kind fits it (`take_over`, keeping the old one's in
/// `keep`), and what stays on the old one, coming off with it: the parts on it, not
/// those standing for nothing. None if nothing's there, or `keep` can't be.
pub fn moves_over(
    catalogue: &Catalogue,
    car: &Item,
    path: &[u8],
    part: &Item,
    shop: &ShopKind,
    keep: &[u8],
) -> Option<(Vec<Item>, Vec<Item>)> {
    let mut part = part.clone();
    let mut old = item_at(car, path)?.clone();
    let before = old.slots.clone();
    take_over(catalogue, &mut part, &mut old, shop, keep).ok()?;
    let real = |item: &&Item| !item.def(catalogue).absent;
    let moved = (before.iter().zip(&old.slots))
        .filter(|(was, now)| was.is_some() && now.is_none())
        .filter_map(|(was, _)| was.as_ref())
        .filter(real)
        .cloned()
        .collect();
    let left = old.slots.iter().flatten().filter(real).cloned().collect();
    Some((moved, left))
}

/// `car` (a car's tree) with `part` fitted at `path` in it as a shop of `shop` kind fits
/// it (what it takes over from the part coming off included, keeping the old one's in
/// `keep`, see `Work::Fit`; what stays out, `stays_out`, left out), for showing what that
/// would make; none if there's no such place, or nothing to keep where asked.
pub fn with_fitted(
    catalogue: &Catalogue,
    car: &Item,
    path: &[u8],
    mut part: Item,
    shop: &ShopKind,
    keep: &[u8],
) -> Option<Item> {
    let mut car = car.clone();
    let place = slot_mut(&mut car, path)?;
    let mut old = place.take();
    match &mut old {
        Some(old) => {
            take_over(catalogue, &mut part, old, shop, keep).ok()?;
        }
        None if !keep.is_empty() => return None,
        None => {}
    }
    *place = Some(part);
    if let Some(old) = &mut old {
        keep_clutch(catalogue, &mut car, old);
    }
    stays_out(catalogue, &mut car, path);
    Some(car)
}

/// The places of `part`'s slots (`part` new, to go in at `path` in `car`, a car's tree)
/// where both `part` and the part it takes the place of have something the slot takes,
/// so either can stay (`Work::Fit`'s `keep`), as a shop of `shop` kind works: each with
/// whether the old one's stays by default (a gearbox that bolts to the new engine: the
/// car keeps its own, an AWD one with its transfer).
pub fn choices(
    catalogue: &Catalogue,
    car: &Item,
    path: &[u8],
    part: &Item,
    shop: &ShopKind,
) -> Vec<(u8, bool)> {
    let Some(old) = item_at(car, path).filter(|_| !loose(path)) else {
        return Vec::new();
    };
    let slots = &part.def(catalogue).slots;
    (slots.iter().zip(&part.slots).enumerate())
        .filter(|(_, (slot, item))| {
            item.is_some()
                && moves(shop, slot)
                && old
                    .slots
                    .iter()
                    .flatten()
                    .any(|o| slot.takes(o.def(catalogue)))
        })
        .map(|(place, (slot, _))| {
            let place = place as u8;
            let kept = slot.kind == Kind::Gearbox
                && with_fitted(catalogue, car, path, part.clone(), shop, &[place]).is_some_and(
                    |after| crate::items::drivetrain_misfit(catalogue, &after).is_none(),
                );
            (place, kept)
        })
        .collect()
}

/// Whether `item` goes into `slot` of `holder`: as the slot takes it (`SlotDef::takes`), and a
/// wheel on a hub if its rim bolts to it.
pub fn goes_into(catalogue: &Catalogue, holder: &PartDef, slot: &SlotDef, item: &Item) -> bool {
    let bolts = match holder.does {
        Does::Hub(hub) => item
            .fitted(catalogue, Kind::Rim)
            .find_map(|rim| rim.rim(catalogue)?.misbolt(hub.bolts, hub.bore))
            .is_none(),
        _ => true,
    };
    bolts && slot.takes(item.def(catalogue))
}

/// The hub the wheel's slot at `path` (or a slot of the wheel's in it) is on, in `tree`.
pub fn hub_at(
    catalogue: &Catalogue,
    tree: (&Item, &[Item], &[Item]),
    path: &[u8],
) -> Option<crate::items::Hub> {
    (path.len().saturating_sub(2)..path.len()).find_map(|n| {
        match item_in(tree, &path[..n])?.def(catalogue).does {
            Does::Hub(hub) => Some(hub),
            _ => None,
        }
    })
}

/// The paths of the tires' slots at `car`'s corners, of those with a wheel, in their order.
#[cfg(any(test, server))]
pub fn tire_paths(catalogue: &Catalogue, car: &Item) -> Vec<Path> {
    let slots = &car.def(catalogue).slots;
    (slots.iter().zip(&car.slots).enumerate())
        .filter(|(_, (slot, _))| slot.kind == Kind::Knuckle)
        .filter_map(|(at, (_, knuckle))| {
            let tire = path_of(catalogue, knuckle.as_ref()?, Kind::Tire)?;
            Some([vec![at as u8], tire].concat())
        })
        .collect()
}

/// The path of the first slot of `kind` in `item`'s tree (depth first).
pub fn path_of(catalogue: &Catalogue, item: &Item, kind: Kind) -> Option<Path> {
    let slots = &item.def(catalogue).slots;
    for (i, (slot, fitted)) in slots.iter().zip(&item.slots).enumerate() {
        if slot.kind == kind {
            return Some(vec![i as u8]);
        }
        if let Some(deeper) = fitted.as_ref().and_then(|f| path_of(catalogue, f, kind)) {
            return Some([vec![i as u8], deeper].concat());
        }
    }
    None
}

/// Whether `item` is a charge pipe that has come off its joints.
pub fn came_off(catalogue: &Catalogue, item: &Item) -> bool {
    let off = item.wear_of(item.def(catalogue), crate::items::Wear::Coupler);
    off.iter().any(|off| *off > 0.0)
}

/// Puts `item` back on its joints, if it had come off them.
fn put_back(catalogue: &Catalogue, item: &mut Item) -> bool {
    let off = came_off(catalogue, item);
    if off {
        item.wear.clear();
    }
    off
}

/// What a shop of `kind` asks for `works` (cents), by its file: the new parts and the work. A
/// setting costs nothing.
pub fn price(catalogue: &Catalogue, kind: &ShopKind, works: &[Work]) -> i64 {
    fn new(catalogue: &Catalogue, prices: &Prices, supply: &Supply) -> i64 {
        let made = match supply {
            Supply::Part { def, variant, .. } => (catalogue.defs.get(usize::from(*def)))
                .map_or(0, |def| def.price_of(usize::from(*variant)).into()),
            Supply::Assembly(a) => (catalogue.assemblies.get(usize::from(*a))).map_or(0, |made| {
                let parts = made.item.all().into_iter();
                parts
                    .map(|part| i64::from(part.def(catalogue).price_of(part.variant)))
                    .sum()
            }),
            Supply::Trunk(_) | Supply::Held(_) => 0,
            // (By the metre of tube.)
            Supply::Made { shape, .. } => {
                return (shape.part.pipes.iter())
                    .map(|pipe| (pipe.length() / 1000.0 * prices.tube as f32) as i64)
                    .sum();
            }
            Supply::Wheel(rim, tire) => {
                return new(catalogue, prices, rim)
                    + new(catalogue, prices, tire)
                    + i64::from(prices.wheel);
            }
        };
        made * i64::from(prices.parts) / 100
    }
    let Some(prices) = kind.parts().map(|shop| &shop.prices) else {
        return 0;
    };
    let work = |work: &Work| match work {
        Work::Fit { slots, supply, .. } => {
            slots.len() as i64 * (new(catalogue, prices, supply) + i64::from(prices.fitting))
        }
        Work::Buy { supply, .. } | Work::MakeWheel(supply) => new(catalogue, prices, supply),
        Work::Remove { .. } => prices.taking_off.into(),
        Work::PutBack { .. } => prices.fitting.into(),
        Work::Split { .. } => prices.wheel.into(),
        Work::Rebore { .. } => prices.rebore.into(),
        Work::Knob { .. } | Work::Paint { .. } | Work::Tune(_) => 0,
    };
    works.iter().map(work).sum()
}

/// A shop's bench: the car being changed, with the trunk and what the shop holds for the
/// player. Works are done on it one after another; `finish` checks what came of them.
pub struct Bench<'a> {
    catalogue: &'a Shared,
    shop: &'a Shop,
    /// Why each corner's wheel didn't bolt to its hub before the works, and why its brake's parts
    /// didn't go together, where they didn't (a
    /// change of the catalogue): only what's new is refused.
    unbolted: [[Option<String>; 3]; 4],
    /// Why its cooling didn't go together before them (`items::cooling_misfit`).
    uncooled: Option<String>,
    pub car: Item,
    pub ecu: Ecu,
    /// The ECU that was in the car (its definition's place), whose tune `ecu` is, and whether
    /// a tune was put on at this dyno.
    had: Option<usize>,
    tuned: bool,
    pub cargo: Vec<Item>,
    /// What the shop holds for the player.
    pub held: Vec<Item>,
    /// What came off, to go into the trunk or be held.
    off: Vec<Item>,
    /// Where parts came off in a fit (the path), by their places in `off`.
    came_off: Vec<(Path, usize)>,
    /// Parts bought to be shipped (`Dest::Ship`): the shop's place, the part.
    shipped: Vec<(u16, Item)>,
}

/// What came of a bench's works.
#[derive(Debug)]
pub struct Done {
    pub spec: CarSpec,
    pub held: Vec<Item>,
    /// What was thrown away (no room for it), for the player.
    pub thrown: Vec<String>,
    /// Parts bought to be shipped (`Dest::Ship`), for the server to put where they go
    /// (checking the room there): the shop's place in its list, the part.
    pub shipped: Vec<(u16, Item)>,
}

/// Why a corner's wheel doesn't bolt to its hub, and why its brake's parts, and its spring and its
/// damper, don't go together.
fn misfits(catalogue: &Catalogue, corner: &crate::items::CornerParts) -> [Option<String>; 3] {
    [
        corner.misbolt(catalogue),
        corner.brake_misfit(catalogue),
        corner.spring_misfit(catalogue),
    ]
}

impl<'a> Bench<'a> {
    pub fn new(catalogue: &'a Shared, shop: &'a Shop, spec: &CarSpec, held: &[Item]) -> Self {
        Self {
            catalogue,
            shop,
            unbolted: crate::items::corner_parts(catalogue, &spec.car)
                .map(|corner| misfits(catalogue, &corner)),
            uncooled: crate::items::cooling_misfit(catalogue, &spec.car),
            car: spec.car.clone(),
            ecu: spec.ecu.clone(),
            had: (spec.car.fitted(catalogue, Kind::Ecu).next()).map(|ecu| ecu.def),
            tuned: false,
            cargo: spec.cargo.clone(),
            held: held.to_vec(),
            off: Vec::new(),
            came_off: Vec::new(),
            shipped: Vec::new(),
        }
    }

    /// Does `work`, if the rules allow it.
    pub fn work(&mut self, work: &Work) -> Result<(), String> {
        let kind = &self.shop.kind;
        let catalogue: &'a Catalogue = self.catalogue;
        match work {
            Work::Fit {
                slots,
                supply,
                keep,
            } => {
                if slots.is_empty() || slots.len() > MOST_SLOTS {
                    return Err("Fit it where?".into());
                }
                if slots.len() > 1 && !supply.is_new() {
                    return Err("A part brought goes into one place".into());
                }
                // A part brought from where the part fitted into lies: the places after
                // it move up.
                let slots = (slots.iter())
                    .map(|path| shifted(path, supply))
                    .collect::<Result<Vec<_>, _>>()?;
                let part = self.take(supply)?;
                for path in &slots {
                    self.fit(path, part.clone(), keep)?;
                }
            }
            Work::Remove { slot } => {
                let slot_def = self
                    .slot_def(slot)
                    .ok_or("No such place on the car")?
                    .clone();
                if kind.only_sells() {
                    return Err(self.only_sells());
                }
                if !fits_into(kind, &slot_def) {
                    return Err(format!("{} don't do that", kind.plural()));
                }
                if slot_def.welded() {
                    return Err("It's welded in for good".into());
                }
                // Anything comes off (a car lacking a part it needs doesn't run or drive);
                // where "None" stands for nothing in a slot the engine needs filled (no
                // turbo, no intercooler), it goes in.
                let required = !loose(slot) && slot_def.required;
                let nothing =
                    (catalogue.defs.iter()).position(|def| def.absent && slot_def.takes(def));
                let (tree, rest) = self.tree_mut(slot).ok_or("No such place on the car")?;
                let place = slot_mut(tree, rest).ok_or("No such place on the car")?;
                let old = place.take().ok_or("Nothing's fitted there")?;
                if let (true, Some(nothing)) = (required, nothing) {
                    *place = Some(Item::new(catalogue, nothing, 0));
                }
                self.off.push(old);
            }
            Work::PutBack { at } => {
                let slot_def = self.slot_def(at).ok_or("No such place on the car")?;
                if kind.only_sells() {
                    return Err(self.only_sells());
                }
                if !fits_into(kind, slot_def) {
                    return Err(format!("{} don't do that", kind.plural()));
                }
                let item = item_mut(&mut self.car, at).ok_or("Nothing's fitted there")?;
                if !put_back(catalogue, item) {
                    return Err("That hasn't come off".into());
                }
            }
            Work::Knob { at, knob, value } => {
                let item = item_mut(&mut self.car, at).ok_or("Nothing's fitted there")?;
                let def = &catalogue.defs[item.def];
                if !knobs_at(def.kind, kind) {
                    return Err(format!(
                        "{} don't set the {}",
                        kind.plural(),
                        def.name.to_lowercase()
                    ));
                }
                let range = def.knobs.get(usize::from(*knob)).ok_or("No such setting")?;
                if !(range.low - 1e-3..=range.high + 1e-3).contains(value) {
                    return Err(format!("{} out of range", range.name));
                }
                item.knobs[usize::from(*knob)] = value.clamp(range.low, range.high);
            }
            Work::Paint { at, paint } => {
                if *kind != ShopKind::Paint {
                    return Err("Paint is sprayed at paint shops".into());
                }
                let paint = usize::from(*paint);
                if !catalogue.paints.get(paint).is_some_and(|p| p.shop) {
                    return Err("The paint shop hasn't got that paint".into());
                }
                let item = item_mut(&mut self.car, at).ok_or("Nothing's fitted there")?;
                if item.paint.is_none() {
                    return Err("That isn't painted".into());
                }
                item.paint = Some(paint);
            }
            Work::Tune(ecu) => {
                if *kind != ShopKind::Dyno {
                    return Err("Tunes are loaded at a dyno".into());
                }
                let fitted = self.car.fitted(catalogue, Kind::Ecu).next();
                let Some(Does::Ecu(e)) = fitted.map(|ecu| &ecu.def(catalogue).does) else {
                    return Err("There's no ECU to put a tune on".into());
                };
                let def = catalogue.ecus.get(*e).ok_or("No such ECU")?;
                if def.model.carburettor {
                    return Err(format!(
                        "The {} has jets and an advance to set, no maps",
                        def.name
                    ));
                }
                let mut ecu = (**ecu).clone();
                ecu.model = def.model;
                ecu.fine()?;
                self.ecu = ecu;
                self.tuned = true;
            }
            Work::MakeWheel(supply) => {
                if !kind.does(Job::Wheels) || !matches!(supply, Supply::Wheel(..)) {
                    return Err("Wheels are made at tire shops".into());
                }
                let wheel = self.take(supply)?;
                if !crate::cargo::fits(catalogue, &self.car, &self.cargo, &wheel) {
                    return Err("No room in the trunk for the wheel".into());
                }
                self.cargo.push(wheel);
            }
            Work::Split { item } => {
                if !kind.does(Job::Wheels) {
                    return Err("Wheels are taken apart at tire shops".into());
                }
                let i = usize::from(*item);
                let wheel = self.cargo.get(i).ok_or("That's gone already")?;
                if wheel.def(catalogue).kind != Kind::Wheel {
                    return Err("That isn't a wheel".into());
                }
                let wheel = self.cargo.remove(i);
                self.off.extend(wheel.slots.into_iter().flatten());
            }
            Work::Rebore { at, size } => {
                if !kind.does(Job::Rebores) {
                    return Err("Blocks are bored at engine shops".into());
                }
                let size = usize::from(*size);
                let (tree, rest) = self.tree_mut(at).ok_or("Nothing's there")?;
                let block = item_mut(tree, rest).ok_or("Nothing's there")?;
                let def = &catalogue.defs[block.def];
                if def.kind != Kind::LongBlock || !def.bores {
                    return Err("That isn't a block to bore".into());
                }
                if size >= crate::items::OVERSIZES.len() {
                    return Err("No such bore".into());
                }
                if size <= block.variant {
                    return Err("A block is only ever bored bigger".into());
                }
                block.variant = size;
            }
            Work::Buy { supply, to } => {
                if !matches!(
                    supply,
                    Supply::Part { .. } | Supply::Assembly(_) | Supply::Made { .. }
                ) {
                    return Err("Only new parts are bought".into());
                }
                let part = self.take(supply)?;
                match *to {
                    Dest::Trunk => {
                        if !crate::cargo::fits(catalogue, &self.car, &self.cargo, &part) {
                            return Err(format!(
                                "No room in the trunk for the {}",
                                name(catalogue, &part)
                            ));
                        }
                        self.cargo.push(part);
                    }
                    Dest::Here => {
                        if !self.shop.kind.keeps_parts() {
                            return Err(format!("{} doesn't keep parts", self.shop.name));
                        }
                        if self.held.len() >= SHOP_HOLD {
                            return Err(format!(
                                "{} holds {SHOP_HOLD} parts for you at most",
                                self.shop.name
                            ));
                        }
                        if !kind.room_for(catalogue, &self.held, Some(&part)) {
                            return Err(format!(
                                "{} keeps no more engines for you",
                                self.shop.name
                            ));
                        }
                        self.held.push(part);
                    }
                    Dest::Ship(shop) => self.shipped.push((shop, part)),
                }
            }
        }
        Ok(())
    }

    /// What a shop that only sells says to a fit or a part taken off.
    fn only_sells(&self) -> String {
        format!(
            "{} only sell parts: a car workshop fits them (bring them, or have them shipped)",
            self.shop.kind.plural()
        )
    }

    /// The tree `path` is in (the car, or a loose part) and the rest of the path from it.
    fn tree_mut<'p>(&mut self, path: &'p [u8]) -> Option<(&mut Item, &'p [u8])> {
        match path {
            [IN_TRUNK, i, rest @ ..] => Some((self.cargo.get_mut(usize::from(*i))?, rest)),
            [HELD, i, rest @ ..] => Some((self.held.get_mut(usize::from(*i))?, rest)),
            _ => Some((&mut self.car, path)),
        }
    }

    /// The part at `path` (in the car or a loose part).
    fn at(&self, path: &[u8]) -> Option<&Item> {
        item_in((&self.car, &self.cargo, &self.held), path)
    }

    fn slot_def(&self, path: &[u8]) -> Option<&crate::items::SlotDef> {
        let (root, path) = root_of(&self.car, &self.cargo, &self.held, path)?;
        let (&last, rest) = path.split_last()?;
        let holder = item_at(root, rest)?;
        holder.def(self.catalogue).slots.get(usize::from(last))
    }

    /// The part `supply` says, taken from the trunk or what's held, or made new.
    fn take(&mut self, supply: &Supply) -> Result<Item, String> {
        let catalogue: &'a Catalogue = self.catalogue;
        match supply {
            Supply::Part {
                def,
                variant,
                paint,
            } => {
                let d = usize::from(*def);
                let made = catalogue.defs.get(d).ok_or("No such part")?;
                if made.absent || made.made() || !self.shop.sells(&made.id) {
                    return Err(format!("{} doesn't sell that", self.shop.name));
                }
                if made.kind == Kind::Chassis {
                    return Err(format!("{} doesn't sell cars", self.shop.name));
                }
                let variant = usize::from(*variant);
                if variant >= made.variant_count() {
                    return Err("No such size".into());
                }
                if made.kind == Kind::LongBlock && variant != 0 {
                    return Err("A new block comes with the stock bore".into());
                }
                let paint = usize::from(*paint);
                if made.painted && !new_paints(catalogue, &self.car).contains(&paint) {
                    return Err("Not in that paint".into());
                }
                let mut item = Item::new(catalogue, d, paint);
                item.variant = variant;
                Ok(item)
            }
            Supply::Assembly(a) => {
                let assembly = (catalogue.assemblies.get(usize::from(*a))).ok_or("No such part")?;
                if !self.shop.sells(&assembly.id) {
                    return Err(format!("{} doesn't sell that", self.shop.name));
                }
                Ok(assembly.item.clone())
            }
            Supply::Trunk(i) => {
                let i = usize::from(*i);
                self.cargo.get(i).ok_or("That's gone already")?;
                Ok(self.cargo.remove(i))
            }
            Supply::Held(i) => {
                let i = usize::from(*i);
                self.held.get(i).ok_or("That's gone already")?;
                Ok(self.held.remove(i))
            }
            Supply::Made { def, shape } => {
                if !self.shop.kind.does(Job::Tubes) {
                    let who = (catalogue.shops.iter()).find(|shop| shop.does(Job::Tubes));
                    return Err(match who {
                        Some(shop) => {
                            format!("Only a {} makes parts of tube", shop.title.to_lowercase())
                        }
                        None => "Nobody makes parts of tube here".into(),
                    });
                }
                let d = usize::from(*def);
                let made = catalogue.defs.get(d).filter(|def| def.made());
                made.ok_or("No such part")?;
                let item = Item::made(catalogue, d, (**shape).clone());
                if !item.shape_fits(catalogue) {
                    return Err("That can't be bent and welded of tube".into());
                }
                Ok(item)
            }
            Supply::Wheel(rim, tire) => {
                if !self.shop.kind.does(Job::Wheels) {
                    return Err("Wheels are made at tire shops".into());
                }
                let def = (catalogue.defs.iter())
                    .position(|def| def.does == Does::Wheel)
                    .ok_or("No wheels in the catalogue")?;
                let mut wheel = Item::new(catalogue, def, 0);
                let rim = self.take(rim)?;
                let tire = self.take(tire)?;
                let slots = catalogue.defs[def].slots.clone();
                for part in [rim, tire] {
                    let kind = part.def(catalogue).kind;
                    let place = (slots.iter().zip(&mut wheel.slots))
                        .find(|(slot, item)| slot.kind == kind && item.is_none())
                        .map(|(_, item)| item)
                        .ok_or("A wheel is a rim and a tire")?;
                    *place = Some(part);
                }
                let fine = wheel_of(catalogue, &wheel)
                    .ok_or_else(|| "A wheel is a rim and a tire".to_string())?;
                if !fine.tire.fits(&fine.rim) {
                    return Err(format!(
                        "{} tires don't go on {} rims",
                        fine.tire.label(),
                        fine.rim.label()
                    ));
                }
                Ok(wheel)
            }
        }
    }

    /// `part` into the slot at `path`; what was there comes off, but for what goes into
    /// the new part's empty slots (a gearbox's final drive and differential) and what's
    /// kept in place of the new part's own (`keep`, see `Work::Fit`). What came on the
    /// new part that stays out (`stays_out`) comes off.
    fn fit(&mut self, path: &[u8], mut part: Item, keep: &[u8]) -> Result<(), String> {
        let catalogue: &'a Catalogue = self.catalogue;
        let slot = self
            .slot_def(path)
            .ok_or("No such place on the car")?
            .clone();
        let shop: &'a Shop = self.shop;
        let kind = &shop.kind;
        if kind.only_sells() {
            return Err(self.only_sells());
        }
        if !fits_into(kind, &slot) {
            // Whose work it is, if one kind of shop alone does it and says so.
            let mut whose = (catalogue.shops.iter()).filter(
                |shop| matches!(&shop.trades, Trades::Fits(all) if all.contains(&slot.craft)),
            );
            return Err(match (whose.next(), whose.next()) {
                (Some(one), None) if !one.elsewhere.is_empty() => one.elsewhere.clone(),
                _ => format!("{} don't fit that", kind.plural()),
            });
        }
        // (A probe wants a boss to go into.)
        if slot.kind == Kind::EnginePart(crate::catalogue::EGT_PROBE)
            && !part.def(catalogue).absent
            && let Some((_, holder)) = path.split_last()
            && (self.at(holder).and_then(|holder| holder.header(catalogue)))
                .is_some_and(|shape| !shape.has(crate::physics::exhaust::Boss::Egt))
        {
            return Err("The header was made without a boss for an EGT probe".into());
        }
        // Welded in for good: once, in the car's paint.
        if slot.welded() {
            if self.at(path).is_some() {
                return Err("Something's welded in there for good".into());
            }
            if part.paint.is_some() {
                part.paint = self.car.paint;
            }
        }
        let def = part.def(catalogue);
        if def.kind != slot.kind {
            return Err(format!("The {} can't go there", name(catalogue, &part)));
        }
        if !slot.takes(def) {
            let chassis = chassis_name(catalogue, &self.car);
            return Err(match crate::items::chassis_for(catalogue, def) {
                Some(c) if catalogue.chassis[c].name != chassis => {
                    format!(
                        "The {} can only go on the {}",
                        def.name, catalogue.chassis[c].name
                    )
                }
                _ => {
                    let holder = root_of(&self.car, &self.cargo, &self.held, path)
                        .and_then(|(root, rest)| {
                            item_at(root, &rest[..rest.len().saturating_sub(1)])
                        })
                        .map_or_else(String::new, |holder| holder.def(catalogue).name.clone());
                    let made = match (def.mounts.first(), &slot.mount) {
                        (Some(made), Some(mount)) => {
                            format!(": that takes what's made for \"{mount}\", not for \"{made}\"")
                        }
                        _ => String::new(),
                    };
                    format!(
                        "The {} can't go on the {holder}{made}",
                        def.name.to_lowercase()
                    )
                }
            });
        }
        // Into a place left empty by its holder's coming off in these works (new rods on a
        // new crank), it takes over what was in that slot of the old holder (the old rods'
        // pistons, a level down).
        if self.at(path).is_none()
            && let Some((_, holder)) = path.split_last()
            && let Some(&(_, i)) = (self.came_off.iter().rev()).find(|(at, _)| at == holder)
        {
            let old_holder = &mut self.off[i];
            let old_slots = &catalogue.defs[old_holder.def].slots;
            if let Some(old) = (old_slots.iter().zip(&mut old_holder.slots))
                .find(|(s, item)| s.kind == slot.kind && item.is_some())
                .and_then(|(_, item)| item.as_mut())
            {
                take_over(catalogue, &mut part, old, kind, &[])?;
            }
        }
        let (tree, rest) = self.tree_mut(path).ok_or("No such place on the car")?;
        let place = slot_mut(tree, rest).ok_or("No such place on the car")?;
        let mut left = Vec::new();
        let mut old = match place.take() {
            Some(mut old) => match take_over(catalogue, &mut part, &mut old, kind, keep) {
                Ok(off) => {
                    left = off;
                    Some(old)
                }
                Err(why) => {
                    *place = Some(old);
                    return Err(why);
                }
            },
            None if !keep.is_empty() => return Err("Nothing comes off there to keep".into()),
            None => None,
        };
        *place = Some(part);
        if let Some(old) = old.as_mut().filter(|_| !loose(path)) {
            keep_clutch(catalogue, &mut self.car, old);
        }
        if old.is_some() {
            self.came_off.push((path.to_vec(), self.off.len()));
        }
        self.off.extend(old);
        self.off.extend(left);
        let out = stays_out(catalogue, &mut self.car, path);
        self.off.extend(out);
        Ok(())
    }

    /// Whether the car that came of the works can be driven, and if so the car with what
    /// came off put away.
    pub fn finish(mut self) -> Result<Done, String> {
        let catalogue = self.catalogue;
        if let Some(why) = needs_missing(catalogue, &self.car) {
            return Err(why);
        }
        let mut all = std::iter::once(&self.car)
            .chain(&self.cargo)
            .chain(&self.held);
        if let Some(why) = all.find_map(|item| crate::items::engine_misfit(catalogue, item)) {
            return Err(why);
        }
        if let Some(why) = crate::items::bay_problem(catalogue, &self.car) {
            return Err(why);
        }
        // (What a car lacks, pistons not made for the block, a gearbox that doesn't bolt
        // only keep it from running or driving: `items::engine_lacks`, `driveline`.)
        if !self.car.fine(catalogue) {
            return Err("That doesn't make a car".into());
        }
        let (mut build, mut parts) = self.car.resolve(catalogue).map_err(|e| e.0)?;
        // A part that sets the alignment's range (camber plates taken off) leaves the
        // alignment within what the car can now be set to; an alignment shop asked for
        // more than that refuses (below).
        let mut within = build.clone();
        within.clamp_alignment();
        if self.shop.kind != ShopKind::Alignment && within != build {
            self.car = crate::items::assemble_keeping(catalogue, &self.car, &within, &parts)
                .map_err(|e| e.0)?;
            (build, parts) = self.car.resolve(catalogue).map_err(|e| e.0)?;
        }
        // Every wheel fitted (a rim and a tire), not just the left ones the simulation goes
        // by, against its arch and its hub, and every brake's parts against each other. (Whether
        // a brake is inside its rim is measured: `geometry::fit`.)
        for (n, corner) in crate::items::corner_parts(catalogue, &self.car)
            .iter()
            .enumerate()
        {
            if let Some(wheel) = corner.wheel.and_then(|wheel| wheel_of(catalogue, wheel)) {
                let room = crate::items::wheel_room(catalogue, &self.car, n / 2);
                if let Some(why) = room.misfit(&wheel) {
                    return Err(format!("{}: {why}", crate::items::CORNERS[n]));
                }
            }
            let misfits = misfits(catalogue, corner);
            if let Some(why) = (misfits.into_iter().zip(&self.unbolted[n]))
                .find_map(|(why, before)| why.filter(|why| before.as_ref() != Some(why)))
            {
                return Err(format!("{}: {why}", crate::items::CORNERS[n]));
            }
        }
        if let Some(why) = crate::items::cooling_misfit(catalogue, &self.car)
            .filter(|why| self.uncooled.as_ref() != Some(why))
        {
            return Err(why);
        }
        // Another ECU of a factory's comes with that one's maps; the one that was there keeps
        // what it was flashed with.
        let there = self.car.fitted(catalogue, Kind::Ecu).next();
        if let Some(there) = there.filter(|ecu| !self.tuned && self.had != Some(ecu.def))
            && let Does::Ecu(e) = there.def(catalogue).does
            && let Some(tune) = &catalogue.ecus[e].tune
        {
            self.ecu = tune.clone();
        }
        // The tune goes with the ECU of an engine that runs; one that doesn't keeps the
        // tune it had (an ECU that can't fire all its cylinders, no ECU at all, or no
        // injectors for an injected one leave it dead or unable to start).
        if parts.runs() {
            let ecu = parts.ecu_def();
            let cylinders = parts.hardware().cylinders;
            // (A programmable ECU runs the tune that was there as far as it goes; a factory's
            // its own on whatever engine, until it's flashed.)
            self.ecu.model = ecu.model;
            if self.ecu.cylinders != cylinders && (self.tuned || !ecu.model.flashed) {
                return Err("The tune is for another number of cylinders".into());
            }
        }
        let mut thrown = Vec::new();
        let mut cargo = std::mem::take(&mut self.cargo);
        for part in std::mem::take(&mut self.off) {
            if part.def(catalogue).absent {
                continue;
            }
            if crate::cargo::fits(catalogue, &self.car, &cargo, &part) {
                cargo.push(part);
            } else if self.held.len() < SHOP_HOLD {
                self.held.push(part);
            } else {
                thrown.push(name(catalogue, &part));
            }
        }
        if !self.shop.kind.room_for(catalogue, &self.held, None) {
            return Err(format!(
                "{} keeps no more engines for you: take one along, or ship it home first",
                self.shop.name
            ));
        }
        // The trunk may have shrunk (a seat fitted where things lay).
        let fitting = crate::cargo::fitting(catalogue, &self.car, cargo.clone());
        if fitting.len() < cargo.len() {
            return Err("The trunk's load wouldn't fit any more".into());
        }
        let spec = CarSpec {
            car: self.car,
            build,
            parts,
            ecu: self.ecu,
            cargo,
        };
        // Within everything a car read from the wire must be (settings, the tune).
        let bytes = crate::net::wire::encode(&spec);
        crate::net::wire::decode_with::<CarSpec>(&bytes, Some(catalogue))
            .ok_or("Settings out of range")?;
        Ok(Done {
            spec,
            held: self.held,
            thrown,
            shipped: self.shipped,
        })
    }
}

/// `path` as it is once the part `supply` says is taken from where it lies (the places
/// after it in the trunk or what's held move up).
fn shifted(path: &[u8], supply: &Supply) -> Result<Path, String> {
    let mut path = path.to_vec();
    let from = match supply {
        Supply::Trunk(j) => Some((IN_TRUNK, *j)),
        Supply::Held(j) => Some((HELD, *j)),
        _ => None,
    };
    if let (Some((list, j)), [first, i, ..]) = (from, path.as_mut_slice())
        && *first == list
    {
        match u16::from(*i).cmp(&j) {
            std::cmp::Ordering::Equal => return Err("A part doesn't go into itself".into()),
            std::cmp::Ordering::Greater => *i -= 1,
            std::cmp::Ordering::Less => {}
        }
    }
    Ok(path)
}

/// Why `car` lacks a part one of its parts needs, if it does.
pub fn needs_missing(catalogue: &Catalogue, car: &Item) -> Option<String> {
    if car.def(catalogue).kind == Kind::Chassis
        && let Some((part, need)) = crate::items::unmet_need(catalogue, car)
    {
        return Some(format!(
            "The {} can't go in without a {need}",
            part.to_lowercase()
        ));
    }
    None
}

/// The works that set `old`'s parts as `new`'s are set: each knob and paint that differs.
/// For a shop that showed a setting on the car and asks the server for it: `new` is `old`
/// set otherwise, of the same parts (a part that isn't the same, and what's on it, is
/// left out: parts are fitted by `Work::Fit`).
pub fn settings(old: &Item, new: &Item) -> Vec<Work> {
    fn walk(old: &Item, new: &Item, path: &mut Path, works: &mut Vec<Work>) {
        if old.def != new.def || old.variant != new.variant {
            return;
        }
        for (knob, (a, b)) in old.knobs.iter().zip(&new.knobs).enumerate() {
            if a != b {
                works.push(Work::Knob {
                    at: path.clone(),
                    knob: knob as u8,
                    value: *b,
                });
            }
        }
        if old.paint != new.paint
            && let Some(paint) = new.paint
        {
            works.push(Work::Paint {
                at: path.clone(),
                paint: paint as u16,
            });
        }
        for (place, (a, b)) in old.slots.iter().zip(&new.slots).enumerate() {
            if let (Some(a), Some(b)) = (a, b) {
                path.push(place as u8);
                walk(a, b, path, works);
                path.pop();
            }
        }
    }
    let mut works = Vec::new();
    walk(old, new, &mut Vec::new(), &mut works);
    works
}

impl Wire for Supply {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Supply::Part {
                def,
                variant,
                paint,
            } => {
                0u8.put(out);
                def.put(out);
                variant.put(out);
                paint.put(out);
            }
            Supply::Assembly(a) => (1u8, *a).put(out),
            Supply::Trunk(i) => (2u8, *i).put(out),
            Supply::Held(i) => (3u8, *i).put(out),
            Supply::Made { def, shape } => {
                (5u8, *def).put(out);
                shape.put(out);
            }
            Supply::Wheel(rim, tire) => {
                4u8.put(out);
                rim.put(out);
                tire.put(out);
            }
        }
    }
    fn get(r: &mut Reader) -> Option<Self> {
        read_supply(r, 0)
    }
}

fn read_supply(r: &mut Reader, depth: usize) -> Option<Supply> {
    Some(match r.get::<u8>()? {
        0 => Supply::Part {
            def: r.get()?,
            variant: r.get()?,
            paint: r.get()?,
        },
        1 => Supply::Assembly(r.get()?),
        2 => Supply::Trunk(r.get()?),
        3 => Supply::Held(r.get()?),
        // A wheel of a rim and a tire, no deeper.
        4 if depth == 0 => {
            Supply::Wheel(Box::new(read_supply(r, 1)?), Box::new(read_supply(r, 1)?))
        }
        5 => Supply::Made {
            def: r.get()?,
            shape: r.get()?,
        },
        _ => return None,
    })
}

tagged!(Work {
    0 => Fit { slots: read_slots, supply, keep: read_keep },
    1 => Remove { slot: read_path },
    2 => Knob { at: read_path, knob, value },
    3 => Paint { at: read_path, paint },
    4 => Tune(ecu),
    5 => MakeWheel(supply),
    6 => Split { item },
    7 => Rebore { at: read_path, size },
    8 => Buy { supply, to },
    9 => PutBack { at: read_path },
});

tagged!(Dest {
    0 => Trunk,
    1 => Here,
    2 => Ship(shop),
});

/// A path at most `LONGEST_PATH` deep.
fn read_path(r: &mut Reader) -> Option<Path> {
    let path: Path = r.get()?;
    (path.len() <= LONGEST_PATH).then_some(path)
}

/// The slots a part is fitted to: at most `MOST_SLOTS`.
fn read_slots(r: &mut Reader) -> Option<Vec<Path>> {
    let n: u16 = r.get()?;
    (usize::from(n) <= MOST_SLOTS).then_some(())?;
    (0..n).map(|_| read_path(r)).collect()
}

/// The places kept in a fit (`Work::Fit`'s `keep`): at most `MOST_SLOTS`.
fn read_keep(r: &mut Reader) -> Option<Vec<u8>> {
    let keep: Vec<u8> = r.get()?;
    (keep.len() <= MOST_SLOTS).then_some(keep)
}

/// A request's works, at most `MOST_WORKS`.
pub fn read_works(r: &mut Reader) -> Option<Vec<Work>> {
    let n: u16 = r.get()?;
    (usize::from(n) <= MOST_WORKS).then_some(())?;
    (0..n).map(|_| r.get()).collect()
}

/// `trim` with the supercharger `charger` (the Roots blower, `roots-blower.roots-blower`, on
/// the blower manifold, or `supercharger.centrifugal-supercharger`) fitted at a car workshop
/// as a player would, a factory turbo taken off first, and the ECU `ecu` in place of its own
/// if one is named: for tests, on a catalogue with those parts
/// (`catalogue::with_every_variant`). It gets an intake pressure sensor for the boost.
#[cfg(test)]
pub fn supercharged(catalogue: &Shared, trim: &str, charger: &str, ecu: Option<&str>) -> CarSpec {
    let setup = crate::car::CarSetup::of_trim(catalogue, trim).expect("a trim");
    let before = CarSpec::of(&setup);
    let shop = Shop {
        kind: ShopKind::named("car"),
        name: "Workshop".into(),
        at: Default::default(),
        heading: 0.0,
        sells: vec!["*".into()],
    };
    let new = |id: &str| Supply::Part {
        def: crate::items::by_id(catalogue, id).unwrap_or_else(|| panic!("no part {id}")) as u16,
        variant: 0,
        paint: 0,
    };
    let at = |kind: Kind| path_of(catalogue, &before.car, kind).expect("the slot");
    let mut bench = Bench::new(catalogue, &shop, &before, &[]);
    let manifold = at(Kind::Manifold);
    let mounts = item_at(&before.car, &manifold).expect("a manifold");
    for (i, slot) in mounts.def(catalogue).slots.iter().enumerate() {
        if slot.kind == Kind::Turbo && mounts.slots[i].is_some() {
            let slot = [manifold.clone(), vec![i as u8]].concat();
            bench.work(&Work::Remove { slot }).unwrap();
        }
    }
    if charger.contains("roots") {
        // The blower manifold in place of the intake manifold (its throttle body and
        // injectors move over), the blower on it.
        use crate::catalogue::items::INTAKE_MANIFOLD;
        let intake = at(Kind::EnginePart(INTAKE_MANIFOLD));
        let manifold = (catalogue.defs.iter())
            .find(|def| {
                def.does
                    == Does::EnginePart {
                        slot: INTAKE_MANIFOLD,
                        part: crate::catalogue::BLOWER_MANIFOLD,
                    }
            })
            .expect("the blower manifold");
        bench
            .work(&Work::Fit {
                slots: vec![intake.clone()],
                supply: new(&manifold.id),
                keep: Vec::new(),
            })
            .unwrap();
        bench
            .work(&Work::Fit {
                slots: vec![[intake, vec![2]].concat()],
                supply: new(charger),
                keep: Vec::new(),
            })
            .unwrap();
    } else {
        bench
            .work(&Work::Fit {
                slots: vec![at(Kind::EnginePart(crate::catalogue::SUPERCHARGER))],
                supply: new(charger),
                keep: Vec::new(),
            })
            .unwrap();
    }
    if let Some(ecu) = ecu {
        bench
            .work(&Work::Fit {
                slots: vec![at(Kind::Ecu)],
                supply: new(ecu),
                keep: Vec::new(),
            })
            .unwrap();
    }
    // An intake pressure sensor that reads the boost, the ECU told of it.
    bench
        .work(&Work::Fit {
            slots: vec![at(Kind::EnginePart(crate::catalogue::MAP_SENSOR))],
            supply: new("map-sensor.3-bar"),
            keep: Vec::new(),
        })
        .unwrap();
    let mut spec = bench.finish().unwrap().spec;
    spec.ecu.sensor = 300e3;
    if !charger.contains("roots") {
        // (Its pipes: the car's own went straight to the throttle.)
        spec.car = plumbed(catalogue, &spec.car);
        let (build, parts) = spec.car.resolve(catalogue).unwrap();
        (spec.build, spec.parts) = (build, parts);
    }
    spec
}

/// `car` with an inlet pipe to its compressor and one charge pipe from that to the throttle, as short as
/// can be and minding nothing in the way, with a flange for a valve.
#[cfg(test)]
pub fn plumbed(catalogue: &Shared, car: &Item) -> Item {
    use crate::geometry::intake::ends;
    use crate::physics::exhaust::{Boss, End, Pipe, Piping, Stage};
    use crate::physics::tubes::{Metal, Shape};
    let mut car = car.clone();
    for stage in [Stage::Inlet, Stage::Hot] {
        let (build, parts) = car.resolve(catalogue).unwrap();
        let (from, to) = ends(catalogue, build.chassis(), &car, &parts.hardware(), stage).unwrap();
        let on = |end: &crate::physics::exhaust::Opening| -> [f32; 3] {
            std::array::from_fn(|n| end.at[n] + 40.0 * end.to[n])
        };
        let pipes = (from.iter().zip(to.iter().cycle()))
            .map(|(from, to)| Pipe {
                path: vec![from.at, on(from), on(to), to.at],
                bore: [from.bore, to.bore],
                ends: [End::Coupler; 2],
                shell: None,
                bosses: match stage {
                    Stage::Hot => vec![(Boss::Valve, 0.5)],
                    _ => Vec::new(),
                },
            })
            .collect();
        let shape = Shape {
            part: Piping { pipes },
            metal: Metal::ALL[0],
        };
        let kind = Kind::Piping(stage);
        let def = (catalogue.defs.iter()).position(|def| def.made() && def.kind == kind);
        let slots = &car.def(catalogue).slots;
        let place = slots.iter().position(|slot| slot.kind == kind).unwrap();
        car.slots[place] = Some(Item::made(catalogue, def.unwrap(), shape));
    }
    car
}

/// `trim`'s stock car with the new part `id` fitted in its slot of `kind` at a car workshop
/// selling everything (for tests elsewhere).
#[cfg(test)]
pub fn with_part(catalogue: &Shared, trim: &str, kind: Kind, id: &str) -> CarSpec {
    let setup = crate::car::CarSetup::of_trim(catalogue, trim).expect("a trim");
    let before = CarSpec::of(&setup);
    let shop = Shop {
        kind: ShopKind::named("car"),
        name: "Workshop".into(),
        at: Default::default(),
        heading: 0.0,
        sells: vec!["*".into()],
    };
    let def = crate::items::by_id(catalogue, id).unwrap_or_else(|| panic!("no part {id}"));
    let supply = Supply::Part {
        def: def as u16,
        variant: 0,
        paint: 0,
    };
    let slots = vec![path_of(catalogue, &before.car, kind).expect("the slot")];
    let mut bench = Bench::new(catalogue, &shop, &before, &[]);
    bench
        .work(&Work::Fit {
            slots,
            supply,
            keep: Vec::new(),
        })
        .unwrap();
    bench.finish().unwrap().spec
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::catalogue::{builtin, with_every_variant};
    use crate::chassis::CarBuild;
    use crate::items::{Panel, Seat, Size};
    use crate::maths;
    use crate::net::wire::{decode, encode};
    use crate::physics::engine::parts::Fitted;
    use crate::shops::PartsShop;
    use crate::swaps::Swap;

    fn shop(kind: ShopKind, sells: &[&str]) -> Shop {
        Shop {
            kind,
            name: "Shop".into(),
            at: Default::default(),
            heading: 0.0,
            sells: sells.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn spec(option: usize) -> CarSpec {
        CarSpec::of(&CarSetup::factory(crate::catalogue::car("Vireo"), option))
    }

    /// `spec` of `catalogue`'s.
    fn spec_in(catalogue: &Shared, option: usize) -> CarSpec {
        CarSpec::of(&CarSetup::factory_in(catalogue, 0, option))
    }

    /// The places of the car's own slots of `kind` (the corners': one path each), else the
    /// path of the first slot of `kind` in its tree (an engine's, a gearbox's, a clutch's).
    fn slots_of(catalogue: &Catalogue, car: &Item, kind: Kind) -> Vec<u8> {
        let own: Vec<u8> = (car.def(catalogue).slots.iter().enumerate())
            .filter(|(_, slot)| slot.kind == kind)
            .map(|(i, _)| i as u8)
            .collect();
        if own.is_empty() {
            path_of(catalogue, car, kind).unwrap_or_default()
        } else {
            own
        }
    }

    /// The paths of the car's wheels, corner by corner.
    fn wheels_of(catalogue: &Catalogue, car: &Item) -> Vec<Path> {
        let hub = |knuckle: u8| {
            path_of(
                catalogue,
                car.slots[usize::from(knuckle)].as_ref()?,
                Kind::Wheel,
            )
        };
        (slots_of(catalogue, car, Kind::Knuckle).into_iter())
            .map(|knuckle| under(&[knuckle], &hub(knuckle).expect("a hub")))
            .collect()
    }

    /// `path` and then `more`.
    fn under(path: &[u8], more: &[u8]) -> Path {
        [path, more].concat()
    }

    fn def(catalogue: &Catalogue, id: &str) -> u16 {
        catalogue.defs.iter().position(|d| d.id == id).unwrap() as u16
    }

    fn new(catalogue: &Catalogue, id: &str) -> Supply {
        Supply::Part {
            def: def(catalogue, id),
            variant: 0,
            paint: 0,
        }
    }

    fn run(
        catalogue: &Shared,
        shop: &Shop,
        spec: &CarSpec,
        works: &[Work],
    ) -> Result<Done, String> {
        let mut bench = Bench::new(catalogue, shop, spec, &[]);
        for work in works {
            bench.work(work)?;
        }
        bench.finish()
    }

    /// Broken front drive shafts replaced at a car workshop: the car's are new (it drives
    /// again), the broken ones come off as they are.
    #[test]
    fn a_workshop_mends_broken_drive_shafts() {
        let catalogue = builtin();
        let before = spec(1);
        let at = slots_of(&catalogue, &before.car, Kind::DriveShafts);
        assert_eq!(at.len(), 1);
        let mut broken = before.clone();
        let mut condition = crate::saved::Condition::of_parts(
            &catalogue,
            &broken.car,
            40.0,
            crate::physics::fuel::Grade::PUMP,
        );
        condition.shafts[0] = 1.0;
        condition.put_on(&catalogue, &mut broken.car);
        let workshop = shop(ShopKind::named("car"), &["vireo.drive-shafts"]);
        let fit = |id: &str| Work::Fit {
            slots: vec![at.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &workshop, &broken, &[fit("vireo.drive-shafts")]).unwrap();
        let now = crate::saved::Condition::of_parts(
            &catalogue,
            &done.spec.car,
            40.0,
            crate::physics::fuel::Grade::PUMP,
        );
        assert_eq!(now.shafts, [0.0; 3]);
        let off: Vec<&Item> = done.spec.cargo.iter().chain(&done.held).collect();
        assert!(off.iter().any(|shafts| shafts.wear == [1.0]), "{off:?}");
    }

    #[test]
    fn a_workshop_fits_what_it_sells_and_the_old_part_goes_into_the_trunk() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 0);
        let workshop = shop(ShopKind::named("car"), &["clutch.*", "seat.*"]);
        let clutch = slots_of(&catalogue, &before.car, Kind::Clutch);
        let fit = Work::Fit {
            slots: vec![clutch.clone()],
            supply: new(&catalogue, "clutch.b-series-race"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &workshop, &before, std::slice::from_ref(&fit)).unwrap();
        assert_eq!(
            done.spec.build.clutch,
            crate::catalogue::clutch("b-series-race")
        );
        let carried: Vec<&str> = (done.spec.cargo.iter())
            .map(|item| item.def(&catalogue).id.as_str())
            .collect();
        assert_eq!(carried, ["clutch.b-series"]);
        // A shop that doesn't sell it, or doesn't fit parts, refuses.
        let other = shop(ShopKind::named("car"), &["seat.*"]);
        assert!(run(&catalogue, &other, &before, std::slice::from_ref(&fit)).is_err());
        let paint = shop(ShopKind::Paint, &["clutch.*"]);
        assert!(run(&catalogue, &paint, &before, &[fit]).is_err());
    }

    /// The works that put the brake whose parts are in the folder `id` on `car`'s `axle`: its
    /// caliper, disc and pads (a drum's plate, drum and shoes) on both sides.
    fn brake_works(catalogue: &Catalogue, car: &Item, axle: usize, id: &str) -> Vec<Work> {
        let knuckles = &slots_of(catalogue, car, Kind::Knuckle)[2 * axle..][..2];
        let part = |names: [&str; 2]| {
            let id = names.map(|name| format!("{id}.{name}"));
            let there = (id.iter()).find(|id| crate::items::by_id(catalogue, id).is_some());
            new(catalogue, there.unwrap_or(&id[0]))
        };
        // (On a knuckle the hub, then the caliper; on a hub the wheel, then the disc.)
        [
            (["caliper", "backing-plate"], &[1][..]),
            (["disc", "drum"], &[0, 1]),
            (["pads", "shoes"], &[1, 0]),
        ]
        .map(|(names, more)| Work::Fit {
            slots: knuckles.iter().map(|&at| under(&[at], more)).collect(),
            supply: part(names),
            keep: Vec::new(),
        })
        .into()
    }

    /// The big brakes go on hatches with the 2.0's 15" wheels, not in the 1.6's 14" ones: that's
    /// measured, as the server does.
    #[test]
    fn a_big_brake_needs_a_big_rim() {
        use crate::geometry::fit;
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let workshop = shop(ShopKind::named("car"), &["vireo.brake.*"]);
        let fit = |option: usize| {
            let before = spec_in(&catalogue, option);
            let works = brake_works(&catalogue, &before.car, 0, "vireo.brake.front-big");
            let done = run(&catalogue, &workshop, &before, &works).unwrap();
            let had = fit::check(&catalogue, &before.car);
            let now = fit::check(&catalogue, &done.spec.car);
            (done, fit::line(&fit::new_hits(&had, &now)))
        };
        let (_, why) = fit(0);
        let why = why.expect("the 1.6's 14\" steel rims don't clear it");
        assert!(why.contains(" rim hits the front "), "{why}");
        assert!(why.contains(" brake caliper by "), "{why}");
        assert!(why.ends_with(", on both sides"), "{why}");
        // The 2.0's 15" alloys do.
        let (done, why) = fit(1);
        assert_eq!(why, None);
        let setup = done
            .spec
            .setup_with(crate::physics::engine::maps::EngineMaps::blank());
        assert!(
            setup.brakes[0].torque
                > CarSetup::of_trim(&catalogue, "vireo.2-0").unwrap().brakes[0].torque
        );
    }

    /// A brake is parts that are made for each other: a caliper goes over its own disc alone, a
    /// front one on no rear knuckle, a disc on hubs of its bolts and bore. Taking the hub off takes
    /// the disc along, the caliper its pads, and both keep their wear.
    #[test]
    fn a_brakes_parts_go_together() {
        let catalogue = builtin();
        let before = spec_in(&catalogue, 0);
        let workshop = shop(ShopKind::named("car"), &["*"]);
        let run = |car: &CarSpec, works: &[Work]| run(&catalogue, &workshop, car, works);
        let knuckles = slots_of(&catalogue, &before.car, Kind::Knuckle);
        let one = |at: usize, more: &[u8], id: &str| Work::Fit {
            slots: vec![under(&[knuckles[at]], more)],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        // The 2.0's caliper alone: the disc that's there isn't its.
        let caliper = one(0, &[1], "vireo.brake.front-vented.caliper");
        let why = run(&before, std::slice::from_ref(&caliper)).unwrap_err();
        assert_eq!(
            why,
            "front left: the brake caliper takes 263 × 19 mm discs, and the disc on the hub is \
             244 × 11 mm"
        );
        // Off with the disc first, it goes on; the pads it had don't go into it.
        let disc = Work::Remove {
            slot: under(&[knuckles[0]], &[0, 1]),
        };
        let bare = run(&before, &[disc, caliper]).unwrap();
        let ids = |held: &[Item]| -> Vec<String> {
            let mut ids: Vec<String> = (held.iter())
                .map(|item| item.def(&catalogue).id.clone())
                .collect();
            ids.sort();
            ids
        };
        let came_off = [&bare.spec.cargo[..], &bare.held].concat();
        assert_eq!(
            ids(&came_off),
            [
                "vireo.brake.front-solid.caliper",
                "vireo.brake.front-solid.disc"
            ]
        );
        let corner = |spec: &CarSpec| {
            let parts = crate::items::corner_parts(&catalogue, &spec.car)[0];
            [parts.caliper, parts.disc, parts.pads].map(|part| part.is_some())
        };
        assert_eq!(corner(&bare.spec), [true, false, false]);
        // The whole set in one go drives as the 2.0's.
        let set = brake_works(&catalogue, &before.car, 0, "vireo.brake.front-vented");
        let done = run(&before, &set).unwrap();
        let blank = crate::physics::engine::maps::EngineMaps::blank;
        let now = done.spec.setup_with(blank());
        let hot = CarSetup::of_trim(&catalogue, "vireo.2-0").unwrap();
        assert_eq!(now.brakes[0], hot.brakes[0]);
        // A front caliper isn't for the rear, nor a five-stud disc for a four-stud hub, nor a disc
        // of a smaller bore.
        let why = run(&before, &[one(2, &[1], "vireo.brake.front-solid.caliper")]).unwrap_err();
        assert!(why.contains("vireo.caliper.rear"), "{why}");
        let disc = |id: &str| run(&before, &[one(0, &[0, 1], id)]).unwrap_err();
        let why = disc("tessel.brake.front-vented.disc");
        assert!(why.contains("bolts.5x114.3"), "{why}");
        let why = disc("linnet.brake.front-vented.disc");
        assert_eq!(
            why,
            "front left: the brake disc's 54.1 mm bore doesn't go over the hub's 56.1 mm centre"
        );
        // Worn pads stay worn in their caliper, off the car and on again.
        let mut worn = before.clone();
        let pads = item_mut(&mut worn.car, &under(&[knuckles[0]], &[1, 0])).unwrap();
        pads.wear = vec![0.6];
        let off = Work::Remove {
            slot: under(&[knuckles[0]], &[1]),
        };
        let off = run(&worn, &[off]).unwrap();
        assert_eq!(corner(&off.spec), [false, true, false]);
        assert_eq!(off.spec.cargo[0].slots[0].as_ref().unwrap().wear, [0.6]);
        let on = Work::Fit {
            slots: vec![under(&[knuckles[0]], &[1])],
            supply: Supply::Trunk(0),
            keep: Vec::new(),
        };
        let on = run(&off.spec, &[on]).unwrap();
        assert_eq!(on.spec.car, worn.car);
        let hub = Work::Remove {
            slot: under(&[knuckles[0]], &[0]),
        };
        assert_eq!(
            corner(&run(&before, &[hub]).unwrap().spec),
            [true, false, true]
        );
    }

    /// Every road car has a horn slot with its stock horn (the race car none); the repo's
    /// car workshops offer every horn made (the road cars'), any fits, and it comes off
    /// (the slot left empty, which a saved car keeps).
    #[test]
    fn every_road_car_has_a_horn_and_any_horn_fits() {
        use crate::items::Horn;
        let catalogue = builtin();
        let stock = |name: &str| match name {
            "Skerry" => None,
            "Merrow" | "Aldine" | "Bothy" | "Pipit" | "Shrike" => Some(Horn::Dual),
            "Harlow" => Some(Horn::LowDual),
            "Corwin" => Some(Horn::Classic),
            "Vireo" | "Tessel" | "Linnet" => Some(Horn::Single),
            name => panic!("{name}: which horn?"),
        };
        for trim in &catalogue.trims {
            let chassis = &catalogue.chassis[trim.car.resolve(&catalogue).unwrap().0.chassis];
            let slots = slots_of(&catalogue, &trim.car, Kind::Horn);
            let want = stock(&chassis.name);
            assert_eq!(slots.len(), usize::from(want.is_some()), "{}", trim.id);
            assert_eq!(Horn::of(&catalogue, &trim.car), want, "{}", trim.id);
        }
        let workshops: Vec<Shop> = (crate::shops::listed())
            .into_iter()
            .filter(|shop| shop.kind == ShopKind::named("car"))
            .collect();
        assert!(!workshops.is_empty());
        let made: Vec<Horn> = (Horn::ALL.into_iter())
            .filter(|horn| {
                crate::items::by_id(&catalogue, &format!("horn.{}", horn.slug())).is_some()
            })
            .collect();
        for trim in
            (catalogue.trims.iter()).filter(|trim| Horn::of(&catalogue, &trim.car).is_some())
        {
            let before = CarSpec::of(&CarSetup::of_trim(&catalogue, &trim.id).unwrap());
            let at = slots_of(&catalogue, &before.car, Kind::Horn);
            let slot = slot_at(&catalogue, &before.car, &at).unwrap();
            for shop in &workshops {
                let horns = wares(&catalogue, shop, slot);
                assert_eq!(horns.len(), made.len(), "{} at {}", trim.id, shop.name);
            }
            for &horn in &made {
                let fit = Work::Fit {
                    slots: vec![at.clone()],
                    supply: new(&catalogue, &format!("horn.{}", horn.slug())),
                    keep: Vec::new(),
                };
                let done = run(&catalogue, &workshops[0], &before, &[fit]).unwrap();
                assert_eq!(
                    Horn::of(&catalogue, &done.spec.car),
                    Some(horn),
                    "{}",
                    trim.id
                );
            }
        }
        let before = spec(0);
        let at = slots_of(&catalogue, &before.car, Kind::Horn);
        let done = run(
            &catalogue,
            &workshops[0],
            &before,
            &[Work::Remove { slot: at }],
        )
        .unwrap();
        assert_eq!(Horn::of(&catalogue, &done.spec.car), None);
        let condition = crate::saved::Condition::of(&crate::car::Car::standing(
            CarSetup::named("vireo.1-6"),
            &crate::terrain::Terrain::flat(),
        ));
        let text = crate::saved::write(&catalogue, &done.spec, &condition);
        let (read, _) = crate::saved::read(&catalogue, &text).unwrap();
        assert_eq!(
            Horn::of(&catalogue, &read.car),
            None,
            "stays off when saved"
        );
        // A car saved before there were horns gets its stock one.
        let text = crate::saved::write(&catalogue, &spec(0), &condition);
        let old: String = (text.lines())
            .filter(|line| !line.contains("\tHorn\t"))
            .map(|line| format!("{line}\n"))
            .collect();
        assert!(old.len() < text.len());
        let (read, _) = crate::saved::read(&catalogue, &old).unwrap();
        assert_eq!(Horn::of(&catalogue, &read.car), Some(Horn::Single));
    }

    /// A pair of modified knuckles turns the Harlow's wheels half as far again, weighing
    /// a little more at each front corner; one alone, with a standard one on the other side,
    /// doesn't make a car.
    #[test]
    fn modified_knuckles_give_more_lock_as_a_pair() {
        let catalogue = builtin();
        let tuning = shop(ShopKind::named("car"), &["harlow.knuckle.front-modified"]);
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "harlow.5-0").unwrap());
        let knuckles = slots_of(&catalogue, &before.car, Kind::Knuckle);
        assert_eq!(knuckles.len(), 4);
        let knuckles = &knuckles[..2];
        let standard = before.setup_with(crate::physics::engine::maps::EngineMaps::blank());
        assert_eq!(standard.max_steer, 0.52);
        let fit = |slots: &[u8]| Work::Fit {
            slots: slots.iter().map(|&at| vec![at]).collect(),
            supply: new(&catalogue, "harlow.knuckle.front-modified"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &tuning, &before, &[fit(knuckles)]).unwrap();
        let modified = (done.spec).setup_with(crate::physics::engine::maps::EngineMaps::blank());
        assert_eq!(modified.max_steer, 0.52 * 1.5);
        let heavier = modified.front.unsprung_mass - standard.front.unsprung_mass;
        assert!((heavier - 0.5).abs() < 1e-4, "{heavier} kg");
        assert_eq!(modified.rear.unsprung_mass, standard.rear.unsprung_mass);
        let err = run(&catalogue, &tuning, &before, &[fit(&knuckles[..1])]).unwrap_err();
        assert!(err.contains("same kind"), "{err}");
        // Only the tuning shop sells them; car workshops the standard ones.
        let workshop = shop(ShopKind::named("car"), &["harlow.knuckle.front"]);
        assert!(run(&catalogue, &workshop, &before, &[fit(knuckles)]).is_err());
    }

    /// Five-stud hubs on the Pipit 1.5, from its R4: its four-stud wheels come off with the old
    /// hubs (a workshop puts them back on a hub of their own pattern), and the R4's go on. On the
    /// four-stud hubs a tire shop refuses them, and says why.
    #[test]
    fn another_hub_is_another_bolt_pattern() {
        let catalogue = builtin();
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "pipit.1-5").unwrap());
        let r4 = &crate::catalogue::trim(&catalogue, "pipit.1-6-r4").car;
        let (workshop, tires) = (
            shop(ShopKind::named("car"), &["*"]),
            shop(ShopKind::named("tire"), &["*"]),
        );
        let wheels = wheels_of(&catalogue, &before.car);
        let hubs: Vec<Path> = wheels.iter().map(|w| w[..w.len() - 1].to_vec()).collect();
        let swap = |ids: [&str; 2]| -> Vec<Work> {
            [0, 1]
                .map(|axle| Work::Fit {
                    slots: hubs[2 * axle..2 * axle + 2].to_vec(),
                    supply: new(&catalogue, ids[axle]),
                    keep: Vec::new(),
                })
                .to_vec()
        };
        let on = |spec: &CarSpec| (spec.car.find_all(&catalogue, Kind::Wheel)).len();
        // The same hubs new: the wheels stay on.
        let same = swap(["pipit.hub.front", "pipit.hub.rear"]);
        let done = run(&catalogue, &workshop, &before, &same).unwrap();
        assert_eq!((on(&done.spec), done.spec.cargo.len()), (4, 4));
        // The R4's wheels don't go on them.
        let theirs = r4.find_all(&catalogue, Kind::Wheel);
        let part = |item: &Item| {
            Box::new(Supply::Part {
                def: item.def as u16,
                variant: item.variant as u16,
                paint: 0,
            })
        };
        let [rim, tire] = [Kind::Rim, Kind::Tire].map(|kind| {
            let part = theirs[0].fitted(&catalogue, kind).next();
            part.unwrap().clone()
        });
        let fit = Work::Fit {
            slots: wheels.clone(),
            supply: Supply::Wheel(part(&rim), part(&tire)),
            keep: Vec::new(),
        };
        let why = run(&catalogue, &tires, &before, std::slice::from_ref(&fit)).unwrap_err();
        assert_eq!(
            why,
            "front left: the wheel is drilled 5×114.3, and the hub is 4×100"
        );
        // Its hubs on: they do, and the old wheels are off.
        let five = swap(["pipit.hub.front-five-stud", "pipit.hub.rear-five-stud"]);
        let done = run(&catalogue, &workshop, &before, &five).unwrap();
        assert_eq!(on(&done.spec), 0);
        let done = run(&catalogue, &tires, &done.spec, &[fit]).unwrap();
        assert_eq!(on(&done.spec), 4);
        assert_eq!(done.spec.build.wheels[0].rim.bolts.label(), "5×114.3");
        let setup = (done.spec).setup_with(crate::physics::engine::maps::EngineMaps::blank());
        assert_eq!(setup.track, setup.build.chassis().track);
    }

    /// Every road car leaves the factory on rubber bushings, which give as the chassis
    /// says, as does a car whose bushings are out; stiffer ones (a part made for the test:
    /// the catalogue has none) fitted at a car workshop give their share of it, front and
    /// rear, weighing nothing more.
    #[test]
    fn stiffer_bushings_give_less() {
        const STIFF: f32 = 0.4;
        let catalogue = crate::catalogue::builtin_changed(|catalogue| {
            let rubber = crate::items::by_id(catalogue, "vireo.bushings").unwrap();
            let mut stiff = catalogue.defs[rubber].clone();
            stiff.id = "vireo.bushings.stiff".into();
            stiff.does = Does::Bushings(STIFF);
            catalogue.defs.push(stiff);
        });
        let workshop = shop(ShopKind::named("car"), &["vireo.bushings.*"]);
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap());
        let slots = slots_of(&catalogue, &before.car, Kind::Bushings);
        assert_eq!(slots.len(), 1);
        let blank = crate::physics::engine::maps::EngineMaps::blank;
        let rubber = before.setup_with(blank());
        let chassis = rubber.build.chassis();
        let front = rubber.front.geometry;
        let wanted = chassis.compliance_steer[0].to_radians() / 1000.0;
        assert!((front.compliance_steer - wanted).abs() < 1e-12);
        assert!(front.compliance_steer < 0.0 && rubber.rear.geometry.compliance_steer > 0.0);
        let fit = Work::Fit {
            slots: vec![slots.clone()],
            supply: new(&catalogue, "vireo.bushings.stiff"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &workshop, &before, &[fit]).unwrap();
        let poly = done.spec.setup_with(blank());
        let factor = STIFF;
        for (stiff, soft) in [(&poly.front, &rubber.front), (&poly.rear, &rubber.rear)] {
            let (s, r) = (&stiff.geometry, &soft.geometry);
            for (s, r) in [
                (s.compliance_steer, r.compliance_steer),
                (s.compliance_camber, r.compliance_camber),
                (s.recession, r.recession),
                (s.recession_steer, r.recession_steer),
            ] {
                assert!((s - factor * r).abs() <= 1e-6 * r.abs(), "{s} {r}");
            }
            assert_eq!(stiff.unsprung_mass, soft.unsprung_mass);
        }
        assert_eq!(poly.mass_with(0.0), rubber.mass_with(0.0));
        // Without any, the chassis' own.
        let mut bare = before.car.clone();
        let def_slots = bare.def(&catalogue).slots.clone();
        for (slot, place) in def_slots.iter().zip(&mut bare.slots) {
            if slot.kind == Kind::Bushings {
                *place = None;
            }
        }
        let none = CarSetup::looked_at(&catalogue, &bare, &[]).expect("a car");
        assert_eq!(none.front.geometry, rubber.front.geometry);
    }

    /// Camber and caster plates fitted at a car workshop let the alignment shop set the front camber
    /// further than the chassis' own adjusters do, and the caster, as far as the plates go; without
    /// them it refuses both. Taken off, the camber comes back within the chassis' and the caster to
    /// its own. (On the Harlow, the one car there are plates for.)
    #[test]
    fn camber_plates_allow_more_camber_and_caster() {
        let made = crate::catalogue::plates();
        let [low, high] = made.caster;
        let catalogue = builtin();
        let aligner = shop(ShopKind::Alignment, &[]);
        let workshop = shop(ShopKind::named("car"), &["*.top-mounts.*"]);
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "harlow.5-0").unwrap());
        let upright = slots_of(&catalogue, &before.car, Kind::Knuckle)[0];
        let plates = slots_of(&catalogue, &before.car, Kind::TopMounts);
        assert_eq!(plates.len(), 1);
        let knob = |at: u8, value: f32| Work::Knob {
            at: vec![at],
            knob: 0,
            value,
        };
        let own = before.build.camber_range(0);
        let past = *own.start() - 0.8 * made.further_in;
        assert_eq!((before.build.plates, before.build.caster), (None, 0.0));
        assert!(run(&catalogue, &aligner, &before, &[knob(upright, past)]).is_err());
        let fit = Work::Fit {
            slots: vec![plates.clone()],
            supply: new(&catalogue, "harlow.top-mounts.camber-caster"),
            keep: Vec::new(),
        };
        let fitted = run(&catalogue, &workshop, &before, &[fit]).unwrap().spec;
        assert_eq!(fitted.build.plates, Some(made));
        assert_eq!(fitted.build.caster, 0.0);
        // The rear's camber stays the chassis'.
        assert_eq!(fitted.build.camber_range(1), before.build.camber_range(1));
        let set = [knob(upright, past), knob(plates[0], high)];
        let done = run(&catalogue, &aligner, &fitted, &set).unwrap().spec;
        assert_eq!(done.build.camber[0], past);
        assert_eq!(done.build.caster, high);
        let setup = done.setup_with(crate::physics::engine::maps::EngineMaps::blank());
        let caster = done.build.chassis().caster + high;
        assert!((setup.front.geometry.caster - caster.to_radians()).abs() < 1e-6);
        // Not past the plates' either.
        let far = *own.start() - made.further_in - 0.3;
        assert!(run(&catalogue, &aligner, &fitted, &[knob(upright, far)]).is_err());
        for caster in [low - 0.5, high + 0.5] {
            assert!(run(&catalogue, &aligner, &fitted, &[knob(plates[0], caster)]).is_err());
        }
        // Taken off.
        let off = Work::Remove {
            slot: plates.clone(),
        };
        let bare = run(&catalogue, &workshop, &done, &[off]).unwrap().spec;
        assert_eq!((bare.build.plates, bare.build.caster), (None, 0.0));
        assert_eq!(bare.build.camber[0], *own.start());
        // They're the Harlow's: they go on no other car.
        let vireo = spec(0);
        let fit = Work::Fit {
            slots: vec![slots_of(&catalogue, &vireo.car, Kind::TopMounts)],
            supply: new(&catalogue, "harlow.top-mounts.camber-caster"),
            keep: Vec::new(),
        };
        let why = run(&catalogue, &workshop, &vireo, &[fit]).unwrap_err();
        assert!(why.contains("only go on the Harlow"), "{why}");
    }

    /// The track kit's coilovers are set at an alignment shop in clicks, bump and rebound
    /// each within `CLICKS`, each click putting `DAMPER_CLICK` on that way's rate; other
    /// dampers have no clicks, and the shop refuses to set them.
    #[test]
    fn coilovers_are_set_in_clicks() {
        use crate::chassis::{CLICKS, DAMPER_CLICK};
        use crate::physics::engine::maps::EngineMaps;
        let catalogue = builtin();
        let aligner = shop(ShopKind::Alignment, &[]);
        let knob = |at: u8, knob: u8, value: f32| Work::Knob {
            at: vec![at],
            knob,
            value,
        };
        let stock = spec(0);
        assert_eq!(stock.build.dampers, [None; 2]);
        let damper = slots_of(&catalogue, &stock.car, Kind::Damper)[0];
        assert!(run(&catalogue, &aligner, &stock, &[knob(damper, 1, 1.0)]).is_err());
        // The drift trim's track kit, its front dampers 2 clicks softer in bump and 3
        // harder in rebound.
        let drift = CarSpec::of(&CarSetup::of_trim(&catalogue, "harlow.5-0-drift").unwrap());
        assert_eq!(drift.build.dampers, [Some([0.0; 2]); 2]);
        let dampers = slots_of(&catalogue, &drift.car, Kind::Damper);
        let set: Vec<Work> = (dampers[..2].iter())
            .flat_map(|&at| [knob(at, 1, -2.0), knob(at, 2, 3.0)])
            .collect();
        let done = run(&catalogue, &aligner, &drift, &set).unwrap().spec;
        assert_eq!(done.build.dampers, [Some([-2.0, 3.0]), Some([0.0; 2])]);
        let (before, after) = (
            drift.setup_with(EngineMaps::blank()),
            done.setup_with(EngineMaps::blank()),
        );
        let (old, new) = (before.front, after.front);
        assert_eq!(old.damping, new.damping);
        for speed in [0.05, 0.5] {
            let rebound =
                new.valving.force(new.damping, speed) / old.valving.force(old.damping, speed);
            let bump =
                new.valving.force(new.damping, -speed) / old.valving.force(old.damping, -speed);
            assert!(
                (rebound - maths::powi(DAMPER_CLICK, 3)).abs() < 1e-4,
                "{rebound}"
            );
            assert!(
                (bump - maths::powi(DAMPER_CLICK, -2)).abs() < 1e-4,
                "{bump}"
            );
        }
        assert_eq!(before.rear.valving, after.rear.valving);
        // Not past the clicks.
        let far = knob(dampers[0], 3, CLICKS.end() + 1.0);
        assert!(run(&catalogue, &aligner, &drift, &[far]).is_err());
    }

    /// Another gearbox of the hatch's takes over the differential, and has a final drive of its own.
    #[test]
    fn a_gearbox_keeps_its_differential() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 1);
        let workshop = shop(ShopKind::named("car"), &["gearbox.*"]);
        let gearbox = slots_of(&catalogue, &before.car, Kind::Gearbox);
        let done = run(
            &catalogue,
            &workshop,
            &before,
            &[Work::Fit {
                slots: vec![gearbox],
                supply: new(&catalogue, "gearbox.6-speed-close-ratio-transverse"),
                keep: Vec::new(),
            }],
        )
        .unwrap();
        let fitted = &done.spec.build.gearbox().id;
        assert_eq!(fitted, "gearbox.6-speed-close-ratio-transverse");
        let line = crate::items::driveline(&catalogue, &done.spec.car);
        assert_eq!(
            line.differentials[0],
            crate::physics::drivetrain::Differential::LIMITED_SLIP
        );
        assert_eq!(
            Some(done.spec.build.final_drive),
            done.spec.build.gearbox().final_drive
        );
    }

    /// An automatic goes on the Harlow with a torque converter: on the manual's clutch it turns
    /// nothing, and `drive_set` has the converter for it. Its engine swapped for the four, the
    /// automatic keeps its converter, as the four's clutch doesn't go on it.
    #[test]
    fn an_automatic_takes_a_torque_converter() {
        let catalogue = builtin();
        let spec = |id: &str| CarSpec::of(&CarSetup::of_trim(&catalogue, id).unwrap());
        let before = spec("harlow.5-0");
        let workshop = shop(ShopKind::named("car"), &["*"]);
        let gearbox = Work::Fit {
            slots: vec![path_of(&catalogue, &before.car, Kind::Gearbox).unwrap()],
            supply: new(&catalogue, "gearbox.10-speed-automatic-inline-h-d-pattern"),
            keep: Vec::new(),
        };
        let done = run(
            &catalogue,
            &workshop,
            &before,
            std::slice::from_ref(&gearbox),
        )
        .unwrap();
        let line = crate::items::driveline(&catalogue, &done.spec.car);
        assert!(!line.driven);
        let why = line.problem.unwrap();
        assert!(
            why.contains("takes a torque converter, not a clutch"),
            "{why}"
        );
        let (more, names) = drive_set(&catalogue, &workshop, &done.spec.car);
        assert_eq!(names, ["torque converter"]);
        let works = [vec![gearbox], more].concat();
        let done = run(&catalogue, &workshop, &before, &works).unwrap();
        assert!(crate::items::driveline(&catalogue, &done.spec.car).driven);
        let auto = CarSetup::named("harlow.5-0-auto").engine.automatic;
        assert!(auto.is_some() && done.spec.setup().engine.automatic == auto);

        let before = spec("harlow.5-0-auto");
        let swapped = crate::swaps::swapped(&catalogue, &before, "D23T", 0);
        let swapped = swapped.unwrap().unwrap_or_else(|why| panic!("{why}"));
        let clutch = swapped.spec.car.find(&catalogue, Kind::Clutch).unwrap();
        assert_eq!(clutch.def(&catalogue).id, "torque-converter.h-d-series");
    }

    /// A K in the hatch turns its gearbox, but not the B's drive shafts: those for both are
    /// what it lacks to drive.
    #[test]
    fn a_swap_across_families_wants_shafts() {
        let catalogue = with_every_variant();
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap());
        let swap = crate::swaps::swapped(&catalogue, &before, "K20", 0);
        let mut car = swap.unwrap().unwrap_or_else(|why| panic!("{why}")).spec.car;
        assert!(
            drive_set(&catalogue, &shop(ShopKind::named("car"), &["*"]), &car)
                .0
                .is_empty()
        );
        let at = shaft_paths(&catalogue, &car)[0].clone().unwrap();
        let own = def(&catalogue, "vireo.drive-shafts");
        *slot_mut(&mut car, &at).unwrap() = Some(Item::new(&catalogue, own.into(), 0));
        let line = crate::items::driveline(&catalogue, &car);
        let why = line.problem.unwrap();
        assert!(!line.driven && why.starts_with("The front drive shafts can't go together"));
        let (_, names) = drive_set(&catalogue, &shop(ShopKind::named("car"), &["*"]), &car);
        assert_eq!(names, ["pair of front drive shafts"]);
        // In a shop with the factory's alone there are none.
        let shipped = shop(ShopKind::named("car"), &["vireo.*", "k-series.*"]);
        assert!(drive_set(&catalogue, &shipped, &car).0.is_empty());
    }

    /// A clutch wider than the bellhousing has room for goes on no such gearbox, nor one with
    /// other splines.
    #[test]
    fn a_clutch_fits_the_input_shaft_and_the_bellhousing() {
        let catalogue = builtin();
        let find = |id: &str| {
            (catalogue.clutches.iter())
                .find(|made| made.id == id)
                .unwrap()
        };
        let gearbox = (catalogue.gearboxes.iter())
            .find(|made| made.id == "gearbox.5-speed-transverse")
            .unwrap();
        let why = |clutch: &crate::catalogue::Clutch| {
            crate::items::clutch_misfits(gearbox, clutch).unwrap_or_default()
        };
        assert_eq!(why(find("clutch.b-series")), "");
        let k = why(find("clutch.k-series-212"));
        assert!(
            k.contains("splined for a 24-spline 26 mm input shaft"),
            "{k}"
        );
        let wide = crate::catalogue::Clutch {
            diameter: 240.0,
            ..find("clutch.b-series").clone()
        };
        let why = why(&wide);
        assert!(
            why.contains("it's 240 mm wide, and there's room for 215 mm"),
            "{why}"
        );
        // A flywheel takes its family's clutches alone (the Harlow's two families share one).
        let on = |flywheel: &str| -> Vec<&str> {
            let slot = &catalogue.defs[usize::from(def(&catalogue, flywheel))].slots[0];
            (catalogue.defs.iter().filter(|def| slot.takes(def)))
                .map(|def| def.id.as_str())
                .collect()
        };
        assert_eq!(
            on("d-series.flywheel.d23t"),
            ["clutch.h-d-series", "torque-converter.h-d-series"]
        );
        let k = on("k-series.flywheel.k20");
        assert!(
            k.len() == 5 && k.iter().all(|id| id.starts_with("clutch.k-series")),
            "{k:?}"
        );
    }

    /// The roadster's inline gearbox drives through its prop shaft to the differential in
    /// its rear subframe: neither comes out alone, and the hatch has no prop shaft slot.
    #[test]
    fn the_roadsters_prop_shaft_stays_and_the_vireo_takes_none() {
        use crate::physics::drivetrain::{Differential, Drive};
        let catalogue = builtin();
        let merrow = catalogue.find_chassis("Merrow").unwrap();
        let before = CarSpec::of(&CarSetup::factory(merrow, 0));
        let line = crate::items::driveline(&catalogue, &before.car);
        assert_eq!(line.drive, Drive::Rear);
        assert_eq!(line.differentials[1], Differential::LIMITED_SLIP);
        let workshop = shop(ShopKind::named("car"), &["merrow.*", "differential.*"]);
        let prop = slots_of(&catalogue, &before.car, Kind::PropShaft);
        // Without it nothing's driven (a car all the same).
        let done = run(
            &catalogue,
            &workshop,
            &before,
            &[Work::Remove { slot: prop }],
        )
        .unwrap();
        let line = crate::items::driveline(&catalogue, &done.spec.car);
        assert!(!line.driven);
        assert!(line.problem.unwrap().contains("Nothing drives the wheels"));
        // A new axle drive there takes over the differential; without one it turns nothing.
        let subframe = slots_of(&catalogue, &before.car, Kind::RearSubframe)[0];
        let open = Work::Fit {
            slots: vec![vec![subframe, 0]],
            supply: new(&catalogue, "merrow.rear-axle-drive"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &workshop, &before, &[open]).unwrap();
        let line = crate::items::driveline(&catalogue, &done.spec.car);
        assert_eq!(line.differentials[1], Differential::LIMITED_SLIP);
        let bare = Work::Remove {
            slot: vec![subframe, 0, 0],
        };
        let done = run(&catalogue, &workshop, &before, &[bare]).unwrap();
        assert!(!crate::items::driveline(&catalogue, &done.spec.car).driven);
        let vireo = spec(0);
        assert!(slots_of(&catalogue, &vireo.car, Kind::PropShaft).is_empty());
        assert!(slots_of(&catalogue, &vireo.car, Kind::Tunnel).is_empty());
    }

    #[test]
    fn a_k_gearbox_doesnt_go_on_a_b_engine() {
        let catalogue = builtin();
        let before = spec(2);
        let workshop = shop(ShopKind::named("car"), &["gearbox.*"]);
        let gearbox = slots_of(&catalogue, &before.car, Kind::Gearbox);
        let fit = |id: &str| Work::Fit {
            slots: vec![gearbox.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let err = run(
            &catalogue,
            &workshop,
            &before,
            &[fit("gearbox.k-6-speed-close-ratio-transverse")],
        )
        .unwrap_err();
        assert!(err.contains("K-series bellhousing"), "{err}");
        assert!(err.contains("B-series bellhousing"), "{err}");
        // It doesn't bolt.
        let after = with_fitted(
            &catalogue,
            &before.car,
            &gearbox,
            Item::new(
                &catalogue,
                def(&catalogue, "gearbox.k-5-speed-transverse").into(),
                0,
            ),
            &ShopKind::named("car"),
            &[],
        )
        .unwrap();
        assert!(crate::items::drivetrain_misfit(&catalogue, &after).is_some());
        // A B box goes on.
        let done = run(
            &catalogue,
            &workshop,
            &before,
            &[fit("gearbox.5-speed-transverse")],
        )
        .unwrap();
        assert_eq!(done.spec.build.gearbox().id, "gearbox.5-speed-transverse");
    }

    /// A stock ECU runs its factory's maps on whatever engine until a dyno flashes it; a
    /// programmable one takes over the tune that was there; neither fires more cylinders than
    /// it's made for (the engine is dead with it, the tune kept).
    #[test]
    fn stock_ecus_are_flashed_and_ecus_fire_their_cylinders() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 0);
        let ecu_slot = vec![slots_of(&catalogue, &before.car, Kind::Ecu)[0]];
        let engine = slots_of(&catalogue, &before.car, Kind::LongBlock);
        let dyno = shop(ShopKind::Dyno, &[]);
        let mut tuned = before.ecu.clone();
        tuned.rev_limit -= 500.0;
        let tune = Work::Tune(Box::new(tuned.clone()));
        let workshop = shop(ShopKind::named("car"), &["*"]);
        // Only at a dyno; it keeps its maps while other works are done on the car.
        let err = run(&catalogue, &workshop, &before, std::slice::from_ref(&tune)).unwrap_err();
        assert!(err.contains("dyno"), "{err}");
        let flashed = run(&catalogue, &dyno, &before, std::slice::from_ref(&tune))
            .unwrap()
            .spec;
        assert_eq!(flashed.ecu, tuned);
        assert!(flashed.ecu.model.flashed);
        let later = run(&catalogue, &workshop, &flashed, &[]).unwrap().spec;
        assert_eq!(later.ecu, tuned);
        let (bytes, shared) = (crate::net::wire::encode(&flashed), Some(&catalogue));
        let sent = crate::net::wire::decode_with::<CarSpec>(&bytes, shared);
        assert_eq!(sent.as_ref(), Some(&flashed));
        let fit = |id: &str| Work::Fit {
            slots: vec![ecu_slot.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let programmable = run(&catalogue, &workshop, &before, &[fit("ecu.programmable-4")])
            .unwrap()
            .spec;
        let done = run(&catalogue, &dyno, &programmable, &[tune]).unwrap();
        assert_eq!(done.spec.ecu.rev_limit, tuned.rev_limit);
        // Back to a stock ECU: its own maps, not the tune.
        let b20 = run(&catalogue, &workshop, &done.spec, &[fit("ecu.b20")]).unwrap();
        let b20_tune = catalogue.ecus.iter().find(|e| e.id == "ecu.b20").unwrap();
        assert_eq!(Some(&b20.spec.ecu), b20_tune.tune.as_ref());
        // The B16's ECU keeps its maps with the B20 engine swapped in.
        let swap = Work::Fit {
            slots: vec![engine],
            supply: Supply::Assembly(1),
            keep: Vec::new(),
        };
        let swapped = run(&catalogue, &workshop, &before, &[swap]).unwrap();
        assert_eq!(swapped.spec.parts.hardware().name, "B20 2.0 SOHC four");
        assert_eq!(swapped.spec.ecu, before.ecu);
        // Four cylinders' ECU runs a triple, on a tune for its three; the triple's own
        // ECU can't fire a four.
        let pipit = CarSpec::of(&CarSetup::of_trim(&catalogue, "pipit.1-5").unwrap());
        let programmable = Work::Fit {
            slots: vec![vec![slots_of(&catalogue, &pipit.car, Kind::Ecu)[0]]],
            supply: new(&catalogue, "ecu.programmable-4"),
            keep: Vec::new(),
        };
        let triple = run(&catalogue, &workshop, &pipit, &[programmable])
            .unwrap()
            .spec;
        assert!(triple.parts.runs() && triple.ecu.cylinders == 3);
        assert!(!triple.ecu.model.flashed);
        let short = run(&catalogue, &workshop, &before, &[fit("ecu.t15")])
            .unwrap()
            .spec;
        assert!(!short.parts.runs());
        let why = crate::items::engine_lacks(&catalogue, &short.car).unwrap();
        assert!(why.contains("4 cylinders"), "{why}");
        // Four cylinders' ECU and the V10.
        let v10 = CarSpec::of(&CarSetup::of_trim(&catalogue, "merrow.r80").unwrap());
        let slot = vec![slots_of(&catalogue, &v10.car, Kind::Ecu)[0]];
        let fit_v10 = |id: &str| Work::Fit {
            slots: vec![slot.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let dead = run(
            &catalogue,
            &workshop,
            &v10,
            &[fit_v10("ecu.programmable-4")],
        )
        .unwrap()
        .spec;
        assert!(!dead.parts.runs());
        assert_eq!(dead.ecu, v10.ecu);
        let why = crate::items::engine_lacks(&catalogue, &dead.car).unwrap();
        assert!(why.contains("10 cylinders"), "{why}");
        assert!(
            run(
                &catalogue,
                &workshop,
                &v10,
                &[fit_v10("ecu.programmable-10")]
            )
            .is_ok()
        );
    }

    /// What a game sends to flash is held to what the ECU's maps reach and to what engines
    /// run on, for an engine of the cylinders it has; a carburettor has no maps.
    #[test]
    fn a_flash_is_held_to_the_ecus_limits() {
        use crate::physics::engine::table::Table;
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 0);
        let dyno = shop(ShopKind::Dyno, &[]);
        let refused = |change: &dyn Fn(&mut Ecu)| {
            let mut ecu = before.ecu.clone();
            change(&mut ecu);
            run(&catalogue, &dyno, &before, &[Work::Tune(Box::new(ecu))]).unwrap_err()
        };
        // Maps up to 3 bar absolute on an ECU whose maps reach 1.1, and too fine ones.
        let axes = |rows: usize, top: f32| {
            let axis = |most: f32| (0..rows).map(|i| most * i as f32 / rows as f32).collect();
            vec![axis(9000.0), axis(top)]
        };
        let why = refused(&|ecu| ecu.spark = Table::bake(axes(20, 300e3), |_| 10.0));
        assert!(why.contains("110 kPa"), "{why}");
        let why = refused(&|ecu| ecu.ve = Table::bake(axes(60, 100e3), |_| 0.8));
        assert!(why.contains("40 by 40"), "{why}");
        let why = refused(&|ecu| ecu.lambda.set_cell(&[2, 2], 40.0));
        assert!(why.contains("no engine"), "{why}");
        refused(&|ecu| ecu.rev_limit = 9900.0);
        refused(&|ecu| ecu.limiter_fuel = f32::NAN);
        refused(&|ecu| ecu.intake.plenum_volume = 0.0);
        let why = refused(&|ecu| ecu.cylinders = 3);
        assert!(why.contains("cylinders"), "{why}");
        // The features are the box's, whatever the tune says.
        let mut ecu = before.ecu.clone();
        ecu.model = crate::physics::engine::ecu::EcuModel::PROGRAMMABLE;
        let done = run(&catalogue, &dyno, &before, &[Work::Tune(Box::new(ecu))]).unwrap();
        assert_eq!(done.spec.ecu.model, before.ecu.model);
        let corwin = CarSpec::of(&CarSetup::of_trim(&catalogue, "corwin.4-7").unwrap());
        let tune = Work::Tune(Box::new(corwin.ecu.clone()));
        let why = run(&catalogue, &dyno, &corwin, &[tune]).unwrap_err();
        assert!(why.contains("jets"), "{why}");
    }

    /// The sixties V8's carburettor gives way to the fuel injection conversion; without
    /// injectors (it comes without) the engine has no fuel (it won't start).
    #[test]
    fn injection_needs_injectors() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let corwin = (catalogue.chassis.iter())
            .position(|c| c.name == "Corwin")
            .unwrap();
        let before = CarSpec::of(&CarSetup::factory_in(&catalogue, corwin, 0));
        assert!(before.parts.hardware().injectors.is_none());
        let tuning = shop(ShopKind::named("car"), &["*"]);
        let ecu = Work::Fit {
            slots: vec![vec![slots_of(&catalogue, &before.car, Kind::Ecu)[0]]],
            supply: new(&catalogue, "ecu.efi-8"),
            keep: Vec::new(),
        };
        let at = slots_of(
            &catalogue,
            &before.car,
            Kind::EnginePart(crate::catalogue::INJECTORS),
        );
        let fit = |id: &str| Work::Fit {
            slots: vec![at.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let dry = run(&catalogue, &tuning, &before, std::slice::from_ref(&ecu)).unwrap();
        let hardware = dry.spec.parts.hardware();
        assert!(hardware.injectors.is_none() && hardware.carburettor.is_none());
        let injected = run(
            &catalogue,
            &tuning,
            &before,
            &[fit("injectors.240-cc-min"), ecu],
        )
        .unwrap()
        .spec;
        let hardware = injected.parts.hardware();
        assert_eq!(hardware.injectors.map(|i| i.flow), Some(240.0));
        assert!(hardware.carburettor.is_none());
        // Off again: the ECU stays (the engine won't start).
        let off = Work::Remove { slot: at.clone() };
        let bare = run(&catalogue, &tuning, &injected, &[off]).unwrap();
        assert!(bare.spec.parts.hardware().injectors.is_none());
    }

    #[test]
    fn long_blocks_rims_and_tires_are_other_shops_work() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 0);
        let workshop = shop(ShopKind::named("car"), &["*"]);
        let engine = slots_of(&catalogue, &before.car, Kind::LongBlock);
        let wheel = wheels_of(&catalogue, &before.car)[0].clone();
        let pistons = Work::Fit {
            slots: vec![in_block(&catalogue, &before.car, "pistons.b16.race-forged").0],
            supply: new(&catalogue, "pistons.b16.race-forged"),
            keep: Vec::new(),
        };
        let err = run(&catalogue, &workshop, &before, &[pistons]).unwrap_err();
        assert!(err.contains("engine shop"), "{err}");
        let tire = Work::Fit {
            slots: vec![under(&wheel, &[1])],
            supply: new(&catalogue, "tire.sport"),
            keep: Vec::new(),
        };
        assert!(run(&catalogue, &workshop, &before, &[tire]).is_err());
        // The engine itself, whole, is fine, and it comes out (the car doesn't run then).
        let swap = Work::Fit {
            slots: vec![engine.clone()],
            supply: Supply::Assembly(1),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &workshop, &before, &[swap]).unwrap();
        assert_eq!(done.spec.parts.hardware().name, "B20 2.0 SOHC four");
        let out = Work::Remove { slot: engine };
        let done = run(&catalogue, &workshop, &before, &[out]).unwrap();
        assert_eq!(done.spec.parts.fitted, Fitted::Absent);
        assert!(done.spec.car.find(&catalogue, Kind::LongBlock).is_none());
        let off = done.spec.cargo.iter().chain(&done.held);
        assert!(
            off.clone()
                .any(|item| item.def(&catalogue).kind == Kind::LongBlock)
        );
    }

    /// The path of the car's long block's slot holding `id`'s kind of part, or its cylinder
    /// head's (from the engine's slot down), and the long block's.
    fn in_block(catalogue: &Catalogue, car: &Item, id: &str) -> (Path, Path) {
        let block = slots_of(catalogue, car, Kind::LongBlock);
        let kind = catalogue.defs[usize::from(def(catalogue, id))].kind;
        let inner = path_of(catalogue, item_at(car, &block).unwrap(), kind).unwrap();
        ([block.clone(), inner].concat(), block)
    }

    const ENGINE_SHOP: &[&str] = &[
        "pistons.*",
        "crankshaft.*",
        "connecting-rods.*",
        "camshafts.*",
        "*-series.pistons.*",
        "*-series.crankshaft.*",
        "*-series.connecting-rods.*",
        "*-series.camshafts.*",
        "b-series.block.b16",
        "b-series.block.b20",
    ];

    #[test]
    fn phasers_and_switching_cams_need_overhead_cams() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 0);
        let engines = shop(ShopKind::named("engine"), &["*"]);
        let fit = |catalogue: &Catalogue, id: &str| {
            let (path, _) = in_block(catalogue, &before.car, id);
            Work::Fit {
                slots: vec![path],
                supply: new(catalogue, id),
                keep: Vec::new(),
            }
        };
        for id in ["cam-phasers.intake", "camshafts.switching"] {
            assert!(run(&catalogue, &engines, &before, &[fit(&catalogue, id)]).is_ok());
        }
        // The same block with its cam in the block (pushrods) provides no overhead cams.
        let pushrods = crate::catalogue::changed(&catalogue, |c| {
            for def in &mut c.defs {
                def.provides
                    .retain(|what| what != crate::items::OVERHEAD_CAMS);
            }
        });
        for id in ["cam-phasers.intake", "camshafts.switching"] {
            let err = run(&pushrods, &engines, &before, &[fit(&pushrods, id)]).unwrap_err();
            assert!(err.contains("overhead cams"), "{err}");
        }
        assert!(
            run(
                &pushrods,
                &engines,
                &before,
                &[fit(&pushrods, "camshafts.sport")]
            )
            .is_ok()
        );
    }

    #[test]
    fn an_engine_shop_works_on_long_blocks_only() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let mut before = spec_in(&catalogue, 0);
        // Worn pistons, as the car was.
        let mut condition = crate::saved::Condition::of_parts(
            &catalogue,
            &before.car,
            30.0,
            crate::physics::fuel::Grade::PUMP,
        );
        condition.damage.cylinders[2].piston = 0.6;
        condition.damage.cylinders[0].rod = 0.2;
        condition.put_on(&catalogue, &mut before.car);
        let engines = shop(ShopKind::named("engine"), ENGINE_SHOP);
        let (pistons, _) = in_block(&catalogue, &before.car, "pistons.b16.race-forged");
        let fit = Work::Fit {
            slots: vec![pistons.clone()],
            supply: new(&catalogue, "pistons.b16.race-forged"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &engines, &before, std::slice::from_ref(&fit)).unwrap();
        assert!(
            done.spec.parts.hardware().compression_ratio
                > before.parts.hardware().compression_ratio
        );
        // The new pistons are new, the rods as worn as they were; the old pistons kept their
        // wear, in the trunk or held.
        let now = crate::saved::Condition::of_parts(
            &catalogue,
            &done.spec.car,
            30.0,
            crate::physics::fuel::Grade::PUMP,
        );
        assert_eq!(now.damage.cylinders[2].piston, 0.0);
        assert_eq!(now.damage.cylinders[0].rod, 0.2);
        let old: Vec<&Item> = done.spec.cargo.iter().chain(&done.held).collect();
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].wear, [0.0, 0.0, 0.6]);
        // Nothing but long blocks: no clutch, no bolt-ons.
        let clutch = Work::Fit {
            slots: vec![slots_of(&catalogue, &before.car, Kind::Clutch)],
            supply: new(&catalogue, "clutch.b-series-race"),
            keep: Vec::new(),
        };
        let all = shop(ShopKind::named("engine"), &["*"]);
        assert!(run(&catalogue, &all, &before, &[clutch]).is_err());
        let intake = Work::Fit {
            slots: vec![in_block(&catalogue, &before.car, "intake-manifold.long-runners").0],
            supply: new(&catalogue, "intake-manifold.long-runners"),
            keep: Vec::new(),
        };
        assert!(run(&catalogue, &all, &before, &[intake]).is_err());
        // A new long block goes in, with the old one's insides moved over where it has none
        // (a bare block of another stroke doesn't take its crank: an engine that lacks one).
        let (_, block) = in_block(&catalogue, &before.car, "pistons.b16.race-forged");
        let swap = |id: &str| Work::Fit {
            slots: vec![block.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &engines, &before, &[swap("b-series.block.b16")]).unwrap();
        assert_eq!(done.spec.cargo.len() + done.held.len(), 1);
        let swapped = crate::saved::Condition::of_parts(
            &catalogue,
            &done.spec.car,
            30.0,
            crate::physics::fuel::Grade::PUMP,
        );
        assert_eq!(swapped.damage.cylinders[0].rod, 0.2);
        let bare = run(&catalogue, &engines, &before, &[swap("b-series.block.b20")]).unwrap();
        assert!(!bare.spec.parts.runs());
        let why = crate::items::engine_lacks(&catalogue, &bare.spec.car).unwrap();
        assert!(why.contains("crankshaft"), "{why}");
    }

    /// The path of the engine's exhaust manifold in `spec`'s car.
    fn manifold_at(catalogue: &Catalogue, spec: &CarSpec) -> Path {
        path_of(catalogue, &spec.car, Kind::Manifold).unwrap()
    }

    /// The turbos fitted on `spec`'s manifold, by their ids (empty mounts as "-").
    fn turbos(catalogue: &Catalogue, spec: &CarSpec) -> Vec<String> {
        let manifold = item_at(&spec.car, &manifold_at(catalogue, spec)).unwrap();
        (manifold.def(catalogue).slots.iter().zip(&manifold.slots))
            .filter(|(slot, _)| slot.kind == Kind::Turbo)
            .map(|(_, turbo)| {
                turbo
                    .as_ref()
                    .map_or("-".into(), |t| t.def(catalogue).id.clone())
            })
            .collect()
    }

    const TUNING: &[&str] = &["b-series.*", "r-series.*", "turbo.*", "supercharger.*"];

    #[test]
    fn long_tubes_have_no_mount_for_a_turbo() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 0);
        let tuning = shop(ShopKind::named("car"), TUNING);
        let manifold = manifold_at(&catalogue, &before);
        let headers = Work::Fit {
            slots: vec![manifold.clone()],
            supply: new(&catalogue, "b-series.exhaust-manifold.long-tube"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &tuning, &before, std::slice::from_ref(&headers)).unwrap();
        assert!(turbos(&catalogue, &done.spec).is_empty());
        let long_tubes = "b-series.exhaust-manifold.long-tube";
        assert_eq!(done.spec.parts.manifold().id, long_tubes);
        let carried: Vec<&str> = (done.spec.cargo.iter())
            .map(|item| item.def(&catalogue).id.as_str())
            .collect();
        assert_eq!(carried, ["b-series.exhaust-manifold.cast-4-into-1"]);
        // Nowhere to put a turbo on them; on the turbo manifold, it goes on its mount.
        let mut mount = manifold.clone();
        mount.push(0);
        let turbo = Work::Fit {
            slots: vec![mount],
            supply: new(&catalogue, "turbo.45-mm"),
            keep: Vec::new(),
        };
        assert!(run(&catalogue, &tuning, &before, &[headers, turbo.clone()]).is_err());
        let turbo_manifold = Work::Fit {
            slots: vec![manifold],
            supply: new(&catalogue, "b-series.exhaust-manifold.turbo"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &tuning, &before, &[turbo_manifold, turbo]).unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["turbo.45-mm"]);
        // The B16 has no intercooler or diverter valve from the factory, and a turbo comes
        // alone: neither until they're fitted too.
        use crate::catalogue::{DIVERTER, INTERCOOLER, NO_DIVERTER, NO_INTERCOOLER};
        let charge = |spec: &CarSpec| (spec.parts.chosen[INTERCOOLER], spec.parts.chosen[DIVERTER]);
        assert_eq!(charge(&before), (NO_INTERCOOLER, NO_DIVERTER));
        assert_eq!(charge(&done.spec), (NO_INTERCOOLER, NO_DIVERTER));
        let hardware = done.spec.parts.hardware();
        let turbo = hardware.turbo.as_ref().expect("a turbo");
        assert!(turbo.diverter.is_none() && hardware.intercooler.is_none());
        // With them (the small intercooler) and a sensor for the boost, the tests' turbo engine.
        let mut old = crate::physics::engine::parts::Parts::turbo();
        old.chosen[crate::catalogue::PISTONS] = 0;
        old.exhaust = done.spec.parts.exhaust.clone();
        old.intake = done.spec.parts.intake.clone();
        old.cooling = done.spec.parts.cooling;
        old.fuel_pump = done.spec.parts.fuel_pump;
        let mut kitted = done.spec.parts.clone();
        (kitted.chosen[INTERCOOLER], kitted.chosen[DIVERTER]) = (NO_INTERCOOLER + 1, 0);
        kitted.fit("map-sensor.kit-3-bar");
        assert_eq!(kitted.hardware(), old.hardware());
    }

    #[test]
    fn a_turbo_goes_on_every_mount_alike() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "merrow.r80").unwrap());
        let tuning = shop(ShopKind::named("car"), TUNING);
        let manifold = manifold_at(&catalogue, &before);
        let pair = Work::Fit {
            slots: vec![manifold.clone()],
            supply: new(&catalogue, "r-series.exhaust-manifold.turbo"),
            keep: Vec::new(),
        };
        // With the pair of turbo manifolds on, a mount is either side of it.
        let mut bench = Bench::new(&catalogue, &tuning, &before, &[]);
        bench.work(&pair).unwrap();
        let tree = (&bench.car, &bench.cargo[..], &bench.held[..]);
        let mut first = manifold.clone();
        first.push(0);
        let mounts = mounts(&catalogue, tree, &first);
        assert_eq!(mounts.len(), 2);
        assert!(super::mounts(&catalogue, tree, &manifold).is_empty());
        let both = Work::Fit {
            slots: mounts.clone(),
            supply: new(&catalogue, "turbo.38-mm"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &tuning, &before, &[pair.clone(), both]).unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["turbo.38-mm"; 2]);
        assert_eq!(done.spec.parts.chosen[crate::catalogue::TURBO], 1);
        assert!(done.spec.parts.hardware().turbo.is_some());
        // One side alone, or different turbos either side, won't do.
        let fit = |mount: &Path, id: &str| Work::Fit {
            slots: vec![mount.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let one = run(
            &catalogue,
            &tuning,
            &before,
            &[pair.clone(), fit(&mounts[0], "turbo.38-mm")],
        )
        .unwrap_err();
        assert!(one.contains("every mount"), "{one}");
        let mixed = run(
            &catalogue,
            &tuning,
            &before,
            &[
                pair,
                fit(&mounts[0], "turbo.38-mm"),
                fit(&mounts[1], "turbo.63-mm"),
            ],
        )
        .unwrap_err();
        assert!(mixed.contains("the same"), "{mixed}");
        // The 10-into-1 has one mount, for one big turbo.
        let crossover = Work::Fit {
            slots: vec![manifold.clone()],
            supply: new(&catalogue, "r-series.exhaust-manifold.turbo-crossover"),
            keep: Vec::new(),
        };
        let done = run(
            &catalogue,
            &tuning,
            &before,
            &[crossover, fit(&first, "turbo.63-mm")],
        )
        .unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["turbo.63-mm"]);
    }

    #[test]
    fn turbos_move_to_another_manifold_only_all_together() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "merrow.r80").unwrap());
        let tuning = shop(ShopKind::named("car"), TUNING);
        let manifold = manifold_at(&catalogue, &before);
        let fit = |id: &str, slots: Vec<Path>| Work::Fit {
            slots,
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let mut left = manifold.clone();
        left.push(0);
        let mut right = manifold.clone();
        right.push(1);
        let pair = [
            fit("r-series.exhaust-manifold.turbo", vec![manifold.clone()]),
            fit("turbo.38-mm", vec![left, right]),
        ];
        // From the pair to the 10-into-1: its one mount stays empty, the turbos on the
        // pair taken off.
        let mut works = pair.to_vec();
        works.push(fit(
            "r-series.exhaust-manifold.turbo-crossover",
            vec![manifold.clone()],
        ));
        let done = run(&catalogue, &tuning, &before, &works).unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["-"]);
        let off = (done.spec.cargo.iter().chain(&done.held))
            .find(|item| item.def(&catalogue).id == "r-series.exhaust-manifold.turbo")
            .unwrap();
        assert_eq!(off.fitted(&catalogue, Kind::Turbo).count(), 2);
        // From one pair of turbo manifolds to another alike, they move over.
        let mut works = pair.to_vec();
        works.push(fit("r-series.exhaust-manifold.turbo", vec![manifold]));
        let done = run(&catalogue, &tuning, &before, &works).unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["turbo.38-mm"; 2]);
    }

    /// A turbo manifold swapped for long tubes: the turbo can't move over (it stays on the
    /// old one), the lambda sensor does; without the sensor nothing moves (the window then
    /// greys "Move what's on it over"). Onto another turbo manifold both move. "Take everything off it" (the old one off first,
    /// then the new one in) leaves the turbo on the old manifold in the trunk or held,
    /// and the new one bare.
    #[test]
    fn what_moves_over_onto_a_new_manifold_and_what_comes_off() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let tuning = shop(ShopKind::named("car"), TUNING);
        let manifold = manifold_at(&catalogue, &spec_in(&catalogue, 0));
        let mut mount = manifold.clone();
        mount.push(0);
        let fit = |slot: &Path, id: &str| Work::Fit {
            slots: vec![slot.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let turbo = [
            fit(&manifold, "b-series.exhaust-manifold.turbo"),
            fit(&mount, "turbo.45-mm"),
        ];
        let before = run(&catalogue, &tuning, &spec_in(&catalogue, 0), &turbo)
            .unwrap()
            .spec;
        let part = |id: &str| Item::new(&catalogue, usize::from(def(&catalogue, id)), 0);
        let ids = |items: &[Item]| -> Vec<String> {
            (items.iter())
                .map(|item| item.def(&catalogue).id.clone())
                .collect()
        };
        // Onto long tubes the turbo stays behind; the lambda sensor moves.
        let tubes = part("b-series.exhaust-manifold.long-tube");
        let (moved, left) = moves_over(
            &catalogue,
            &before.car,
            &manifold,
            &tubes,
            &tuning.kind,
            &[],
        )
        .unwrap();
        assert_eq!(ids(&moved), ["lambda-sensor.narrowband"]);
        assert_eq!(ids(&left), ["turbo.45-mm"]);
        // Without the sensor nothing moves.
        let mut bare = before.car.clone();
        let on = item_mut(&mut bare, &manifold).unwrap();
        let slots = on.def(&catalogue).slots.clone();
        for (slot, item) in slots.iter().zip(&mut on.slots) {
            if slot.kind != Kind::Turbo {
                *item = None;
            }
        }
        let (moved, left) =
            moves_over(&catalogue, &bare, &manifold, &tubes, &tuning.kind, &[]).unwrap();
        assert!(moved.is_empty(), "{:?}", ids(&moved));
        assert_eq!(ids(&left), ["turbo.45-mm"]);
        let other = part("b-series.exhaust-manifold.turbo");
        let (moved, left) = moves_over(
            &catalogue,
            &before.car,
            &manifold,
            &other,
            &tuning.kind,
            &[],
        )
        .unwrap();
        assert_eq!(ids(&moved), ["turbo.45-mm", "lambda-sensor.narrowband"]);
        assert!(left.is_empty());
        // Everything off: onto another turbo manifold too, the turbo stays on the old one.
        let off = [
            Work::Remove {
                slot: manifold.clone(),
            },
            fit(&manifold, "b-series.exhaust-manifold.turbo"),
        ];
        let done = run(&catalogue, &tuning, &before, &off).unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["-"]);
        let old = (done.spec.cargo.iter().chain(&done.held))
            .find(|item| item.def(&catalogue).id == "b-series.exhaust-manifold.turbo")
            .expect("the old manifold comes off");
        assert_eq!(
            ids(&old
                .fitted(&catalogue, Kind::Turbo)
                .cloned()
                .collect::<Vec<_>>()),
            ["turbo.45-mm"]
        );
    }

    #[test]
    fn a_turbo_and_a_supercharger_dont_go_together() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 0);
        let tuning = shop(ShopKind::named("car"), TUNING);
        let manifold = manifold_at(&catalogue, &before);
        let mut mount = manifold.clone();
        mount.push(0);
        let charger = slots_of(
            &catalogue,
            &before.car,
            Kind::EnginePart(crate::catalogue::SUPERCHARGER),
        );
        let works = [
            Work::Fit {
                slots: vec![manifold],
                supply: new(&catalogue, "b-series.exhaust-manifold.turbo"),
                keep: Vec::new(),
            },
            Work::Fit {
                slots: vec![mount],
                supply: new(&catalogue, "turbo.38-mm"),
                keep: Vec::new(),
            },
            Work::Fit {
                slots: vec![charger],
                supply: new(&catalogue, "supercharger.centrifugal-supercharger"),
                keep: Vec::new(),
            },
        ];
        assert!(run(&catalogue, &tuning, &before, &works[..2]).is_ok());
        let err = run(&catalogue, &tuning, &before, &works).unwrap_err();
        assert!(err.contains("supercharger"), "{err}");
    }

    #[test]
    fn a_manifold_fits_only_its_engine_family() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "merrow.r80").unwrap());
        let tuning = shop(ShopKind::named("car"), TUNING);
        let manifold = manifold_at(&catalogue, &before);
        let fit = |id: &str| Work::Fit {
            slots: vec![manifold.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let err = run(
            &catalogue,
            &tuning,
            &before,
            &[fit("b-series.exhaust-manifold.cast-4-into-1")],
        )
        .unwrap_err();
        assert!(err.contains("R80"), "{err}");
        let done = run(
            &catalogue,
            &tuning,
            &before,
            &[fit("r-series.exhaust-manifold.long-tube")],
        )
        .unwrap();
        let long_tubes = "r-series.exhaust-manifold.long-tube";
        assert_eq!(done.spec.parts.manifold().id, long_tubes);
        // What the shop offers for the slot is only the family's.
        let slot = slot_at(&catalogue, &before.car, &manifold).unwrap();
        let b_stock = &catalogue.defs
            [usize::from(def(&catalogue, "b-series.exhaust-manifold.cast-4-into-1"))];
        let r_stock =
            &catalogue.defs[usize::from(def(&catalogue, "r-series.exhaust-manifold.cast"))];
        assert!(!slot.takes(b_stock) && slot.takes(r_stock));
    }

    #[test]
    fn a_rebored_block_takes_pistons_of_its_size() {
        let catalogue = builtin();
        let before = spec(0);
        let engines = shop(ShopKind::named("engine"), ENGINE_SHOP);
        let (pistons, block) = in_block(&catalogue, &before.car, "b-series.pistons.b16");
        let rebore = Work::Rebore {
            at: block.clone(),
            size: 2,
        };
        // Bored alone, the stock pistons don't fit any more: the engine doesn't run.
        let bored = run(&catalogue, &engines, &before, std::slice::from_ref(&rebore)).unwrap();
        assert!(!bored.spec.parts.runs());
        let err = crate::items::engine_lacks(&catalogue, &bored.spec.car).unwrap();
        assert!(err.contains("+0.50 mm"), "{err}");
        let oversize = Work::Fit {
            slots: vec![pistons.clone()],
            supply: Supply::Part {
                def: def(&catalogue, "b-series.pistons.b16"),
                variant: 2,
                paint: 0,
            },
            keep: Vec::new(),
        };
        let done = run(&catalogue, &engines, &before, &[rebore.clone(), oversize]).unwrap();
        let (was, now) = (before.parts.hardware(), done.spec.parts.hardware());
        assert!((now.bore - was.bore - 0.5e-3).abs() < 1e-6);
        assert!(now.displacement() > was.displacement());
        assert_eq!(done.spec.parts.bore, 2);
        assert_ne!(
            crate::physics::engine::maps::fingerprint(&now),
            crate::physics::engine::maps::fingerprint(&was)
        );
        // Never smaller again, nor anywhere but an engine shop.
        let back = Work::Rebore { at: block, size: 1 };
        assert!(run(&catalogue, &engines, &done.spec, &[back]).is_err());
        let workshop = shop(ShopKind::named("car"), &["*"]);
        assert!(run(&catalogue, &workshop, &before, &[rebore]).is_err());
        // Rebores go over the wire.
        let work = Work::Rebore {
            at: vec![HELD, 0, 0],
            size: 3,
        };
        assert_eq!(decode::<Work>(&encode(&work)), Some(work));
    }

    /// A charge pipe that came off its joints is put back on them at a workshop, and only one that did.
    #[test]
    fn a_charge_pipe_that_came_off_is_put_back() {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "pipit.1-6-r4").unwrap();
        let mut before = CarSpec::of(&setup);
        let kind = Kind::Piping(crate::physics::exhaust::Stage::Hot);
        let at = path_of(&catalogue, &before.car, kind).unwrap();
        let back = Work::PutBack { at: at.clone() };
        let workshop = shop(ShopKind::named("car"), &["*"]);
        let why = run(&catalogue, &workshop, &before, std::slice::from_ref(&back)).unwrap_err();
        assert_eq!(why, "That hasn't come off");
        let mut condition = crate::saved::Condition::of_parts(
            &catalogue,
            &before.car,
            30.0,
            crate::physics::fuel::Grade::PUMP,
        );
        condition.damage.popped[0] = 1.0;
        condition.put_on(&catalogue, &mut before.car);
        assert!(came_off(&catalogue, item_at(&before.car, &at).unwrap()));
        let paint = shop(ShopKind::Paint, &["*"]);
        assert!(run(&catalogue, &paint, &before, std::slice::from_ref(&back)).is_err());
        let done = run(&catalogue, &workshop, &before, std::slice::from_ref(&back)).unwrap();
        assert!(!came_off(&catalogue, item_at(&done.spec.car, &at).unwrap()));
        let after = crate::saved::Condition::of_parts(
            &catalogue,
            &done.spec.car,
            30.0,
            crate::physics::fuel::Grade::PUMP,
        );
        assert_eq!(after.damage.popped, [0.0; 2]);
        assert_eq!(decode::<Work>(&encode(&back)), Some(back));
    }

    /// A stroker crank goes in with new rods of the old ones' kind (as the window asks):
    /// the old pistons, with their wear, move onto the new rods; the old crank and rods go
    /// into the trunk. Alone it leaves the block without rods: an engine that doesn't run.
    #[test]
    fn a_crank_swap_ends_with_matching_rods_and_the_old_pistons_on_them() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let mut before = spec_in(&catalogue, 0);
        let mut condition = crate::saved::Condition::of_parts(
            &catalogue,
            &before.car,
            30.0,
            crate::physics::fuel::Grade::PUMP,
        );
        condition.damage.cylinders[1].piston = 0.3;
        condition.put_on(&catalogue, &mut before.car);
        let engines = shop(ShopKind::named("engine"), ENGINE_SHOP);
        let (crank, _) = in_block(&catalogue, &before.car, "crankshaft.b16.stroker");
        let rods = under(&crank, &[0]);
        let stroker = Work::Fit {
            slots: vec![crank.clone()],
            supply: new(&catalogue, "crankshaft.b16.stroker"),
            keep: Vec::new(),
        };
        let alone = run(
            &catalogue,
            &engines,
            &before,
            std::slice::from_ref(&stroker),
        )
        .unwrap();
        assert!(!alone.spec.parts.runs());
        let with_rods = Work::Fit {
            slots: vec![rods.clone()],
            supply: new(&catalogue, "connecting-rods.b16.stroker.cast"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &engines, &before, &[stroker, with_rods]).unwrap();
        let car = &done.spec.car;
        let id = |path: &[u8]| item_at(car, path).unwrap().def(&catalogue).id.clone();
        assert_eq!(id(&crank), "crankshaft.b16.stroker");
        assert_eq!(id(&rods), "connecting-rods.b16.stroker.cast");
        assert_eq!(id(&under(&rods, &[0])), "b-series.pistons.b16");
        let now = crate::saved::Condition::of_parts(
            &catalogue,
            car,
            30.0,
            crate::physics::fuel::Grade::PUMP,
        );
        assert_eq!(now.damage.cylinders[1].piston, 0.3);
        // The old crank with its rods (no pistons) off.
        let off: Vec<&Item> = done.spec.cargo.iter().chain(&done.held).collect();
        assert_eq!(off.len(), 1);
        assert_eq!(off[0].def(&catalogue).id, "b-series.crankshaft.b16");
        assert!(off[0].slots[0].as_ref().unwrap().slots[0].is_none());
        let (was, stroked) = (before.parts.hardware(), done.spec.parts.hardware());
        assert!(stroked.stroke > was.stroke && stroked.rod_length < was.rod_length);
    }

    /// Pistons not made for the block, anywhere under it, keep the engine from running
    /// (the tree reads): another engine's, or another bore size's.
    #[test]
    fn pistons_of_another_engine_or_size_keep_it_from_running() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 0);
        assert!(before.car.fine(&catalogue));
        let (pistons, _) = in_block(&catalogue, &before.car, "b-series.pistons.b16");
        let with = |id: &str, variant: usize| {
            let mut car = before.car.clone();
            let mut item = Item::new(&catalogue, usize::from(def(&catalogue, id)), 0);
            item.variant = variant;
            *slot_mut(&mut car, &pistons).unwrap() = Some(item);
            car
        };
        let runs = |car: &Item| {
            assert!(car.fine(&catalogue));
            car.resolve(&catalogue).unwrap().1.runs()
        };
        assert!(runs(&with("pistons.b16.race-forged", 0)));
        assert!(!runs(&with("pistons.b20.race-forged", 0)));
        assert!(!runs(&with("pistons.b16.race-forged", 1)));
        let why = bores_mismatch(&catalogue, &with("b-series.pistons.b20", 0)).unwrap();
        assert!(why.contains("another engine"), "{why}");
    }

    #[test]
    fn an_engine_kept_at_the_engine_shop_is_worked_on_and_swapped_in() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 0);
        let engines = shop(ShopKind::named("engine"), ENGINE_SHOP);
        // The B20 engine kept there, its rods worn.
        let mut kept = catalogue.assemblies[1].item.clone();
        let (rods, block) = in_block(&catalogue, &before.car, "b-series.connecting-rods.b16");
        item_mut(&mut kept, &rods[block.len()..]).unwrap().wear = vec![0.5; 4];
        let (pistons, _) = in_block(&catalogue, &before.car, "pistons.b16.race-forged");
        let at_held = |path: &Path| {
            let mut held = vec![HELD, 0];
            held.extend_from_slice(&path[block.len()..]);
            held
        };
        // Race cams into it, as it lies there.
        let (cams, _) = in_block(&catalogue, &before.car, "camshafts.race");
        let mut bench = Bench::new(&catalogue, &engines, &before, std::slice::from_ref(&kept));
        bench
            .work(&Work::Fit {
                slots: vec![at_held(&cams)],
                supply: new(&catalogue, "camshafts.race"),
                keep: Vec::new(),
            })
            .unwrap();
        // Its pistons can come out (a loose engine may lack them).
        bench
            .work(&Work::Remove {
                slot: at_held(&pistons),
            })
            .unwrap();
        bench
            .work(&Work::Fit {
                slots: vec![at_held(&pistons)],
                supply: new(&catalogue, "pistons.b20.high-compression-cast"),
                keep: Vec::new(),
            })
            .unwrap();
        // Then swapped in: the car's engine is kept here instead.
        let engine = slots_of(&catalogue, &before.car, Kind::LongBlock);
        bench
            .work(&Work::Fit {
                slots: vec![engine],
                supply: Supply::Held(0),
                keep: Vec::new(),
            })
            .unwrap();
        let done = bench.finish().unwrap();
        assert!(
            done.spec
                .parts
                .hardware()
                .name
                .contains("B-series four 2.0")
        );
        let held: Vec<Kind> = done.held.iter().map(|i| i.def(&catalogue).kind).collect();
        assert!(held.contains(&Kind::LongBlock), "{held:?}");
        let now = crate::saved::Condition::of_parts(
            &catalogue,
            &done.spec.car,
            30.0,
            crate::physics::fuel::Grade::PUMP,
        );
        assert_eq!(now.damage.cylinders[3].rod, 0.5);
        // A third engine isn't kept there.
        let two = [kept.clone(), kept.clone(), kept];
        let mut bench = Bench::new(&catalogue, &engines, &before, &two);
        bench
            .work(&Work::Fit {
                slots: vec![at_held(&cams)],
                supply: new(&catalogue, "camshafts.race"),
                keep: Vec::new(),
            })
            .unwrap();
        assert!(bench.finish().is_err());
    }

    /// The roadster as it leaves the factory, and engine mounts for it with the factory
    /// engine `code` on them (whatever fits; without a gearbox on its bellhousing).
    fn roadster_with(code: &str) -> (CarSpec, Item) {
        let catalogue = with_every_variant();
        let merrow = catalogue.find_chassis("Merrow").unwrap();
        let before = CarSpec::of(&CarSetup::factory_in(&catalogue, merrow, 0));
        let (family, _) = catalogue.find_engine(code).unwrap();
        // The roadster's mounts for the family (named by its pattern, or by the family
        // where families share one).
        let mounts = (catalogue.defs.iter())
            .position(|d| d.id.starts_with("merrow.") && d.does == Does::EngineMounts { family })
            .expect("mounts for it");
        let id = format!("engine.{}", code.to_lowercase());
        let mut engine = match catalogue.assemblies.iter().find(|a| a.id == id) {
            Some(assembly) => assembly.item.clone(),
            // No car has it from the factory yet: as the factory builds it, assembled into
            // the roadster with a gearbox of its pattern.
            None => {
                let mut build = before.build.clone();
                build.gearbox = (catalogue.gearboxes.iter())
                    .position(|g| g.bellhousing == catalogue.families[family].bellhousing)
                    .expect("a gearbox for it");
                let parts = crate::physics::engine::parts::Parts::factory_in(&catalogue, code);
                let parts = build.install(parts.unwrap()).unwrap();
                let mut car = before.car.clone();
                let front =
                    crate::items::find_mut(&catalogue, &mut car, Kind::FrontSubframe).unwrap();
                front.slots[0] = Some(Item::new(&catalogue, mounts, 0));
                let car = crate::items::assemble(&catalogue, Some(&car), &build, &parts).unwrap();
                car.find(&catalogue, Kind::LongBlock).unwrap().clone()
            }
        };
        let bellhousing = (engine.def(&catalogue).slots.iter())
            .position(|slot| slot.kind == Kind::Gearbox)
            .unwrap();
        engine.slots[bellhousing] = None;
        let mut mounts = Item::new(&catalogue, mounts, 0);
        mounts.slots[0] = Some(engine);
        (before, mounts)
    }

    /// The hatch takes a K on K engine mounts at a car workshop, the engine's own transverse
    /// gearbox coming with it and the B with its gearbox coming off on the old mounts; the
    /// roadster keeps its own gearbox, the K's transverse one staying out.
    #[test]
    fn a_k_goes_into_the_hatch_on_its_engine_mounts() {
        use crate::physics::drivetrain::Drive;
        let catalogue = with_every_variant();
        let shops = crate::shops::listed();
        // What the tuning shop sells, fitted as a car workshop fits it once bought.
        let bastei = shops.iter().find(|s| s.name == "Tuning Bastei").unwrap();
        let tuning = &Shop {
            kind: ShopKind::named("car"),
            ..bastei.clone()
        };
        let before = spec_in(&catalogue, 0);
        let mounts = slots_of(&catalogue, &before.car, Kind::EngineMounts);
        let k20 = (catalogue.assemblies.iter())
            .position(|a| a.id == "engine.k20")
            .unwrap() as u16;
        let engine = Work::Fit {
            slots: vec![under(&mounts, &[0])],
            supply: Supply::Assembly(k20),
            keep: Vec::new(),
        };
        // The K doesn't go on the B's mounts.
        assert!(run(&catalogue, tuning, &before, std::slice::from_ref(&engine)).is_err());
        let k_mounts = Work::Fit {
            slots: vec![mounts.clone()],
            supply: new(&catalogue, "vireo.engine-mounts.k-series"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, tuning, &before, &[k_mounts, engine]).unwrap();
        assert_eq!(done.spec.parts.hardware().name, "K20 2.0 DOHC four");
        assert!(done.spec.build.gearbox().name.starts_with("K "));
        let line = crate::items::driveline(&catalogue, &done.spec.car);
        assert_eq!(line.drive, Drive::Front);
        let off: Vec<&str> = (done.spec.cargo.iter().chain(&done.held))
            .map(|item| item.def(&catalogue).id.as_str())
            .collect();
        assert!(off.contains(&"vireo.engine-mounts.b-series"), "{off:?}");
        // The roadster's inline gearbox stays: a K with its transverse one doesn't go in.
        let (merrow, _) = roadster_with("K20");
        let mounts = slots_of(&catalogue, &merrow.car, Kind::EngineMounts);
        let with_box = [
            Work::Fit {
                slots: vec![mounts.clone()],
                supply: new(&catalogue, "merrow.engine-mounts.k-series"),
                keep: Vec::new(),
            },
            Work::Fit {
                slots: vec![under(&mounts, &[0])],
                supply: Supply::Assembly(k20),
                keep: Vec::new(),
            },
        ];
        let gearbox = merrow.car.find(&catalogue, Kind::Gearbox).unwrap().clone();
        let done = run(&catalogue, tuning, &merrow, &with_box).unwrap();
        assert_eq!(
            done.spec.car.find_all(&catalogue, Kind::Gearbox),
            [&gearbox]
        );
        let off: Vec<&str> = (done.spec.cargo.iter().chain(&done.held))
            .map(|item| item.def(&catalogue).id.as_str())
            .collect();
        assert!(off.contains(&"gearbox.k-5-speed-transverse"), "{off:?}");
        // Two gearboxes fitted on purpose are still refused.
        let block_at = under(&mounts, &[0]);
        let block = item_at(&done.spec.car, &block_at).unwrap();
        let bellhousing = path_of(&catalogue, block, Kind::Gearbox).unwrap();
        let k_box = Work::Fit {
            slots: vec![under(&block_at, &bellhousing)],
            supply: new(&catalogue, "gearbox.k-5-speed-transverse"),
            keep: Vec::new(),
        };
        let any = shop(ShopKind::named("car"), &["*"]);
        let why = run(&catalogue, &any, &done.spec, &[k_box]).unwrap_err();
        assert!(why.contains("One gearbox"), "{why}");
    }
    /// Why nothing drives the wheels of the car a bench's works made (which it made all the
    /// same: a gearbox that doesn't bolt only keeps it from driving).
    fn undriven(catalogue: &Catalogue, done: Result<Done, String>) -> String {
        let done = done.unwrap();
        let line = crate::items::driveline(catalogue, &done.spec.car);
        assert!(!line.driven);
        line.problem.unwrap()
    }

    #[test]
    fn a_b_doesnt_bolt_to_the_roadsters_gearbox() {
        let catalogue = with_every_variant();
        let (before, b16) = roadster_with("B16");
        let engine = slots_of(&catalogue, &before.car, Kind::EngineMounts);
        let after = with_fitted(
            &catalogue,
            &before.car,
            &engine,
            b16.clone(),
            &ShopKind::named("engine"),
            &[],
        )
        .unwrap();
        let why = crate::items::drivetrain_misfit(&catalogue, &after).unwrap();
        assert!(why.contains("doesn't bolt"), "{why}");
        let engines = shop(ShopKind::named("engine"), &[]);
        let mut bench = Bench::new(&catalogue, &engines, &before, std::slice::from_ref(&b16));
        bench
            .work(&Work::Fit {
                slots: vec![engine],
                supply: Supply::Held(0),
                keep: Vec::new(),
            })
            .unwrap();
        assert_eq!(undriven(&catalogue, bench.finish()), why);
    }

    /// A D or H series engine doesn't bolt to the roadster's gearbox, but goes in with the two families' own inline gearbox in its place,
    /// driving the rear wheels through the roadster's prop shaft and limited slip.
    #[test]
    fn a_d_or_h_goes_into_the_roadster_with_its_own_gearbox() {
        use crate::physics::drivetrain::Drive;
        let catalogue = with_every_variant();
        let tuning = shop(
            ShopKind::named("car"),
            &["merrow.engine-mounts.*", "gearbox.*"],
        );
        for code in ["D23T", "H50"] {
            let (before, engine) = roadster_with(code);
            let held = std::slice::from_ref(&engine);
            let swap = Work::Fit {
                slots: vec![slots_of(&catalogue, &before.car, Kind::EngineMounts)],
                supply: Supply::Held(0),
                keep: Vec::new(),
            };
            let gearbox = Work::Fit {
                slots: vec![slots_of(&catalogue, &before.car, Kind::Gearbox)],
                supply: new(&catalogue, "gearbox.6-speed-inline-h-d-pattern"),
                keep: Vec::new(),
            };
            let at = |works: &[Work]| {
                let mut bench = Bench::new(&catalogue, &tuning, &before, held);
                for work in works {
                    bench.work(work)?;
                }
                bench.finish()
            };
            let why = undriven(&catalogue, at(std::slice::from_ref(&swap)));
            assert!(why.contains("doesn't bolt"), "{code}: {why}");
            let done = at(&[swap, gearbox]).unwrap();
            let block = done.spec.car.find(&catalogue, Kind::LongBlock).unwrap();
            let id = format!("{}-series.block.{}", &code[..1], code).to_lowercase();
            assert_eq!(block.def(&catalogue).id, id);
            assert_eq!(
                done.spec.build.gearbox().name,
                "6-speed (inline, H/D pattern)"
            );
            assert_eq!(
                crate::items::drivetrain_misfit(&catalogue, &done.spec.car),
                None
            );
            let line = crate::items::driveline(&catalogue, &done.spec.car);
            assert_eq!(line.drive, Drive::Rear);
        }
    }

    /// The place of the assembly `id` in the catalogue, as a supply.
    fn assembly(catalogue: &Catalogue, id: &str) -> Supply {
        Supply::Assembly(
            catalogue
                .assemblies
                .iter()
                .position(|a| a.id == id)
                .unwrap() as u16,
        )
    }

    /// The repo's shop `name` (`assets/shops.cfg`).
    fn named(name: &str) -> Shop {
        let shops = crate::shops::listed();
        shops.into_iter().find(|shop| shop.name == name).unwrap()
    }

    /// `works` done at `shop` on `spec` with `held` held there: the car, and what's held
    /// after (nothing thrown away).
    fn at_shop(
        catalogue: &Shared,
        shop: &Shop,
        (spec, held): (&CarSpec, &[Item]),
        works: &[Work],
    ) -> (CarSpec, Vec<Item>) {
        let mut bench = Bench::new(catalogue, shop, spec, held);
        for work in works {
            bench
                .work(work)
                .unwrap_or_else(|why| panic!("{work:?}: {why}"));
        }
        let done = bench.finish().unwrap();
        assert!(done.thrown.is_empty(), "{:?}", done.thrown);
        (done.spec, done.held)
    }

    /// The ids of what's in the trunk and held.
    fn off_ids<'c>(catalogue: &'c Catalogue, spec: &CarSpec, held: &[Item]) -> Vec<&'c str> {
        (spec.cargo.iter().chain(held))
            .map(|item| item.def(catalogue).id.as_str())
            .collect()
    }

    /// How fast (m/s) `spec`'s car goes after 6 s floored from a standstill on a flat
    /// road, its engine running and connected to the wheels (maps baked as the server
    /// would).
    fn pulls_away(spec: &CarSpec) -> f32 {
        let setup = spec.setup();
        assert!(setup.engine.parts.runs(), "the engine doesn't run");
        assert!(setup.engine.connected, "the engine turns no wheels");
        let terrain = crate::terrain::Terrain::flat();
        let mut car = crate::car::Car::spawn_at(setup, &terrain, 0.0, -400.0, 0.0);
        car.warm_tires();
        car.parking_brake = false;
        car.drivetrain.automatic = true;
        car.drivetrain.shift_to(&car.setup.engine, 1);
        car.controls.throttle = 1.0;
        for _ in 0..(6.0 / crate::sim::STEP) as usize {
            crate::sim::step_car(&mut car, &terrain, crate::sim::STEP);
        }
        car.forward_speed().abs()
    }

    /// The place of Gerach's shop `name` in its list (`assets/shops.cfg`), as
    /// `Dest::Ship` takes it.
    fn place_of(name: &str) -> u16 {
        let shops = crate::shops::listed();
        shops.iter().position(|shop| shop.name == name).unwrap() as u16
    }

    /// `supplies` bought at the tuning shop `tuning` and shipped to the shop at `to` (its
    /// place in Gerach's list): the parts that go there, in order. The car stays as it is.
    fn bought(
        catalogue: &Shared,
        tuning: &Shop,
        spec: &CarSpec,
        supplies: &[Supply],
        to: u16,
    ) -> Vec<Item> {
        let mut bench = Bench::new(catalogue, tuning, spec, &[]);
        for supply in supplies {
            let buy = Work::Buy {
                supply: supply.clone(),
                to: Dest::Ship(to),
            };
            bench
                .work(&buy)
                .unwrap_or_else(|why| panic!("{buy:?}: {why}"));
        }
        let done = bench.finish().unwrap();
        assert_eq!(done.spec, *spec);
        assert!(done.held.is_empty());
        assert!(done.shipped.iter().all(|(at, _)| *at == to));
        done.shipped.into_iter().map(|(_, part)| part).collect()
    }

    /// The K20R into the Bothy 2.4 AWD, bought at the tuning shop south of Gerach and
    /// shipped to the car workshop in Reckendorf: the window offers keeping the car's AWD
    /// gearbox (it bolts to the K20R: both K series) and keeps it by default; kept, the
    /// prop shaft is still turned and all four wheels drive, the K20R's own gearbox going
    /// into the trunk or held. Taking the engine's own leaves the prop shaft nothing to
    /// turn (front drive only).
    #[test]
    fn a_k20r_goes_into_the_awd_bothy_keeping_its_gearbox() {
        use crate::physics::drivetrain::Drive;
        let catalogue = builtin();
        let (tuning, workshop) = (
            named("Motorteile am Feldrand"),
            named("Werkstatt Knockäcker"),
        );
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "bothy.2-4-awd").unwrap());
        let awd = before.car.find(&catalogue, Kind::Gearbox).unwrap().clone();
        let engine = under(&slots_of(&catalogue, &before.car, Kind::EngineMounts), &[0]);
        let k20r = assembly(&catalogue, "engine.k20r");
        let Supply::Assembly(a) = k20r else {
            unreachable!()
        };
        let shipped = bought(
            &catalogue,
            &tuning,
            &before,
            &[k20r],
            place_of(&workshop.name),
        );
        let part = catalogue.assemblies[usize::from(a)].item.clone();
        assert_eq!(shipped, std::slice::from_ref(&part));
        let offered = choices(
            &catalogue,
            &before.car,
            &engine,
            &part,
            &ShopKind::named("car"),
        );
        let gearbox = (part.def(&catalogue).slots.iter())
            .position(|slot| slot.kind == Kind::Gearbox)
            .unwrap() as u8;
        assert!(offered.contains(&(gearbox, true)), "{offered:?}");
        let swap = |keep: Vec<u8>| Work::Fit {
            slots: vec![engine.clone()],
            supply: Supply::Held(0),
            keep,
        };
        // The engine's own: front drive only, once shafts for it are in (the all-wheel drive's go
        // into a transfer case).
        let own = [swap(Vec::new())];
        let (bare, _) = at_shop(&catalogue, &workshop, (&before, &shipped), &own);
        assert!(!crate::items::driveline(&catalogue, &bare.car).driven);
        let (shafts, names) = drive_set(&catalogue, &workshop, &bare.car);
        assert_eq!(names, ["pair of front drive shafts"]);
        let own = [own.to_vec(), shafts].concat();
        let (own, _) = at_shop(&catalogue, &workshop, (&before, &shipped), &own);
        let line = crate::items::driveline(&catalogue, &own.car);
        assert_eq!(line.drive, Drive::Front);
        assert!(line.problem.unwrap().contains("nothing to turn it"));
        // The car's kept.
        let kept = [swap(vec![gearbox])];
        let (spec, there) = at_shop(&catalogue, &workshop, (&before, &shipped), &kept);
        assert_eq!(spec.car.find(&catalogue, Kind::Gearbox), Some(&awd));
        let block = spec.car.find(&catalogue, Kind::LongBlock).unwrap();
        assert_eq!(block.def(&catalogue).id, "k-series.block.k20r");
        let off = off_ids(&catalogue, &spec, &there);
        assert!(off.contains(&"k-series.block.k24"), "{off:?}");
        assert!(
            (spec.cargo.iter().chain(&there))
                .any(|item| item.def(&catalogue).kind == Kind::Gearbox
                    && item.def(&catalogue).id != awd.def(&catalogue).id),
            "{off:?}"
        );
        let line = crate::items::driveline(&catalogue, &spec.car);
        assert!(line.driven, "{:?}", line.problem);
        assert_eq!(line.drive, Drive::All { front: 1.0 });
        // Nothing of the old engine's to keep where there's nothing: refused.
        let wrong = swap(vec![gearbox, gearbox]);
        let mut bench = Bench::new(&catalogue, &workshop, &before, &shipped);
        assert!(bench.work(&wrong).is_err());
        // The K20R's ECU, new there; it drives all four.
        let ecu = slots_of(&catalogue, &spec.car, Kind::Ecu);
        let k_ecu = Work::Fit {
            slots: vec![ecu],
            supply: new(&catalogue, "ecu.k20r"),
            keep: Vec::new(),
        };
        let (spec, _) = at_shop(&catalogue, &workshop, (&spec, &there), &[k_ecu]);
        assert_eq!(spec.parts.hardware().name, "K20R 2.0 DOHC four");
        let speed = pulls_away(&spec);
        println!("the Bothy AWD with a K20R: {speed:.1} m/s after 6 s");
        assert!(speed > 15.0, "{speed}");
    }

    /// The swaps the shops seem to offer (engine mounts for the family are made for the
    /// chassis' bay) that give no car that drives: the chassis, the family's mounts (the
    /// end of their id) and why. Known gaps for the user to decide (`docs/backlog.md`);
    /// `every_swap_drives` fails if one drives or a new one appears.
    const IMPOSSIBLE: &[(&str, &str, &str)] = &[
        ("Vireo", "n-series", ACROSS),
        ("Merrow", "b-series", ALONG),
        ("Tessel", "d-series", ACROSS),
        ("Tessel", "h-series", ACROSS),
        ("Tessel", "f-series", ACROSS),
        ("Tessel", "n-series", ACROSS),
        ("Aldine", "d-series", ACROSS),
        ("Aldine", "h-series", ACROSS),
        ("Aldine", "f-series", ACROSS),
        ("Aldine", "n-series", ACROSS),
        ("Bothy", "d-series", ACROSS),
        ("Bothy", "h-series", ACROSS),
        ("Bothy", "f-series", ACROSS),
        ("Bothy", "n-series", ACROSS),
        ("Harlow", "b-series", ALONG),
        ("Corwin", "b-series", ALONG),
        ("Skerry", "b-series", TRANSAXLE),
        ("Skerry", "d-series", TRANSAXLE),
        ("Skerry", "h-series", TRANSAXLE),
        ("Skerry", "f-series", TRANSAXLE),
        ("Skerry", "n-series", TRANSAXLE),
        ("Linnet", "b-series", ALONG),
        ("Merrow", "t-series", T_ALONG),
        ("Harlow", "t-series", T_ALONG),
        ("Corwin", "t-series", T_ALONG),
        ("Linnet", "t-series", T_ALONG),
        ("Skerry", "t-series", TRANSAXLE),
        ("Merrow", "k-series", K_ALONG),
        ("Harlow", "k-series", K_ALONG),
        ("Corwin", "k-series", K_ALONG),
        ("Linnet", "k-series", K_ALONG),
        ("Pipit", "n-series", ACROSS),
        ("Merrow", "s-series", S_PATTERN),
        ("Aldine", "s-series", S_PATTERN),
        ("Bothy", "s-series", S_PATTERN),
        ("Harlow", "s-series", S_PATTERN),
        ("Corwin", "s-series", S_PATTERN),
        ("Linnet", "s-series", S_PATTERN),
    ];
    /// A family whose gearboxes are all inline (D, H, F, N) in a transverse bay: none
    /// goes on its bellhousing across the car, and the shell has no slot for an inline one.
    const ACROSS: &str = "no transverse gearbox of its pattern";
    /// The B series lying along the car: its gearboxes are all transverse (they drive
    /// nothing there).
    const ALONG: &str = "no inline gearbox of the B pattern";
    /// The T series likewise: both its gearboxes are transverse.
    const T_ALONG: &str = "no inline gearbox of the T pattern";
    /// The K series likewise: its gearboxes are transverse ones and the Skerry's
    /// transaxles, and the inline gearboxes are of other patterns (no adapter plate joins
    /// them: `docs/backlog.md`).
    const K_ALONG: &str = "no inline gearbox of the K pattern";
    /// The S series' only gearbox is the Shrike's transaxle (across a front bay the flat six
    /// is too long besides).
    const S_PATTERN: &str = "no gearbox of the S pattern but the Shrike's transaxle";
    /// The Skerry's slot takes a transaxle; both are of the K pattern.
    const TRANSAXLE: &str = "no transaxle but the K pattern's";

    /// Swaps that are made but stall pulling away with the automatic clutch (as the test
    /// drivers and keyboard players drive), in the order they're tried: the chassis, the
    /// engine, the gearbox; another gearbox then pulls away.
    const STALLS: &[(&str, &str, &str)] = &[];

    /// `chassis`' first trim with the factory engine `code` swapped in, the gearbox of
    /// `route` on it (`crate::swaps::swapped`).
    fn swapped(chassis: &str, code: &str, route: usize) -> Option<Result<Swap, String>> {
        let catalogue = with_every_variant();
        let c = catalogue.find_chassis(chassis).unwrap();
        let before = CarSpec::of(&CarSetup::factory_in(&catalogue, c, 0));
        crate::swaps::swapped(&catalogue, &before, code, route)
    }

    /// Every car has an instrument cluster, and any cluster fits any car at a car
    /// workshop (each sells them all); a tuning shop fits none; one comes off leaving the
    /// car as it drives.
    #[test]
    fn any_cluster_fits_any_car() {
        use crate::cluster::Cluster;
        let catalogue = builtin();
        for trim in &catalogue.trims {
            assert_eq!(slots_of(&catalogue, &trim.car, Kind::Cluster).len(), 1);
            assert!(Cluster::of(&catalogue, &trim.car).is_some(), "{}", trim.id);
        }
        let clusters: Vec<&str> = (catalogue.defs.iter())
            .filter(|def| def.kind == Kind::Cluster)
            .map(|def| def.id.as_str())
            .collect();
        let workshops: Vec<Shop> = (crate::shops::listed())
            .into_iter()
            .filter(|shop| shop.kind == ShopKind::named("car"))
            .collect();
        let tuning = shop(ShopKind::named("tuning"), &["*"]);
        for chassis in 0..catalogue.chassis.len() {
            let before = CarSpec::of(&CarSetup::factory(chassis, 0));
            let at = slots_of(&catalogue, &before.car, Kind::Cluster);
            let slot = slot_at(&catalogue, &before.car, &at).unwrap();
            for shop in &workshops {
                assert_eq!(wares(&catalogue, shop, slot).len(), clusters.len());
            }
            for id in &clusters {
                let fit = Work::Fit {
                    slots: vec![at.clone()],
                    supply: new(&catalogue, id),
                    keep: Vec::new(),
                };
                let done = run(
                    &catalogue,
                    &workshops[0],
                    &before,
                    std::slice::from_ref(&fit),
                )
                .unwrap();
                let def = (catalogue.defs.iter()).find(|def| def.id == *id).unwrap();
                assert_eq!(
                    Cluster::of(&catalogue, &done.spec.car),
                    match &def.does {
                        Does::Cluster(cluster) => Some(cluster),
                        _ => None,
                    }
                );
                assert_eq!(done.spec.build, before.build, "{id}: nothing else changes");
                assert!(run(&catalogue, &tuning, &before, &[fit]).is_err());
            }
            let off = Work::Remove { slot: at };
            let done = run(&catalogue, &workshops[0], &before, &[off]).unwrap();
            assert!(Cluster::of(&catalogue, &done.spec.car).is_none());
            assert!(done.spec.parts.runs());
        }
    }

    /// An engine swap keeps the car's cluster, scales and all: the Corwin with the Harlow's
    /// V8 has its own rev counter's red band from 5,800 though the V8 revs to 7,500, and
    /// the needle stops at the scale's end.
    #[test]
    fn an_engine_swap_keeps_the_cluster() {
        use crate::cluster::Cluster;
        let catalogue = with_every_variant();
        let corwin = catalogue.find_chassis("Corwin").unwrap();
        let before = CarSpec::of(&CarSetup::factory_in(&catalogue, corwin, 0));
        let cluster = Cluster::of(&catalogue, &before.car).unwrap().clone();
        // (The first gearbox that bolts to it and drives.)
        let swap = (0..)
            .map_while(|route| swapped("Corwin", "H50", route))
            .find_map(Result::ok)
            .expect("a swap that drives");
        let after = Cluster::of(&catalogue, &swap.spec.car).unwrap();
        assert_eq!(*after, cluster);
        let redline = swap.spec.parts.hardware().redline();
        assert!(redline > f32::from(cluster.red) + 1000.0, "{redline}");
        assert!(redline > f32::from(cluster.revs), "{redline}");
        assert_eq!(cluster.rev_reading(redline), 1.0);
    }

    /// Every factory engine of every family `chassis` has engine mounts for, swapped into
    /// its bay (`swapped`, route after route until one pulls away): the car runs and pulls
    /// away, and a Gerach shop sells every part it took; or the family is in `IMPOSSIBLE`
    /// (and nothing of it drives there). A route that's made but stalls pulling away must
    /// be in `STALLS`.
    fn every_swap_into(chassis: &str) {
        let catalogue = with_every_variant();
        let shops = crate::shops::listed();
        let id = chassis.to_lowercase();
        let mut wrong = Vec::new();
        let (mut seen, mut stalled) = (Vec::new(), Vec::new());
        {
            for def in &catalogue.defs {
                let Does::EngineMounts { family } = def.does else {
                    continue;
                };
                let Some(mounts) = def.id.strip_prefix(&format!("{id}.engine-mounts.")) else {
                    continue;
                };
                let known = (IMPOSSIBLE.iter()).find(|(c, m, _)| *c == chassis && *m == mounts);
                seen.push(mounts);
                for version in &catalogue.families[family].versions {
                    let code = version.code.as_str();
                    let pair = format!("{chassis} with a {code}");
                    let (mut drove, mut why) = (None, None);
                    for route in 0.. {
                        match swapped(chassis, code, route) {
                            None => break,
                            Some(Err(not)) => _ = why.get_or_insert(not),
                            Some(Ok(swap)) => {
                                let speed = pulls_away(&swap.spec);
                                if speed > 5.0 {
                                    drove = Some((swap, speed));
                                    break;
                                }
                                println!("{pair}: stalls with the {}", swap.gearbox);
                                stalled.push((code, swap.gearbox));
                            }
                        }
                    }
                    match (drove, known) {
                        (Some((swap, speed)), None) => {
                            // (Shafts made to measure are the tests' own.)
                            for part in swap.used.iter().filter(|id| !id.starts_with("test.")) {
                                let sold = (shops.iter()).any(|shop| {
                                    ["car", "tuning", "engine"].contains(&shop.kind.word())
                                        && shop.sells(part)
                                });
                                if !sold {
                                    wrong.push(format!("{pair}: no Gerach shop sells {part}"));
                                }
                            }
                            println!("{pair}: {speed:.1} m/s after 6 s, with {:?}", swap.used);
                        }
                        (Some(_), Some(_)) => {
                            wrong.push(format!("{pair} drives: take it out of IMPOSSIBLE"))
                        }
                        (None, None) => wrong.push(format!(
                            "{pair}: {}",
                            why.unwrap_or_else(|| "it stalls".into())
                        )),
                        (None, Some((.., listed))) => {
                            println!("{pair}: impossible ({listed}): {why:?}")
                        }
                    }
                }
            }
        }
        for (_, mounts, _) in IMPOSSIBLE.iter().filter(|(c, ..)| *c == chassis) {
            if !seen.contains(mounts) {
                wrong.push(format!("{chassis} has no {mounts} mounts"));
            }
        }
        let listed: Vec<(&str, String)> = (STALLS.iter())
            .filter(|(c, ..)| *c == chassis)
            .map(|(_, code, gearbox)| (*code, gearbox.to_string()))
            .collect();
        if stalled != listed {
            wrong.push(format!("stalls {stalled:?}, STALLS lists {listed:?}"));
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// For every chassis and every engine family it has engine mounts for, shop works give
    /// a car that runs and drives, or the pair is a known gap (`IMPOSSIBLE`); a test each,
    /// so they run side by side.
    mod every_swap_drives {
        macro_rules! chassis {
            ($($test:ident: $name:literal),* $(,)?) => {
                $(
                    #[test]
                    fn $test() {
                        super::every_swap_into($name);
                    }
                )*
                /// Every chassis has its test.
                #[test]
                fn every_chassis_is_here() {
                    let catalogue = crate::catalogue::builtin();
                    let names: Vec<&str> =
                        catalogue.chassis.iter().map(|c| c.name.as_str()).collect();
                    assert_eq!(names, [$($name),*]);
                }
            };
        }
        chassis! {
            vireo: "Vireo",
            merrow: "Merrow",
            tessel: "Tessel",
            aldine: "Aldine",
            bothy: "Bothy",
            harlow: "Harlow",
            corwin: "Corwin",
            skerry: "Skerry",
            linnet: "Linnet",
            pipit: "Pipit",
            shrike: "Shrike",
        }
    }

    #[test]
    fn what_a_new_part_would_make_is_seen_before() {
        let catalogue = with_every_variant();
        let (before, k20) = roadster_with("K20");
        let engine = slots_of(&catalogue, &before.car, Kind::EngineMounts);
        let after = with_fitted(
            &catalogue,
            &before.car,
            &engine,
            k20,
            &ShopKind::named("engine"),
            &[],
        )
        .unwrap();
        let why = crate::items::drivetrain_misfit(&catalogue, &after).unwrap();
        assert!(why.contains("doesn't bolt to the K-series four"), "{why}");
    }

    /// The built-in catalogue with widebody fenders and rear flares for the hatch (made for
    /// the test: the factory has none for it), making room for tires 40 mm wider.
    fn wide_arches() -> Shared {
        use crate::catalogue::items::test_part;
        let arch = Does::Arch { wider: 40 };
        let parts = vec![
            test_part(
                "vireo.fender.wide",
                "Widebody fender",
                Kind::Body(crate::items::Panel::Fender),
                arch.clone(),
                Some("vireo.fender"),
                5.0,
                Vec::new(),
            ),
            test_part(
                "vireo.flares.rear",
                "Rear flares",
                Kind::Flares,
                arch,
                Some("vireo.flares.rear"),
                6.0,
                Vec::new(),
            ),
        ];
        // (With the tests' own rims.)
        crate::catalogue::changed(&crate::catalogue::with_every_variant(), |catalogue| {
            catalogue.defs.extend(parts);
        })
    }

    /// Tires too wide for the hatch's arches go on once widebody fenders (front) and welded
    /// rear flares (rear) make the room.
    #[test]
    fn wider_arches_take_wider_tires() {
        let catalogue = wide_arches();
        let before = spec_in(&catalogue, 0);
        let room = |car: &Item, axle| crate::items::wheel_room(&catalogue, car, axle).width;
        let (front, rear) = (room(&before.car, 0), room(&before.car, 1));
        // A wheel (rim and tire) wider than the arches take now, and within 40 mm more.
        let wider = |now: u16| {
            let room = crate::items::wheel_room(&catalogue, &before.car, 0);
            let sport = &catalogue.defs[usize::from(def(&catalogue, "tire.sport"))];
            let alloy = &catalogue.defs[usize::from(def(&catalogue, "rim.alloy"))];
            let (tire, size) = sport.tires().find(|(_, t)| {
                t.width > now
                    && t.width <= now + 40
                    && 2.0 * t.radius() <= room.diameter
                    && t.rim >= 14
                    && alloy.rims().any(|(_, r)| t.fits(&r))
            })?;
            let (rim, _) = alloy.rims().find(|(_, r)| size.fits(r))?;
            Some((rim, tire))
        };
        let tires = shop(ShopKind::named("tire"), &["tire.*", "rim.*"]);
        let fit_tires = |at: &[Path], (rim, tire): (usize, usize)| Work::Fit {
            slots: at.to_vec(),
            supply: Supply::Wheel(
                Box::new(Supply::Part {
                    def: def(&catalogue, "rim.alloy"),
                    variant: rim as u16,
                    paint: 0,
                }),
                Box::new(Supply::Part {
                    def: def(&catalogue, "tire.sport"),
                    variant: tire as u16,
                    paint: 0,
                }),
            ),
            keep: Vec::new(),
        };
        let wheels = wheels_of(&catalogue, &before.car);
        let (fronts, rears) = (&wheels[..2], &wheels[2..]);
        let (Some(wide_front), Some(wide_rear)) = (wider(front), wider(rear)) else {
            panic!("no wider tire for the rims");
        };
        assert!(
            run(
                &catalogue,
                &tires,
                &before,
                &[fit_tires(fronts, wide_front)]
            )
            .is_err()
        );
        assert!(run(&catalogue, &tires, &before, &[fit_tires(rears, wide_rear)]).is_err());
        // Widebody fenders at a car workshop, rear flares welded on at a chassis shop.
        let tuning = shop(ShopKind::named("car"), &["vireo.fender.wide"]);
        let fenders = slots_of(
            &catalogue,
            &before.car,
            Kind::Body(crate::items::Panel::Fender),
        );
        let wide = Work::Fit {
            slots: fenders.iter().map(|&f| vec![f]).collect(),
            supply: new(&catalogue, "vireo.fender.wide"),
            keep: Vec::new(),
        };
        let spec = run(&catalogue, &tuning, &before, &[wide]).unwrap().spec;
        let welder = shop(ShopKind::named("chassis"), &["vireo.flares.rear"]);
        let flares = Work::Fit {
            slots: vec![slots_of(&catalogue, &spec.car, Kind::Flares)],
            supply: new(&catalogue, "vireo.flares.rear"),
            keep: Vec::new(),
        };
        let spec = run(&catalogue, &welder, &spec, &[flares]).unwrap().spec;
        assert_eq!(room(&spec.car, 0), front + 40);
        assert_eq!(room(&spec.car, 1), rear + 40);
        let works = [fit_tires(fronts, wide_front), fit_tires(rears, wide_rear)];
        let done = run(&catalogue, &tires, &spec, &works).unwrap();
        assert!(done.spec.build.wheels[0].tire.width > front);
    }
    /// The variant of the tire `id` in `size`.
    fn in_size(catalogue: &Catalogue, id: &str, size: crate::wheels::TireSize) -> u16 {
        let tire = &catalogue.defs[usize::from(def(catalogue, id))];
        (tire.variant_of(Size::Tire(size))).expect("made in that size") as u16
    }

    #[test]
    fn a_tire_shop_puts_new_tires_on_all_four() {
        let catalogue = builtin();
        let before = spec(0);
        let tires = shop(ShopKind::named("tire"), &["tire.*", "rim.*"]);
        let wheels = wheels_of(&catalogue, &before.car);
        let size = in_size(&catalogue, "tire.sport", before.build.wheels[0].tire);
        let fit = Work::Fit {
            slots: wheels.iter().map(|w| under(w, &[1])).collect(),
            supply: Supply::Part {
                def: def(&catalogue, "tire.sport"),
                variant: size,
                paint: 0,
            },
            keep: Vec::new(),
        };
        // The old tires are worn: they keep it, the new ones are new.
        let mut worn = before.clone();
        let mut condition = crate::saved::Condition::of_parts(
            &catalogue,
            &worn.car,
            40.0,
            crate::physics::fuel::Grade::PUMP,
        );
        condition.treads = [[0.3; crate::physics::tire::RIBS]; 4];
        // One has popped: the new one hasn't.
        condition.cords = [0.0, 1.0, 0.0, 0.0];
        condition.put_on(&catalogue, &mut worn.car);
        let done = run(&catalogue, &tires, &worn, &[fit]).unwrap();
        let now = crate::saved::Condition::of_parts(
            &catalogue,
            &done.spec.car,
            40.0,
            crate::physics::fuel::Grade::PUMP,
        );
        assert_eq!(now.treads, [[0.0; crate::physics::tire::RIBS]; 4]);
        assert_eq!(now.cords, [0.0; 4]);
        let off: Vec<&Item> = done.spec.cargo.iter().chain(&done.held).collect();
        let popped = [0.3, 0.3, 0.3, 0.3, 0.3, 1.0];
        assert!(
            off.iter().all(|tire| {
                tire.wear == [0.3; crate::physics::tire::RIBS] || tire.wear == popped
            })
        );
        assert_eq!(off.iter().filter(|tire| tire.wear == popped).count(), 1);
        assert_eq!(done.spec.build.wheels[1].compound, 2);
        // The old tires: as many as the trunk takes, the rest held.
        assert_eq!(done.spec.cargo.len() + done.held.len(), 4);
        // A tire for another rim diameter doesn't go on the rim.
        let sport = &catalogue.defs[usize::from(def(&catalogue, "tire.sport"))];
        let other = (sport.tires())
            .find(|(_, t)| t.rim != before.build.wheels[0].rim.diameter)
            .unwrap()
            .0 as u16;
        let wrong = Work::Fit {
            slots: vec![under(&wheels[0], &[1])],
            supply: Supply::Part {
                def: def(&catalogue, "tire.sport"),
                variant: other,
                paint: 0,
            },
            keep: Vec::new(),
        };
        assert!(run(&catalogue, &tires, &before, &[wrong]).is_err());
    }

    #[test]
    fn body_parts_go_on_what_they_go_on() {
        // (With a front lip the factory doesn't fit.)
        let catalogue = crate::car::tests_with_parts::with_aero();
        let before = spec_in(&catalogue, 1);
        let workshop = shop(ShopKind::named("car"), &["vireo.*"]);
        let bumper = slots_of(&catalogue, &before.car, Kind::Body(Panel::FrontBumper));
        let lip = [bumper.clone(), vec![0]].concat();
        let fit_lip = Work::Fit {
            slots: vec![lip.clone()],
            supply: new(&catalogue, "vireo.front-lip"),
            keep: Vec::new(),
        };
        let done = run(
            &catalogue,
            &workshop,
            &before,
            std::slice::from_ref(&fit_lip),
        )
        .unwrap();
        assert_eq!(
            item_at(&done.spec.car, &lip).map(|lip| lip.def(&catalogue).id.as_str()),
            Some("vireo.front-lip")
        );
        // The lip doesn't go where a mirror does.
        let door = slots_of(&catalogue, &before.car, Kind::Body(Panel::Door))[0];
        let wrong = Work::Fit {
            slots: vec![vec![door, 0]],
            supply: new(&catalogue, "vireo.front-lip"),
            keep: Vec::new(),
        };
        assert!(run(&catalogue, &workshop, &before, &[wrong]).is_err());
        // The bumper comes off with the lip on it.
        let off = Work::Remove { slot: bumper };
        let done = run(&catalogue, &workshop, &done.spec, &[off]).unwrap();
        let bumper = (done.spec.cargo.iter().chain(&done.held))
            .find(|item| item.def(&catalogue).id == "vireo.front-bumper")
            .expect("the bumper");
        assert!(bumper.slots[0].is_some());
        // The rear bench can come off.
        let bench = slots_of(&catalogue, &before.car, Kind::Seat(Seat::RearBench));
        let done = run(
            &catalogue,
            &workshop,
            &before,
            &[Work::Remove {
                slot: bench.clone(),
            }],
        )
        .unwrap();
        assert!(done.spec.car.slots[usize::from(bench[0])].is_none());
    }

    /// A carburettor (the F47's, here on the hatch's B16: it meters whatever air comes) is
    /// fitted like an ECU; its jets and advance are knobs set at a dyno, changed in the game
    /// and sent as works, and they reach the engine; an ECU in its place leaves the engine
    /// injected again.
    #[test]
    fn a_carburettor_is_jetted_and_advanced_at_the_dyno() {
        use crate::physics::engine::carburettor::Carburettor;
        let catalogue = builtin();
        let before = spec(0);
        let ecu_slot = vec![slots_of(&catalogue, &before.car, Kind::Ecu)[0]];
        let workshop = shop(ShopKind::named("car"), &["*"]);
        let fit = |id: &str| Work::Fit {
            slots: vec![ecu_slot.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let carb = run(&catalogue, &workshop, &before, &[fit("ecu.f47")])
            .unwrap()
            .spec;
        let hardware = carb.parts.hardware();
        assert_eq!(hardware.carburettor, Some(Carburettor::FACTORY));
        assert_eq!(
            hardware.intake.throttle_diameter,
            Carburettor::throttle_diameter()
        );
        // Rejetted and advanced in the dyno's room, then driven out: knob works.
        let setup = carb.setup_with(crate::physics::engine::maps::EngineMaps::blank());
        let mut parts = setup.engine.parts.clone();
        parts.carburettor.jets = 56.0;
        parts.carburettor.initial = 10.0;
        let after = CarSpec::of(&setup.changed(
            setup.build.clone(),
            parts.clone(),
            setup.engine.build.clone(),
        ));
        let works = settings(&carb.car, &after.car);
        assert_eq!(works.len(), 2, "{works:?}");
        let aligner = shop(ShopKind::Alignment, &[]);
        assert!(run(&catalogue, &aligner, &carb, &works).is_err());
        let dyno = shop(ShopKind::Dyno, &[]);
        let done = run(&catalogue, &dyno, &carb, &works).unwrap().spec;
        assert_eq!(done.parts.carburettor, parts.carburettor);
        assert_eq!(done.parts.hardware().carburettor, Some(parts.carburettor));
        // Past its jets' range, refused.
        let far = Work::Knob {
            at: ecu_slot.clone(),
            knob: 0,
            value: 80.0,
        };
        assert!(run(&catalogue, &dyno, &carb, &[far]).is_err());
        // Its own ECU back in: injected again. (The fuel injection conversion goes on an F47:
        // the tune it keeps is for eight cylinders.)
        let injected = run(&catalogue, &workshop, &done, &[fit("ecu.b16")])
            .unwrap()
            .spec;
        assert_eq!(injected.parts.hardware().carburettor, None);
        assert_eq!(injected.parts.hardware(), before.parts.hardware());
    }

    /// The tuning shop south of Gerach only sells: a sport clutch bought goes into the
    /// trunk, a whole engine (too big for it) is refused there and held at the shop
    /// instead, and one shipped to the car workshop in Reckendorf goes there (the server
    /// puts it, `stash::try_work`); what it doesn't sell, a fit, a part taken off and a
    /// setting are refused.
    #[test]
    fn a_tuning_shop_sells_into_the_trunk_held_or_shipped() {
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        // (Selling those clutches too, as it would.)
        let mut tuning = named("Motorteile am Feldrand");
        tuning.sells.extend([
            "clutch.b-series-sport".into(),
            "clutch.b-series-race".into(),
        ]);
        let before = spec_in(&catalogue, 0);
        let buy = |supply: Supply, to: Dest| Work::Buy { supply, to };
        let clutch = new(&catalogue, "clutch.b-series-sport");
        let done = run(
            &catalogue,
            &tuning,
            &before,
            &[buy(clutch.clone(), Dest::Trunk)],
        )
        .unwrap();
        assert_eq!(
            off_ids(&catalogue, &done.spec, &done.held),
            ["clutch.b-series-sport"]
        );
        assert_eq!(done.spec.cargo.len(), 1);
        assert_eq!(done.spec.car, before.car);
        let k20 = assembly(&catalogue, "engine.k20");
        let why = run(
            &catalogue,
            &tuning,
            &before,
            &[buy(k20.clone(), Dest::Trunk)],
        );
        assert!(why.unwrap_err().contains("No room in the trunk"));
        let done = run(
            &catalogue,
            &tuning,
            &before,
            &[buy(k20.clone(), Dest::Here)],
        )
        .unwrap();
        assert_eq!(done.spec, before);
        assert_eq!(
            off_ids(&catalogue, &done.spec, &done.held),
            ["k-series.block.k20"]
        );
        let to = place_of("Werkstatt Knockäcker");
        let done = run(&catalogue, &tuning, &before, &[buy(k20, Dest::Ship(to))]).unwrap();
        assert!(done.held.is_empty() && done.spec == before);
        assert_eq!(done.shipped.len(), 1);
        assert_eq!(done.shipped[0].0, to);
        // Held here only up to `SHOP_HOLD`.
        let full = vec![
            Item::new(
                &catalogue,
                def(&catalogue, "clutch.b-series-race").into(),
                0
            );
            SHOP_HOLD
        ];
        let mut bench = Bench::new(&catalogue, &tuning, &before, &full);
        assert!(bench.work(&buy(clutch.clone(), Dest::Here)).is_err());
        // Not what it doesn't sell, nor a part brought.
        let stock = new(&catalogue, "clutch.b-series");
        assert!(run(&catalogue, &tuning, &before, &[buy(stock, Dest::Trunk)]).is_err());
        assert!(
            run(
                &catalogue,
                &tuning,
                &before,
                &[buy(Supply::Trunk(0), Dest::Here)]
            )
            .is_err()
        );
        // No fitting, nothing off, no setting.
        let at = slots_of(&catalogue, &before.car, Kind::Clutch);
        let fit = Work::Fit {
            slots: vec![at.clone()],
            supply: clutch,
            keep: Vec::new(),
        };
        assert_eq!(
            run(&catalogue, &tuning, &before, &[fit]).unwrap_err(),
            "Tuning shops only sell parts: a car workshop fits them (bring them, or have them \
             shipped)"
        );
        let off = Work::Remove { slot: at };
        assert_eq!(
            run(&catalogue, &tuning, &before, &[off]).unwrap_err(),
            "Tuning shops only sell parts: a car workshop fits them (bring them, or have them \
             shipped)"
        );
        let camber = Work::Knob {
            at: path_of(&catalogue, &before.car, Kind::Knuckle).unwrap(),
            knob: 0,
            value: -1.5,
        };
        assert!(run(&catalogue, &tuning, &before, std::slice::from_ref(&camber)).is_err());
        let alignment = shop(ShopKind::Alignment, &[]);
        run(&catalogue, &alignment, &before, &[camber]).unwrap();
        // On the wire as it was.
        let work = buy(new(&catalogue, "clutch.b-series-race"), Dest::Ship(7));
        assert_eq!(decode::<Work>(&encode(&work)), Some(work));
    }

    /// A car workshop selling only stock parts fits an aftermarket part brought, from the
    /// trunk or held there: track springs bought at a tuning shop.
    #[test]
    fn a_car_workshop_fits_an_aftermarket_part_brought() {
        // The tests' stiffer springs for the Vireo.
        const SPRING: &str = "vireo.lowering-spring";
        // (With parts for hardware the factory doesn't fit.)
        let catalogue = crate::catalogue::with_every_variant();
        let (mut tuning, workshop) = (
            named("Motorteile am Feldrand"),
            named("Werkstatt Knockäcker"),
        );
        // (Selling those springs too, as it would.)
        tuning.sells.push(SPRING.into());
        assert!(!workshop.sells(SPRING));
        let before = spec_in(&catalogue, 0);
        let springs = new(&catalogue, SPRING);
        let in_trunk = run(
            &catalogue,
            &tuning,
            &before,
            &[Work::Buy {
                supply: springs.clone(),
                to: Dest::Trunk,
            }],
        )
        .unwrap();
        let at = slots_of(&catalogue, &before.car, Kind::Spring)[0];
        let fit = |supply: Supply| Work::Fit {
            slots: vec![vec![at]],
            supply,
            keep: Vec::new(),
        };
        let from_trunk = run(
            &catalogue,
            &workshop,
            &in_trunk.spec,
            &[fit(Supply::Trunk(0))],
        );
        let car = from_trunk.unwrap().spec.car;
        let fitted = car.slots[usize::from(at)].as_ref().unwrap();
        assert_eq!(fitted.def(&catalogue).id, SPRING);
        // Held: shipped there, it's what's held for the player there.
        let shipped = bought(
            &catalogue,
            &tuning,
            &before,
            std::slice::from_ref(&springs),
            place_of(&workshop.name),
        );
        let (held, _) = at_shop(
            &catalogue,
            &workshop,
            (&before, &shipped),
            &[fit(Supply::Held(0))],
        );
        assert_eq!(held.car, car);
        // New, it doesn't sell them.
        assert!(run(&catalogue, &workshop, &before, &[fit(springs)]).is_err());
    }

    /// A shorter, stiffer spring lets the car down as far as its rate and length say, and a heavier
    /// engine does on the springs it has: no height is stated anywhere.
    #[test]
    fn a_car_stands_as_its_springs_hold_it() {
        let catalogue = crate::catalogue::with_every_variant();
        let workshop = shop(ShopKind::named("car"), &["*"]);
        let blank = crate::physics::engine::maps::EngineMaps::blank;
        let before = spec_in(&catalogue, 0);
        let slots = slots_of(&catalogue, &before.car, Kind::Spring);
        let fit = Work::Fit {
            slots: slots[..2].iter().map(|&at| vec![at]).collect(),
            supply: new(&catalogue, "vireo.lowering-spring"),
            keep: Vec::new(),
        };
        let low = run(&catalogue, &workshop, &before, &[fit]).unwrap().spec;
        let (stock, low) = (before.setup_with(blank()), low.setup_with(blank()));
        assert_eq!(low.front.spring_rate, 70_000.0);
        let lower = low.front.stands - stock.front.stands;
        assert!((0.025..0.035).contains(&lower), "{lower}");
        assert!((low.rear.stands - stock.rear.stands).abs() < 1e-3);
        // The K20 on the Vireo's own springs: heavier over the front, so the nose is lower, and
        // they're as stiff as they were.
        let heavy = crate::swaps::swapped(&catalogue, &before, "K20", 0)
            .unwrap()
            .unwrap();
        let heavy = heavy.spec.setup_with(blank());
        assert_eq!(heavy.front.spring_rate, stock.front.spring_rate);
        assert!(heavy.corner_mass(true) > stock.corner_mass(true) + 5.0);
        assert!(heavy.front.stands > stock.front.stands + 0.002);
    }

    /// Coilover springs go on dampers with a threaded body of their width alone, a car's own springs
    /// on its own dampers; the shops list them so.
    #[test]
    fn a_spring_goes_on_a_damper_it_fits() {
        let catalogue = crate::catalogue::with_every_variant();
        let workshop = shop(ShopKind::named("car"), &["*"]);
        let before = spec_in(&catalogue, 0);
        let of = |kind| -> Vec<Path> {
            let slots = slots_of(&catalogue, &before.car, kind);
            slots[..2].iter().map(|&at| vec![at]).collect()
        };
        let fit = |kind, id: &str| Work::Fit {
            slots: of(kind),
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let springs = fit(Kind::Spring, "coilover-spring.track");
        let dampers = fit(Kind::Damper, "vireo.damper.front-track");
        let why = run(
            &catalogue,
            &workshop,
            &before,
            std::slice::from_ref(&springs),
        )
        .unwrap_err();
        assert!(why.contains("needs a damper with a threaded body"), "{why}");
        let why = run(
            &catalogue,
            &workshop,
            &before,
            std::slice::from_ref(&dampers),
        )
        .unwrap_err();
        assert!(why.contains("takes coilover springs"), "{why}");
        let both = run(&catalogue, &workshop, &before, &[dampers, springs])
            .unwrap()
            .spec;
        assert_eq!(both.build.perches, [Some(0.0), None]);
        let slot = &before.car.def(&catalogue).slots;
        let slot = |kind| slot.iter().find(|slot| slot.kind == kind).unwrap();
        let listed = |catalogue: &Catalogue, id: &str| {
            let def = &catalogue.defs[crate::items::by_id(catalogue, id).unwrap()];
            crate::items::spring_for(catalogue, slot(Kind::Damper), def)
        };
        assert!(listed(&catalogue, "coilover-spring.linear"));
        // (From the factory the Vireo has no coilovers.)
        assert!(!listed(&builtin(), "coilover-spring.linear"));
        assert!(listed(&builtin(), "vireo.spring.front"));
    }

    #[test]
    fn knobs_are_set_where_they_belong() {
        let catalogue = builtin();
        let before = spec(0);
        let upright = slots_of(&catalogue, &before.car, Kind::Knuckle)[0];
        let camber = Work::Knob {
            at: vec![upright],
            knob: 0,
            value: -1.5,
        };
        let aligner = shop(ShopKind::Alignment, &[]);
        let done = run(&catalogue, &aligner, &before, std::slice::from_ref(&camber)).unwrap();
        assert_eq!(done.spec.build.camber[0], -1.5);
        let dyno = shop(ShopKind::Dyno, &[]);
        assert!(run(&catalogue, &dyno, &before, &[camber]).is_err());
        let far = Work::Knob {
            at: vec![upright],
            knob: 0,
            value: -40.0,
        };
        assert!(run(&catalogue, &aligner, &before, &[far]).is_err());
    }

    /// Only a car with a proportioning valve (or a balance bar) has its brakes' balance set: the
    /// game can't ask it of another, however its build says it, nor does the server set it.
    #[test]
    fn the_brakes_balance_needs_a_valve() {
        let catalogue = crate::catalogue::with_every_variant();
        let aligner = shop(ShopKind::Alignment, &[]);
        let to = |car: &CarSpec, balance: f32| {
            let setup = car.setup_with(crate::physics::engine::maps::EngineMaps::blank());
            let build = CarBuild {
                brake_balance: Some(balance),
                ..setup.build.clone()
            };
            let engine = setup.engine.build.clone();
            CarSpec::of(&setup.changed(build, setup.engine.parts.clone(), engine))
        };
        let plain = CarSpec::of(&CarSetup::of_trim(&catalogue, "vireo.1-6").unwrap());
        assert_eq!(plain.build.brake_balance, None);
        let asked = to(&plain, 0.05);
        assert_eq!(settings(&plain.car, &asked.car), []);
        assert_eq!(asked.car, plain.car);
        let slot = slots_of(&catalogue, &plain.car, Kind::BrakeValve)[0];
        let knob = |at: Path, knob| Work::Knob {
            at,
            knob,
            value: 0.05,
        };
        for at in [vec![slot], Vec::new()] {
            for n in 0..2 {
                assert!(run(&catalogue, &aligner, &plain, &[knob(at.clone(), n)]).is_err());
            }
        }
        // With one it's set, and moves the braking to the front, none of it lost.
        let workshop = shop(ShopKind::named("car"), &["*"]);
        let fit = Work::Fit {
            slots: vec![vec![slot]],
            supply: new(&catalogue, "brake-valve.adjustable"),
            keep: Vec::new(),
        };
        let valve = run(&catalogue, &workshop, &plain, &[fit]).unwrap().spec;
        let brakes = |spec: &CarSpec| {
            let setup = spec.setup_with(crate::physics::engine::maps::EngineMaps::blank());
            (setup.brake_torque, setup.brake_bias)
        };
        assert_eq!(brakes(&valve), brakes(&plain));
        let works = settings(&valve.car, &to(&valve, 0.05).car);
        assert_eq!(works, [knob(vec![slot], 0)]);
        let set = run(&catalogue, &aligner, &valve, &works).unwrap().spec;
        let ((torque, bias), (was, before)) = (brakes(&set), brakes(&plain));
        assert_eq!(torque, was);
        assert!((bias - before - 0.05).abs() < 1e-6, "{before} to {bias}");
        // The Skerry has its balance bar from the factory.
        let skerry = CarSpec::of(&CarSetup::of_trim(&catalogue, "skerry.2-0").unwrap());
        assert_eq!(skerry.build.brake_balance, Some(0.0));
    }

    /// Ducts cool the brakes they blow on, driving; at their own axle.
    #[test]
    fn ducts_cool_the_brakes() {
        let catalogue = crate::catalogue::with_every_variant();
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "vireo.2-0").unwrap());
        let workshop = shop(ShopKind::named("car"), &["*"]);
        let slot = slots_of(&catalogue, &before.car, Kind::BrakeDucts)[0];
        let fit = Work::Fit {
            slots: vec![vec![slot]],
            supply: new(&catalogue, "vireo.brake.front-ducts"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &workshop, &before, &[fit]).unwrap().spec;
        let brakes = |spec: &CarSpec| {
            let setup = spec.setup_with(crate::physics::engine::maps::EngineMaps::blank());
            setup.brakes.map(|brake| brake.cooling)
        };
        let ([front, rear], [was, was_rear]) = (brakes(&done), brakes(&before));
        assert_eq!((front[0], rear), (was[0], was_rear));
        assert!(front[1] > 1.3 * was[1], "{front:?} {was:?}");
        // They go from the bumper's opening to the wheel well, past everything.
        let hits = crate::geometry::fit::check(&catalogue, &done.car);
        assert_eq!(crate::geometry::fit::line(&hits), None);
    }

    #[test]
    fn settings_shown_in_the_game_become_works() {
        let catalogue = builtin();
        let before = spec(0);
        let setup = CarSetup::named("vireo.1-6");
        let mut build = setup.build.clone();
        build.camber = [-1.3, -0.8];
        build.paint = catalogue.shop_paints()[2];
        let after = CarSpec::of(&setup.changed(
            build,
            setup.engine.parts.clone(),
            setup.engine.build.clone(),
        ));
        let works = settings(&before.car, &after.car);
        let aligner = shop(ShopKind::Alignment, &[]);
        let knobs: Vec<Work> = (works.iter())
            .filter(|w| matches!(w, Work::Knob { .. }))
            .cloned()
            .collect();
        let paints: Vec<Work> = (works.iter())
            .filter(|w| matches!(w, Work::Paint { .. }))
            .cloned()
            .collect();
        assert!(knobs.len() >= 2 && paints.len() > 10);
        let done = run(&catalogue, &aligner, &before, &knobs).unwrap();
        let painter = shop(ShopKind::Paint, &[]);
        let done = run(&catalogue, &painter, &done.spec, &paints).unwrap();
        assert_eq!(done.spec.car, after.car);
        // Works go over the wire.
        for work in works {
            assert_eq!(decode::<Work>(&encode(&work)), Some(work));
        }
    }

    #[test]
    fn a_wheel_is_made_and_taken_apart() {
        // (On the tests' own rims.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 0);
        let tires = shop(ShopKind::named("tire"), &["tire.*", "rim.*"]);
        let rim = catalogue.defs[usize::from(def(&catalogue, "rim.alloy"))]
            .variant_of(Size::Rim(crate::wheels::Rim::plain(14, 55)))
            .unwrap() as u16;
        let size = in_size(&catalogue, "tire.race", before.build.wheels[0].tire);
        let make = Work::MakeWheel(Supply::Wheel(
            Box::new(Supply::Part {
                def: def(&catalogue, "rim.alloy"),
                variant: rim,
                paint: 0,
            }),
            Box::new(Supply::Part {
                def: def(&catalogue, "tire.race"),
                variant: size,
                paint: 0,
            }),
        ));
        let done = run(&catalogue, &tires, &before, std::slice::from_ref(&make)).unwrap();
        assert_eq!(done.spec.cargo.len(), 1);
        assert_eq!(decode::<Work>(&encode(&make)), Some(make));
        let split = run(&catalogue, &tires, &done.spec, &[Work::Split { item: 0 }]).unwrap();
        let ids: Vec<&str> = (split.spec.cargo.iter().chain(&split.held))
            .map(|item| item.def(&catalogue).id.as_str())
            .collect();
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert!(ids.contains(&"rim.alloy") && ids.contains(&"tire.race"));
    }

    #[test]
    fn a_tire_shop_fits_new_wheels_on_an_axle_or_all_four() {
        // (On the tests' own rims.)
        let catalogue = crate::catalogue::with_every_variant();
        let before = spec_in(&catalogue, 0);
        let tires = shop(ShopKind::named("tire"), &["tire.*", "rim.*"]);
        let wheels = wheels_of(&catalogue, &before.car);
        let rim = catalogue.defs[usize::from(def(&catalogue, "rim.alloy"))]
            .variant_of(Size::Rim(crate::wheels::Rim::plain(14, 55)))
            .unwrap() as u16;
        let size = in_size(&catalogue, "tire.race", before.build.wheels[0].tire);
        let wheel = |tire: Supply| {
            Supply::Wheel(
                Box::new(Supply::Part {
                    def: def(&catalogue, "rim.alloy"),
                    variant: rim,
                    paint: 0,
                }),
                Box::new(tire),
            )
        };
        let race = Supply::Part {
            def: def(&catalogue, "tire.race"),
            variant: size,
            paint: 0,
        };
        let race_id = |spec: &CarSpec, w: &Path| {
            let wheel = item_at(&spec.car, w).unwrap();
            (wheel.slots.iter().flatten())
                .map(|part| part.def(&catalogue).id.clone())
                .collect::<Vec<_>>()
        };
        for slots in [&wheels[..2], &wheels[..]] {
            let fit = Work::Fit {
                slots: slots.to_vec(),
                supply: wheel(race.clone()),
                keep: Vec::new(),
            };
            let done = run(&catalogue, &tires, &before, &[fit]).unwrap();
            for w in &wheels {
                let ids = race_id(&done.spec, w);
                assert_eq!(
                    ids.contains(&"tire.race".to_string()),
                    slots.contains(w),
                    "{ids:?}"
                );
            }
        }
        // A wheel with a part brought still goes into one place.
        let mut with_tire = before.clone();
        let mut tire = Item::new(&catalogue, usize::from(def(&catalogue, "tire.race")), 0);
        tire.variant = usize::from(size);
        with_tire.cargo.push(tire);
        let brought = Work::Fit {
            slots: wheels[..2].to_vec(),
            supply: wheel(Supply::Trunk(0)),
            keep: Vec::new(),
        };
        let refused = run(&catalogue, &tires, &with_tire, &[brought]).err();
        assert_eq!(
            refused.as_deref(),
            Some("A part brought goes into one place")
        );
    }

    /// What a shop does is its file's: a kind that isn't the repo's (it does brakes alone, and asks
    /// money for it) fits what's its trade, refuses the rest, and says whose work it is.
    #[test]
    fn a_shop_does_what_its_file_says() {
        let catalogue = crate::catalogue::changed(&builtin(), |catalogue| {
            let mut brakes = PartsShop::clone(ShopKind::named("car").parts().unwrap());
            brakes.word = "brakes".into();
            brakes.title = "Brake shop".into();
            brakes.trades = Trades::Fits(vec![Craft::Brakes]);
            brakes.prices = Prices {
                parts: 150,
                fitting: 2000,
                taking_off: 500,
                ..Default::default()
            };
            catalogue.shops.push(std::sync::Arc::new(brakes));
            let pads = crate::items::by_id(catalogue, "vireo.brake.front-solid.pads").unwrap();
            catalogue.defs[pads].price = 3000;
        });
        let listed = "brakes 1 2 0 Bremsen\n  sells *\n";
        let shops = crate::shops::parse(listed, &catalogue).unwrap();
        let before = spec_in(&catalogue, 0);
        let pads = path_of(&catalogue, &before.car, Kind::Pads).unwrap();
        let clutch = path_of(&catalogue, &before.car, Kind::Clutch).unwrap();
        let wheel = path_of(&catalogue, &before.car, Kind::Wheel).unwrap();
        let fit = |slot: &Path, id: &str| Work::Fit {
            slots: vec![slot.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let off = |slot: &Path| Work::Remove { slot: slot.clone() };
        let done = [off(&pads), fit(&pads, "vireo.brake.front-solid.pads")];
        run(&catalogue, &shops[0], &before, &done).unwrap();
        assert_eq!(price(&catalogue, &shops[0].kind, &done), 500 + 2000 + 4500);
        let refused = |work: Work| run(&catalogue, &shops[0], &before, &[work]).unwrap_err();
        let why = refused(fit(&clutch, "clutch.b-series"));
        assert_eq!(why, "Brake shops don't fit that");
        assert_eq!(refused(off(&clutch)), "Brake shops don't do that");
        let why = refused(fit(&wheel, "vireo.rim.steel"));
        assert_eq!(why, "Wheels, rims and tires are fitted at tire shops");
        let rebore = Work::Rebore {
            at: path_of(&catalogue, &before.car, Kind::LongBlock).unwrap(),
            size: 1,
        };
        assert_eq!(refused(rebore), "Blocks are bored at engine shops");
    }
}
