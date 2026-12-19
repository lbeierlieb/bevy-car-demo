//! Changing a car at shops, as the server does it: a player's game asks for `Work`s (fit
//! a part into a slot, take one off, set a part's knob, paint a part, load a tune, make or
//! take apart a wheel), the server checks each against the rules (which shop does what,
//! what the shop sells, what fits) and does them all or none (`Bench`), and tells the
//! player the car it has now. The games use the same rules to show what can be done.
//!
//! - Car workshops fit any part but a long block's insides (the engine shop's) and a
//!   wheel's rim and tire (the tire shop's), new from their stock or brought (aftermarket
//!   too); engines come out whole. They set the final drive's ratio and move the engine
//!   to the rear and back (an engine subframe).
//! - Tuning shops only sell (user's decision): a part bought (`Work::Buy`) goes into the
//!   trunk, is held at the shop, or is shipped to a shop that keeps parts, and a car
//!   workshop fits it.
//! - Anything comes off but a welded part: a car lacking a part it needs doesn't run or
//!   drive (`items::engine_lacks`, `items::driveline`); only what can't exist is refused
//!   (`finish`).
//! - Engine shops work only on long blocks: a long block into an engine, what goes inside
//!   one, rebores (a block bored over runs only on pistons of its size), and whole engines swapped
//!   (one kept there for the player). They work on the car's and on an engine or long
//!   block brought in the trunk or held there (a path starting `IN_TRUNK` or `HELD`); they
//!   hold one engine and one long block for a player at most.
//! - Tire shops fit wheels, and rims and tires on the car's wheels; they make loose wheels
//!   of a rim and a tire, and take them apart.
//! - Alignment shops set the chassis', dampers' and tires' knobs (brakes, camber and toe,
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
//!   `Catalogue::bolting`): of the same bellhousing pattern, or an inline gearbox through
//!   the adapter plate made for the two (on the gearbox, its slot; engine shops fit them
//!   too, as they swap engines). The window asks for works that change both in one
//!   request.
//! - A new part in the place of one with parts on it takes over what goes into its empty
//!   slots (`take_over`); where both have something in a slot, the player picks which
//!   stays (`Work::Fit`'s `keep`, offered by `choices`). A gearbox that comes on a new
//!   part (a whole engine's transverse one) stays out where the car keeps a gearbox of
//!   its own elsewhere or the engine lies along the car (`stays_out`).
//! - What comes off goes into the trunk while there's room, else the shop holds it (up to
//!   `SHOP_HOLD`), else it's thrown away. A part standing for nothing (no turbo) is never
//!   kept.

use crate::catalogue::{Catalogue, Shared};
use crate::items::{Does, Item, Kind, PartDef, SlotDef, Trades};
use crate::net::wire::{Reader, Wire, tagged};
use crate::owned::{SHOP_HOLD, name};
use crate::physics::engine::ecu::Ecu;
use crate::shops::{Shop, ShopKind};
use crate::spec::CarSpec;
use crate::wheels::{Rim, TireSize, Wheel};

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
}

impl Supply {
    /// Whether it's new from the shop (a wheel if its rim and tire are), so there's one
    /// for every place asked for.
    pub fn is_new(&self) -> bool {
        match self {
            Supply::Part { .. } | Supply::Assembly(_) => true,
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
    /// `Stash::Ship` (`SHOP_HOLD`, `engine_shop_takes`, `GARAGE_PARTS`).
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

/// Whether a shop holding `held` for a player has more engines than an engine shop keeps
/// (two).
fn engines_over(catalogue: &Catalogue, held: &[Item]) -> bool {
    (held.iter())
        .filter(|item| item.def(catalogue).kind == Kind::LongBlock)
        .count()
        > 2
}

/// Whether an engine shop holding `held` for a player has room for `part` too (two engines
/// at most).
pub fn engine_shop_takes(catalogue: &Catalogue, held: &[Item], part: &Item) -> bool {
    let mut all = held.to_vec();
    all.push(part.clone());
    !engines_over(catalogue, &all)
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

/// Whether a shop of `kind` fits parts into `slot` (see `SlotDef::trades`). Tuning shops
/// fit nothing: they only sell (`lists_into`).
pub fn fits_into(kind: ShopKind, slot: &SlotDef) -> bool {
    let trades = slot.trades;
    match kind {
        ShopKind::Car => trades.has(Trades::WORKSHOP),
        ShopKind::Tire => trades.has(Trades::TIRE),
        ShopKind::Engine => trades.has(Trades::ENGINE),
        ShopKind::Chassis => trades.has(Trades::CHASSIS),
        _ => false,
    }
}

/// Whether a shop of `kind` lists what it sells for `slot` (its parts list and fitting
/// dialog): where it fits parts, and at a tuning shop, which only sells, where a car
/// workshop fits them.
pub fn lists_into(kind: ShopKind, slot: &SlotDef) -> bool {
    match kind {
        ShopKind::Tuning => fits_into(ShopKind::Car, slot),
        _ => fits_into(kind, slot),
    }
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
/// Which kind of shop sets the knobs of a part of `kind`.
pub fn knobs_at(kind: Kind, shop: ShopKind) -> bool {
    match kind {
        Kind::Chassis | Kind::Damper | Kind::Tire | Kind::Spring | Kind::Body(_) | Kind::Plates => {
            shop == ShopKind::Alignment
        }
        // The engine's cam gears and boost, a carburettor's jets and advance.
        Kind::LongBlock | Kind::Ecu => shop == ShopKind::Dyno,
        Kind::FinalDrive => shop == ShopKind::Car,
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
    shop: ShopKind,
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
        .filter(|(_, def)| slot.takes(def) && !def.absent && shop.sells(&def.id))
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
        trades: Trades::default(),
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
    let Does::Tire(compound) = tire.def(catalogue).does else {
        return None;
    };
    Some(Wheel {
        rim: Rim::all().nth(rim.variant)?,
        tire: TireSize::all().nth(tire.variant)?,
        compound,
    })
}

/// What of `old`, coming off, goes into `part`'s empty slots in its place, as a shop of
/// `shop` kind does it: what's in slots that take it and that the shop works on (a
/// gearbox's final drive and differential, its adapter plate); an engine shop moves
/// everything, so only there does a bare block get the old one's head, insides and
/// bolt-ons. Turbos move to another manifold only all together, onto as many mounts;
/// else they stay on the old one. In the places of `part`'s slots in `keep` (see
/// `Work::Fit`) what `old` has there that the slot takes goes in instead of what `part`
/// brought, which is returned (it comes off); a place where that can't be is refused.
fn take_over(
    catalogue: &Catalogue,
    part: &mut Item,
    old: &mut Item,
    shop: ShopKind,
    keep: &[u8],
) -> Result<Vec<Item>, String> {
    let slots = &catalogue.defs[part.def].slots;
    let old_slots = &catalogue.defs[old.def].slots;
    // The first part fitted to `old` that `slot` takes, taken off it.
    let take_from = |old: &mut Item, slot: &SlotDef| {
        (old_slots.iter().zip(&mut old.slots))
            .find(|(_, i)| (i.as_ref()).is_some_and(|i| slot.takes(i.def(catalogue))))
            .and_then(|(_, i)| i.take())
    };
    let mut off = Vec::new();
    for &place in keep {
        let place = usize::from(place);
        let slot = (slots.get(place))
            .filter(|_| part.slots.get(place).is_some_and(Option::is_some))
            .ok_or("The new part brings nothing there to leave out")?;
        if !(fits_into(shop, slot) || shop == ShopKind::Engine) {
            return Err(format!(
                "A {} doesn't work on the {}",
                shop.title().to_lowercase(),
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
        let works = fits_into(shop, slot) || shop == ShopKind::Engine;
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
    shop: ShopKind,
    keep: &[u8],
) -> Option<(Vec<Item>, Vec<Item>)> {
    let mut car = car.clone();
    let mut part = part.clone();
    if let [at] = *path {
        convert(catalogue, &mut car, usize::from(at), &mut part);
    }
    let mut old = item_at(&car, path)?.clone();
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
    shop: ShopKind,
    keep: &[u8],
) -> Option<Item> {
    let mut car = car.clone();
    if let [at] = *path {
        convert(catalogue, &mut car, usize::from(at), &mut part);
    }
    let place = slot_mut(&mut car, path)?;
    match place.take() {
        Some(mut old) => {
            take_over(catalogue, &mut part, &mut old, shop, keep).ok()?;
        }
        None if !keep.is_empty() => return None,
        None => {}
    }
    *place = Some(part);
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
    shop: ShopKind,
) -> Vec<(u8, bool)> {
    let Some(old) = item_at(car, path).filter(|_| !loose(path)) else {
        return Vec::new();
    };
    let slots = &part.def(catalogue).slots;
    (slots.iter().zip(&part.slots).enumerate())
        .filter(|(_, (slot, item))| {
            item.is_some()
                && (fits_into(shop, slot) || shop == ShopKind::Engine)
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

/// The path of the adapter plate's slot on `car`'s gearbox, if it has one (an inline
/// gearbox or transaxle's).
pub fn adapter_slot(catalogue: &Catalogue, car: &Item) -> Option<Path> {
    path_of(catalogue, car, Kind::Adapter)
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

/// Whether `item` is an engine subframe (it has a bay for the engine, see
/// `items::powertrain`).
pub fn engine_bay(catalogue: &Catalogue, item: &Item) -> bool {
    matches!(item.def(catalogue).does, Does::EngineSubframe(_))
}

/// What fitting `part` into `car`'s slot `at` moves, as a shop does it, if it's a rear
/// subframe: an engine subframe in place of one without a bay takes the engine mounts off
/// the front subframe (with the engine and its gearbox on them: the front-drive unit moved
/// back as it is) and the car's front drive shafts, and the rear bench comes out (its
/// place is the bay's); a subframe without a bay in place of an engine subframe gives them
/// back. Returns what came off besides the old subframe (the rear bench).
pub fn convert(catalogue: &Catalogue, car: &mut Item, at: usize, part: &mut Item) -> Vec<Item> {
    let mut off = Vec::new();
    let is_subframe =
        (car.def(catalogue).slots.get(at)).is_some_and(|s| s.kind == Kind::RearSubframe);
    if !is_subframe || part.def(catalogue).kind != Kind::RearSubframe {
        return off;
    }
    let Some(mut old) = car.slots.get_mut(at).and_then(Option::take) else {
        return off;
    };
    // The first fitted part of `kind` in `from`, into the first empty slot of `to` that
    // takes it (if there's one).
    fn shift(catalogue: &Catalogue, from: &mut Item, to: &mut Item, kind: Kind) {
        let full = (catalogue.defs[from.def].slots.iter().zip(&from.slots))
            .position(|(slot, item)| slot.kind == kind && item.is_some());
        let Some(full) = full else {
            return;
        };
        let moved = from.slots[full].as_ref().map(|item| item.def(catalogue));
        let empty = (catalogue.defs[to.def].slots.iter().zip(&to.slots))
            .position(|(slot, item)| item.is_none() && moved.is_some_and(|d| slot.takes(d)));
        if let Some(empty) = empty {
            to.slots[empty] = from.slots[full].take();
        }
    }
    let front = (car.def(catalogue).slots.iter()).position(|s| s.kind == Kind::FrontSubframe);
    match (engine_bay(catalogue, &old), engine_bay(catalogue, part)) {
        (false, true) => {
            if let Some(front) = front.and_then(|f| car.slots[f].as_mut()) {
                shift(catalogue, front, part, Kind::EngineMounts);
            }
            shift(catalogue, car, part, Kind::DriveShafts);
            let slots = car.def(catalogue).slots.clone();
            for (slot, item) in slots.iter().zip(&mut car.slots) {
                if slot.kind == Kind::Seat(crate::items::Seat::RearBench) {
                    off.extend(item.take());
                }
            }
        }
        (true, false) => {
            if let Some(front) = front.and_then(|f| car.slots[f].as_mut()) {
                shift(catalogue, &mut old, front, Kind::EngineMounts);
            }
            shift(catalogue, &mut old, car, Kind::DriveShafts);
        }
        _ => {}
    }
    car.slots[at] = Some(old);
    off
}

/// A shop's bench: the car being changed, with the trunk and what the shop holds for the
/// player. Works are done on it one after another; `finish` checks what came of them.
pub struct Bench<'a> {
    catalogue: &'a Shared,
    shop: &'a Shop,
    pub car: Item,
    pub ecu: Ecu,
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

impl<'a> Bench<'a> {
    pub fn new(catalogue: &'a Shared, shop: &'a Shop, spec: &CarSpec, held: &[Item]) -> Self {
        Self {
            catalogue,
            shop,
            car: spec.car.clone(),
            ecu: spec.ecu.clone(),
            cargo: spec.cargo.clone(),
            held: held.to_vec(),
            off: Vec::new(),
            came_off: Vec::new(),
            shipped: Vec::new(),
        }
    }

    /// Does `work`, if the rules allow it.
    pub fn work(&mut self, work: &Work) -> Result<(), String> {
        let kind = self.shop.kind;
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
                if kind == ShopKind::Tuning {
                    return Err(ONLY_SELLS.into());
                }
                if !fits_into(kind, &slot_def) {
                    return Err(format!("A {} doesn't do that", kind.title().to_lowercase()));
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
            Work::Knob { at, knob, value } => {
                let item = item_mut(&mut self.car, at).ok_or("Nothing's fitted there")?;
                let def = &catalogue.defs[item.def];
                if !knobs_at(def.kind, kind) {
                    return Err(format!(
                        "The {} isn't set at a {}",
                        def.name.to_lowercase(),
                        kind.title().to_lowercase()
                    ));
                }
                let range = def.knobs.get(usize::from(*knob)).ok_or("No such setting")?;
                if !(range.low - 1e-3..=range.high + 1e-3).contains(value) {
                    return Err(format!("{} out of range", range.name));
                }
                item.knobs[usize::from(*knob)] = value.clamp(range.low, range.high);
            }
            Work::Paint { at, paint } => {
                if kind != ShopKind::Paint {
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
                if kind != ShopKind::Dyno {
                    return Err("Tunes are loaded at a dyno".into());
                }
                let fitted = self.car.fitted(catalogue, Kind::Ecu).next();
                if let Some(Does::Ecu(e)) = fitted.map(|ecu| &ecu.def(catalogue).does)
                    && let Some(def) = catalogue.ecus.get(*e)
                    && def.model.locked
                {
                    return Err(format!("The {} is locked to its own maps", def.name));
                }
                self.ecu = (**ecu).clone();
            }
            Work::MakeWheel(supply) => {
                if kind != ShopKind::Tire || !matches!(supply, Supply::Wheel(..)) {
                    return Err("Wheels are made at tire shops".into());
                }
                let wheel = self.take(supply)?;
                if !crate::cargo::fits(catalogue, &self.car, &self.cargo, &wheel) {
                    return Err("No room in the trunk for the wheel".into());
                }
                self.cargo.push(wheel);
            }
            Work::Split { item } => {
                if kind != ShopKind::Tire {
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
                if kind != ShopKind::Engine {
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
                if !matches!(supply, Supply::Part { .. } | Supply::Assembly(_)) {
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
                        if self.shop.kind == ShopKind::Engine
                            && !engine_shop_takes(catalogue, &self.held, &part)
                        {
                            return Err(format!(
                                "{} keeps one of those for you at most",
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
                if made.absent || !self.shop.sells(&made.id) {
                    return Err(format!("{} doesn't sell that", self.shop.name));
                }
                if made.kind == Kind::Chassis {
                    return Err(format!("{} doesn't sell cars", self.shop.name));
                }
                let chassis_place = match self.car.def(catalogue).does {
                    Does::Chassis(c) => Some(c),
                    _ => None,
                };
                let variant = usize::from(*variant);
                if variant >= made.variants(catalogue, chassis_place).max(1) {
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
            Supply::Wheel(rim, tire) => {
                if self.shop.kind != ShopKind::Tire {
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
        let kind = self.shop.kind;
        if kind == ShopKind::Tuning {
            return Err(ONLY_SELLS.into());
        }
        if !fits_into(kind, &slot) {
            return Err(if slot.trades.has(Trades::TIRE) {
                "Wheels, rims and tires are fitted at tire shops".into()
            } else if slot.trades == Trades::ENGINE {
                "What's inside an engine is the engine shop's work".into()
            } else if slot.welded() {
                "That's welded in at a chassis shop".into()
            } else {
                format!(
                    "A {} doesn't fit that",
                    self.shop.kind.title().to_lowercase()
                )
            });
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
            return Err(format!("The {} doesn't go there", name(catalogue, &part)));
        }
        if !slot.takes(def) {
            let chassis = chassis_name(catalogue, &self.car);
            return Err(match crate::items::chassis_for(catalogue, def) {
                Some(c) if catalogue.chassis[c].name != chassis => {
                    format!(
                        "The {} is made for the {}",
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
                            format!(": it's made for a {made}, that's a {mount}")
                        }
                        _ => String::new(),
                    };
                    format!(
                        "The {} doesn't go on the {holder}{made}",
                        def.name.to_lowercase()
                    )
                }
            });
        }
        // An engine subframe in or out moves the engine, gearbox and drive shafts with it:
        // a car workshop's conversion (the subframe new if it sells it, else brought).
        if let [at] = *path {
            let old = item_at(&self.car, path).is_some_and(|old| engine_bay(catalogue, old));
            if (old || engine_bay(catalogue, &part)) && kind != ShopKind::Car {
                return Err(
                    "Moving the engine to the rear or back is a car workshop's work".into(),
                );
            }
            let off = convert(catalogue, &mut self.car, usize::from(at), &mut part);
            self.off.extend(off);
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
        let old = match place.take() {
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
        // by, against its arch; every brake inside its corner's rim (a corner may lack
        // either, or the tire: a bare rim rolls on).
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
            let (rim, _) = corner.rim_and_tire(catalogue);
            if let (Some(Does::Brake(brake)), Some(rim)) =
                (corner.brake.map(|brake| &brake.def(catalogue).does), rim)
                && rim.diameter < brake.min_rim
            {
                return Err(format!(
                    "{}: the brake needs at least {}\" rims",
                    crate::items::CORNERS[n],
                    brake.min_rim
                ));
            }
        }
        // The tune goes with the ECU of an engine that runs; one that doesn't keeps the
        // tune it had (an ECU that can't fire all its cylinders, no ECU at all, or no
        // injectors for an injected one leave it dead or unable to start).
        if parts.runs() {
            let ecu = parts.ecu_def();
            let cylinders = parts.hardware().cylinders;
            match &ecu.tune {
                // A locked ECU runs its own maps.
                Some(tune) if ecu.model.locked => self.ecu = tune.clone(),
                // Another ECU runs the same tune as far as it goes.
                _ => {
                    self.ecu.model = ecu.model;
                    if self.ecu.cylinders != cylinders {
                        return Err("The tune is for another number of cylinders".into());
                    }
                }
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
        if self.shop.kind == ShopKind::Engine && engines_over(catalogue, &self.held) {
            return Err(format!(
                "{} keeps one engine and one long block for you at most: take the other \
                 along, or ship it home first",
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
        return Some(format!("The {} needs a {need}", part.to_lowercase()));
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
});

tagged!(Dest {
    0 => Trunk,
    1 => Here,
    2 => Ship(shop),
});

/// What a tuning shop says to a fit or a part taken off.
pub const ONLY_SELLS: &str =
    "Tuning shops only sell parts: a car workshop fits them (bring them, or have them shipped)";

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

/// `trim` with the supercharger `charger` (a family's Roots blower, `h.roots-blower`, on its
/// blower manifold with the bonnet it needs, or `turbocharger.centrifugal-supercharger`)
/// fitted at a car workshop as a player
/// would, a factory turbo taken off first, and the ECU `ecu` in place of its own if one is
/// named: for tests.
#[cfg(test)]
pub fn supercharged(catalogue: &Shared, trim: &str, charger: &str, ecu: Option<&str>) -> CarSpec {
    let setup = crate::car::CarSetup::of_trim(catalogue, trim).expect("a trim");
    let before = CarSpec::of(&setup);
    let shop = Shop {
        kind: ShopKind::Car,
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
        let chassis = trim.split('.').next().unwrap_or_default();
        bench
            .work(&Work::Fit {
                slots: vec![at(Kind::Body(crate::items::Panel::Bonnet))],
                supply: new(&format!("{chassis}.bonnet.cut-out")),
                keep: Vec::new(),
            })
            .unwrap();
    }
    if let Some(family) = charger.strip_suffix(".roots-blower") {
        // The family's blower manifold in place of the intake manifold (its throttle body
        // and injectors move over), the blower on it.
        let intake = at(Kind::EnginePart(crate::catalogue::items::INTAKE_MANIFOLD));
        bench
            .work(&Work::Fit {
                slots: vec![intake.clone()],
                supply: new(&format!("{family}.blower-manifold")),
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
    bench.finish().unwrap().spec
}

/// `trim`'s stock car with the new part `id` fitted in its slot of `kind` at a car workshop
/// selling everything (for tests elsewhere).
#[cfg(test)]
pub fn with_part(catalogue: &Shared, trim: &str, kind: Kind, id: &str) -> CarSpec {
    let setup = crate::car::CarSetup::of_trim(catalogue, trim).expect("a trim");
    let before = CarSpec::of(&setup);
    let shop = Shop {
        kind: ShopKind::Car,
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

/// `trim`'s stock car with its engine moved to the rear: the chassis' engine subframe
/// fitted at a car workshop (for tests elsewhere).
#[cfg(test)]
pub fn mid_engined(catalogue: &Shared, trim: &str) -> CarSpec {
    let setup = crate::car::CarSetup::of_trim(catalogue, trim).expect("a trim");
    let before = CarSpec::of(&setup);
    let id = format!(
        "{}.rear-subframe.engine",
        trim.split('.').next().unwrap_or_default()
    );
    let shop = Shop {
        kind: ShopKind::Car,
        name: "Workshop".into(),
        at: Default::default(),
        heading: 0.0,
        sells: vec![id.clone()],
    };
    let slots = &before.car.def(catalogue).slots;
    let at = (slots.iter())
        .position(|slot| slot.kind == Kind::RearSubframe)
        .unwrap();
    let def = crate::items::by_id(catalogue, &id).expect("an engine subframe");
    let mut bench = Bench::new(catalogue, &shop, &before, &[]);
    bench
        .work(&Work::Fit {
            slots: vec![vec![at as u8]],
            supply: Supply::Part {
                def: def as u16,
                variant: 0,
                paint: 0,
            },
            keep: Vec::new(),
        })
        .unwrap();
    bench.finish().unwrap().spec
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::car::CarSetup;
    use crate::catalogue::builtin;
    use crate::items::{Panel, Seat};
    use crate::maths;
    use crate::net::wire::{decode, encode};
    use crate::physics::engine::parts::Fitted;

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
        CarSpec::of(&CarSetup::factory(0, option))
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
    /// again), the broken ones come off as they are; a tuning shop has stronger ones.
    #[test]
    fn a_workshop_mends_broken_drive_shafts() {
        let catalogue = builtin();
        let before = spec(1);
        let at = slots_of(&catalogue, &before.car, Kind::DriveShafts);
        assert_eq!(at.len(), 1);
        let mut broken = before.clone();
        let mut condition = crate::saved::Condition::of_parts(&catalogue, &broken.car, 40.0, 95.0);
        condition.shafts[0] = 1.0;
        condition.put_on(&catalogue, &mut broken.car);
        let workshop = shop(ShopKind::Car, &["vireo.drive-shafts"]);
        let fit = |id: &str| Work::Fit {
            slots: vec![at.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &workshop, &broken, &[fit("vireo.drive-shafts")]).unwrap();
        let now = crate::saved::Condition::of_parts(&catalogue, &done.spec.car, 40.0, 95.0);
        assert_eq!(now.shafts, [0.0; 3]);
        let off: Vec<&Item> = done.spec.cargo.iter().chain(&done.held).collect();
        assert!(off.iter().any(|shafts| shafts.wear == [1.0]), "{off:?}");
        assert!(
            run(
                &catalogue,
                &workshop,
                &broken,
                &[fit("vireo.drive-shafts.race")]
            )
            .is_err()
        );
        let tuning = shop(ShopKind::Car, &["vireo.drive-shafts.*"]);
        let done = run(
            &catalogue,
            &tuning,
            &broken,
            &[fit("vireo.drive-shafts.race")],
        )
        .unwrap();
        let line = crate::items::driveline(&catalogue, &done.spec.car);
        let stock = crate::items::driveline(&catalogue, &before.car);
        assert!(line.shafts[0] > 2.0 * stock.shafts[0], "{:?}", line.shafts);
    }

    #[test]
    fn a_workshop_fits_what_it_sells_and_the_old_part_goes_into_the_trunk() {
        let catalogue = builtin();
        let before = spec(0);
        let workshop = shop(ShopKind::Car, &["clutch.*", "seat.*"]);
        let clutch = slots_of(&catalogue, &before.car, Kind::Clutch);
        let fit = Work::Fit {
            slots: vec![clutch.clone()],
            supply: new(&catalogue, "clutch.race"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &workshop, &before, std::slice::from_ref(&fit)).unwrap();
        assert_eq!(done.spec.build.clutch, 2);
        let carried: Vec<&str> = (done.spec.cargo.iter())
            .map(|item| item.def(&catalogue).id.as_str())
            .collect();
        assert_eq!(carried, ["clutch.stock"]);
        // A shop that doesn't sell it, or doesn't fit parts, refuses.
        let other = shop(ShopKind::Car, &["seat.*"]);
        assert!(run(&catalogue, &other, &before, std::slice::from_ref(&fit)).is_err());
        let paint = shop(ShopKind::Paint, &["clutch.*"]);
        assert!(run(&catalogue, &paint, &before, &[fit]).is_err());
    }

    #[test]
    fn a_big_brake_needs_a_big_rim() {
        let catalogue = builtin();
        let workshop = shop(ShopKind::Car, &["vireo.brake.*"]);
        let fit = |option: usize| {
            let before = spec(option);
            let brakes = slots_of(&catalogue, &before.car, Kind::Brake);
            let work = Work::Fit {
                slots: vec![vec![brakes[0]], vec![brakes[1]]],
                supply: new(&catalogue, "vireo.brake.front-big"),
                keep: Vec::new(),
            };
            run(&catalogue, &workshop, &before, &[work])
        };
        // The 1.6's 14" steel rims don't clear it, the 2.0's 15" alloys do.
        let err = fit(0).unwrap_err();
        assert!(err.contains("15\""), "{err}");
        let done = fit(1).unwrap();
        let setup = done
            .spec
            .setup_with(crate::physics::engine::maps::EngineMaps::blank());
        assert!(setup.brakes[0].torque > CarSetup::factory(0, 1).brakes[0].torque);
    }

    /// Every road car has a horn slot with its stock horn (the race car none); the repo's
    /// car workshops offer every horn for it, any fits, and it comes off (the slot left
    /// empty, which a saved car keeps).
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
        let workshops: Vec<Shop> = (crate::shops::parse(crate::shops::LIST).unwrap())
            .into_iter()
            .filter(|shop| shop.kind == ShopKind::Car)
            .collect();
        assert!(!workshops.is_empty());
        for trim in
            (catalogue.trims.iter()).filter(|trim| Horn::of(&catalogue, &trim.car).is_some())
        {
            let before = CarSpec::of(&CarSetup::of_trim(&catalogue, &trim.id).unwrap());
            let at = slots_of(&catalogue, &before.car, Kind::Horn);
            let slot = slot_at(&catalogue, &before.car, &at).unwrap();
            for shop in &workshops {
                let horns = wares(&catalogue, shop, slot);
                assert_eq!(horns.len(), Horn::ALL.len(), "{} at {}", trim.id, shop.name);
            }
            for horn in Horn::ALL {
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
            CarSetup::factory(0, 0),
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
        let tuning = shop(ShopKind::Car, &["knuckle.modified"]);
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "harlow.5-0").unwrap());
        let knuckles = slots_of(&catalogue, &before.car, Kind::Knuckle);
        assert_eq!(knuckles.len(), 2);
        let standard = before.setup_with(crate::physics::engine::maps::EngineMaps::blank());
        assert_eq!(standard.max_steer, 0.52);
        let fit = |slots: &[u8]| Work::Fit {
            slots: slots.iter().map(|&at| vec![at]).collect(),
            supply: new(&catalogue, "knuckle.modified"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &tuning, &before, &[fit(&knuckles)]).unwrap();
        let modified = (done.spec).setup_with(crate::physics::engine::maps::EngineMaps::blank());
        assert_eq!(modified.max_steer, 0.52 * 1.5);
        let heavier = modified.front.unsprung_mass - standard.front.unsprung_mass;
        assert!((heavier - 0.5).abs() < 1e-4, "{heavier} kg");
        assert_eq!(modified.rear.unsprung_mass, standard.rear.unsprung_mass);
        let err = run(&catalogue, &tuning, &before, &[fit(&knuckles[..1])]).unwrap_err();
        assert!(err.contains("same kind"), "{err}");
        // Only the tuning shop sells them; car workshops the standard ones.
        let workshop = shop(ShopKind::Car, &["knuckle.standard"]);
        assert!(run(&catalogue, &workshop, &before, &[fit(&knuckles)]).is_err());
    }

    /// Every road car leaves the factory on rubber bushings, which give as the chassis
    /// says, as does a car whose bushings are out; polyurethane ones fitted at a car
    /// workshop give `POLYURETHANE` of it, front and rear, weighing nothing more.
    #[test]
    fn polyurethane_bushings_give_less() {
        let catalogue = builtin();
        let workshop = shop(ShopKind::Car, &["bushings.*"]);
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
            supply: new(&catalogue, "bushings.polyurethane"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &workshop, &before, &[fit]).unwrap();
        let poly = done.spec.setup_with(blank());
        let factor = crate::catalogue::items::POLYURETHANE;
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

    /// Camber and caster plates fitted at a car workshop let the alignment shop set the
    /// front camber `PLATE_CAMBER` past the kit's reach and the caster within `CASTERS`;
    /// without them it refuses both. Taken off, the camber comes back within the kit's
    /// and the caster to the chassis'.
    #[test]
    fn camber_plates_allow_more_camber_and_caster() {
        use crate::catalogue::items::PLATE_CAMBER;
        use crate::chassis::CASTERS;
        let catalogue = builtin();
        let aligner = shop(ShopKind::Alignment, &[]);
        let workshop = shop(ShopKind::Car, &["plates.*"]);
        let before = spec(0);
        let damper = slots_of(&catalogue, &before.car, Kind::Damper)[0];
        let plates = slots_of(&catalogue, &before.car, Kind::Plates);
        assert_eq!(plates.len(), 1);
        let knob = |at: u8, value: f32| Work::Knob {
            at: vec![at],
            knob: 0,
            value,
        };
        let kit = before.build.camber_range(0);
        let past = *kit.start() - 0.8 * PLATE_CAMBER;
        assert_eq!((before.build.plates, before.build.caster), (None, 0.0));
        assert!(run(&catalogue, &aligner, &before, &[knob(damper, past)]).is_err());
        let fit = Work::Fit {
            slots: vec![plates.clone()],
            supply: new(&catalogue, "plates.camber-caster"),
            keep: Vec::new(),
        };
        let fitted = run(&catalogue, &workshop, &before, &[fit]).unwrap().spec;
        assert_eq!(fitted.build.plates, Some(PLATE_CAMBER));
        assert_eq!(fitted.build.caster, 0.0);
        // The rear's camber stays the kit's.
        assert_eq!(fitted.build.camber_range(1), before.build.camber_range(1));
        let set = [knob(damper, past), knob(plates[0], *CASTERS.end())];
        let done = run(&catalogue, &aligner, &fitted, &set).unwrap().spec;
        assert_eq!(done.build.camber[0], past);
        assert_eq!(done.build.caster, *CASTERS.end());
        let setup = done.setup_with(crate::physics::engine::maps::EngineMaps::blank());
        let caster = done.build.chassis().caster + CASTERS.end();
        assert!((setup.front.geometry.caster - caster.to_radians()).abs() < 1e-6);
        // Not past the plates' either.
        let far = *kit.start() - PLATE_CAMBER - 0.3;
        assert!(run(&catalogue, &aligner, &fitted, &[knob(damper, far)]).is_err());
        let too_much = knob(plates[0], CASTERS.end() + 0.5);
        assert!(run(&catalogue, &aligner, &fitted, &[too_much]).is_err());
        // Taken off.
        let off = Work::Remove {
            slot: plates.clone(),
        };
        let bare = run(&catalogue, &workshop, &done, &[off]).unwrap().spec;
        assert_eq!((bare.build.plates, bare.build.caster), (None, 0.0));
        assert_eq!(bare.build.camber[0], *kit.start());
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
        assert!(run(&catalogue, &aligner, &stock, &[knob(damper, 2, 1.0)]).is_err());
        // The drift trim's track kit, its front dampers 2 clicks softer in bump and 3
        // harder in rebound.
        let drift = CarSpec::of(&CarSetup::of_trim(&catalogue, "harlow.5-0-drift").unwrap());
        assert_eq!(drift.build.dampers, [Some([0.0; 2]); 2]);
        let dampers = slots_of(&catalogue, &drift.car, Kind::Damper);
        let set: Vec<Work> = (dampers[..2].iter())
            .flat_map(|&at| [knob(at, 2, -2.0), knob(at, 3, 3.0)])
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

    #[test]
    fn a_gearbox_keeps_its_final_drive_and_differential() {
        let catalogue = builtin();
        let before = spec(1);
        let workshop = shop(ShopKind::Car, &["gearbox.*"]);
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
        assert_eq!(done.spec.build.gearbox, 1);
        let line = crate::items::driveline(&catalogue, &done.spec.car);
        assert_eq!(
            line.differentials[0],
            crate::physics::drivetrain::Differential::LIMITED_SLIP
        );
        assert_eq!(done.spec.build.final_drive, before.build.final_drive);
    }

    /// The hatch made all-wheel drive a piece at a time: every step drives (the rear axle
    /// undriven until the prop shaft links it), a prop shaft needs a tunnel and something at
    /// both ends, and the tunnel kit goes in at car workshops.
    #[test]
    fn the_hatch_is_made_all_wheel_drive_a_piece_at_a_time() {
        use crate::physics::drivetrain::Drive;
        let catalogue = builtin();
        let tessel = catalogue.find_chassis("Tessel").unwrap();
        let before = CarSpec::of(&CarSetup::factory(tessel, 0));
        let workshop = shop(
            ShopKind::Car,
            &["tessel.*", "gearbox.*", "differential.*", "centre.*"],
        );
        let tuning = shop(ShopKind::Car, &["tessel.*"]);
        let at = |kind| slots_of(&catalogue, &before.car, kind);
        let fit = |slot: Vec<u8>, id: &str| Work::Fit {
            slots: vec![slot],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let drive = |spec: &CarSpec| crate::items::driveline(&catalogue, &spec.car).drive;
        assert_eq!(drive(&before), Drive::Front);
        // The prop shaft wants the tunnel; the floor tunnel is welded in at a chassis shop
        // (in the car's paint, for good).
        let prop = fit(at(Kind::PropShaft), "tessel.prop-shaft");
        let why = run(&catalogue, &workshop, &before, std::slice::from_ref(&prop)).unwrap_err();
        assert!(why.contains("tunnel"), "{why}");
        let tunnel = fit(at(Kind::Tunnel), "tessel.tunnel");
        assert!(run(&catalogue, &tuning, &before, std::slice::from_ref(&tunnel)).is_err());
        let chassis_shop = shop(ShopKind::Chassis, &["tessel.tunnel"]);
        let mut spec = run(
            &catalogue,
            &chassis_shop,
            &before,
            std::slice::from_ref(&tunnel),
        )
        .unwrap()
        .spec;
        let off = Work::Remove {
            slot: at(Kind::Tunnel),
        };
        assert!(run(&catalogue, &chassis_shop, &spec, std::slice::from_ref(&off)).is_err());
        assert!(
            run(
                &catalogue,
                &chassis_shop,
                &spec,
                std::slice::from_ref(&tunnel)
            )
            .is_err()
        );
        // With the tunnel but the front-drive gearbox, nothing turns the prop shaft: it goes
        // in all the same, turning nothing.
        let idle = run(&catalogue, &workshop, &spec, std::slice::from_ref(&prop)).unwrap();
        let line = crate::items::driveline(&catalogue, &idle.spec.car);
        assert_eq!(line.drive, Drive::Front);
        assert!(line.driven);
        assert!(line.problem.unwrap().contains("nothing to turn it"));
        // A piece at a time, each a car that drives its front wheels.
        let subframe = at(Kind::RearSubframe)[0];
        for work in [
            fit(at(Kind::Gearbox), "gearbox.k-5-speed-awd-transverse"),
            fit(under(&at(Kind::Gearbox), &[2]), "centre.reactive"),
            fit(vec![subframe], "tessel.rear-subframe.awd"),
            fit(vec![subframe, 0], "differential.open"),
        ] {
            spec = run(&catalogue, &workshop, &spec, &[work]).unwrap().spec;
            assert_eq!(drive(&spec), Drive::Front);
        }
        // Without the drive shafts the prop shaft has nothing to drive.
        let idle = run(&catalogue, &workshop, &spec, std::slice::from_ref(&prop)).unwrap();
        let line = crate::items::driveline(&catalogue, &idle.spec.car);
        assert_eq!(line.drive, Drive::Front);
        assert!(line.problem.unwrap().contains("nothing to drive"));
        let shafts = fit(vec![subframe, 1], "tessel.rear-drive-shafts");
        spec = run(&catalogue, &workshop, &spec, &[shafts]).unwrap().spec;
        spec = run(&catalogue, &workshop, &spec, &[prop]).unwrap().spec;
        // All four, through the AWD gearbox's stock reactive coupling.
        assert_eq!(drive(&spec), Drive::All { front: 1.0 });
        let gearbox = spec.car.find(&catalogue, Kind::Gearbox).unwrap();
        let centre = gearbox.fitted(&catalogue, Kind::Centre).next().unwrap();
        assert_eq!(centre.def(&catalogue).id, "centre.reactive");
        // The front-drive gearbox back in with the prop shaft still there drives the front
        // only.
        let back = fit(at(Kind::Gearbox), "gearbox.k-5-speed-transverse");
        let front = run(&catalogue, &workshop, &spec, std::slice::from_ref(&back)).unwrap();
        assert_eq!(drive(&front.spec), Drive::Front);
        // The rear's parts weigh what they weigh: about 60 kg more than before.
        let setup = |spec: &CarSpec| {
            let (build, parts) = spec.car.resolve(&catalogue).unwrap();
            let engine = crate::physics::engine::EngineBuild::of_parts(&parts);
            CarSetup::with_car(build, parts, engine, spec.car.clone())
        };
        let gained = setup(&spec).kerb_mass_with(0.0) - setup(&before).kerb_mass_with(0.0);
        assert!((55.0..80.0).contains(&gained), "{gained} kg");
    }

    /// The saloon made all-wheel drive at the repo's chassis shop and car workshop, then given
    /// limited slips front and rear bought at its tuning shop (into the trunk) and fitted at
    /// the car workshop: it drives all four wheels and pulls away on a meadow better than it
    /// did.
    #[test]
    fn the_saloon_converts_at_the_shops_and_drives_all_four() {
        use crate::physics::drivetrain::{Differential, Drive};
        let catalogue = builtin();
        let shops = crate::shops::parse(crate::shops::LIST).unwrap();
        let named = |name: &str| shops.iter().find(|shop| shop.name == name).unwrap();
        let (workshop, tuning) = (named("Werkstatt Knockäcker"), named("Tuning Bastei"));
        let welder = named("Karosseriebau Knockäcker");
        let aldine = catalogue.find_chassis("Aldine").unwrap();
        let before = CarSpec::of(&CarSetup::factory(aldine, 1));
        let at = |kind| slots_of(&catalogue, &before.car, kind);
        let fit = |slot: Vec<u8>, id: &str| Work::Fit {
            slots: vec![slot],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let (gearbox, subframe) = (at(Kind::Gearbox), at(Kind::RearSubframe)[0]);
        let works = [
            fit(gearbox.clone(), "gearbox.k-5-speed-awd-transverse"),
            fit(under(&gearbox, &[2]), "centre.reactive"),
            fit(vec![subframe], "aldine.rear-subframe.awd"),
            fit(vec![subframe, 0], "differential.open"),
            fit(vec![subframe, 1], "aldine.rear-drive-shafts"),
            fit(at(Kind::PropShaft), "aldine.prop-shaft"),
        ];
        let tunnel = [fit(at(Kind::Tunnel), "aldine.tunnel")];
        let welded = run(&catalogue, welder, &before, &tunnel).unwrap().spec;
        let awd = run(&catalogue, workshop, &welded, &works).unwrap().spec;
        let buy = Work::Buy {
            supply: new(&catalogue, "differential.limited-slip"),
            to: Dest::Trunk,
        };
        let had = awd.cargo.len();
        let awd = run(&catalogue, tuning, &awd, &[buy.clone(), buy])
            .unwrap()
            .spec;
        assert_eq!(awd.cargo.len(), had + 2);
        // (The first taken from the trunk, the other is where it was.)
        let lsd = [under(&gearbox, &[1]), vec![subframe, 0]].map(|slot| Work::Fit {
            slots: vec![slot],
            supply: Supply::Trunk(had as u16),
            keep: Vec::new(),
        });
        let awd = run(&catalogue, workshop, &awd, &lsd).unwrap().spec;
        let line = crate::items::driveline(&catalogue, &awd.car);
        assert_eq!(line.drive, Drive::All { front: 1.0 });
        assert_eq!(line.differentials, [Differential::LIMITED_SLIP; 2]);
        // On a meadow, floored with traction control.
        let terrain = crate::terrain::Terrain::flat_meadow();
        let speed = |spec: &CarSpec| {
            let (build, parts) = spec.car.resolve(&catalogue).unwrap();
            let engine = crate::physics::engine::EngineBuild::of_parts(&parts);
            let setup = CarSetup::with_car(build, parts, engine, spec.car.clone());
            let mut car = crate::car::Car::spawn_at(setup, &terrain, 50.0, 300.0, 0.0);
            car.warm_tires();
            car.parking_brake = false;
            car.drivetrain.automatic = true;
            car.drivetrain.shift_to(&car.setup.engine, 1);
            car.controls.throttle = 1.0;
            for _ in 0..(4.0 / crate::sim::STEP) as usize {
                crate::sim::step_car(&mut car, &terrain, crate::sim::STEP);
            }
            car.forward_speed().abs()
        };
        let (front, all) = (speed(&before), speed(&awd));
        println!("the saloon on a meadow in 4 s: {front:.1} m/s, converted {all:.1}");
        assert!(all > front + 2.0, "{all} against {front}");
    }

    /// The hot hatch with its engine behind the seats (`tessel.rear-subframe.engine`,
    /// bought at a tuning shop, which refuses to fit it, and fitted brought at a car
    /// workshop): its engine, gearbox and front drive shafts move into the subframe in one
    /// fit, the rear bench comes out, the rear wheels are driven and the weight moves back;
    /// a second engine, the gearbox or shafts left at the front, the rear bench back in are
    /// refused; it reads back from the wire and a saved file, and goes back to the front
    /// with the factory subframe.
    #[test]
    fn the_hatch_gets_its_engine_behind_the_seats() {
        use crate::physics::drivetrain::{Differential, Drive};
        let catalogue = builtin();
        let before = CarSpec::of(&CarSetup::of_trim(&catalogue, "tessel.2-0r").unwrap());
        let at = |kind| slots_of(&catalogue, &before.car, kind);
        let subframe = at(Kind::RearSubframe)[0];
        let fit = |slot: Vec<u8>, id: &str| Work::Fit {
            slots: vec![slot],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let convert = fit(vec![subframe], "tessel.rear-subframe.engine");
        let seller = shop(ShopKind::Tuning, &["*"]);
        let why = run(&catalogue, &seller, &before, std::slice::from_ref(&convert));
        assert_eq!(why.unwrap_err(), ONLY_SELLS);
        // Bought there, held (it's big), then fitted at a car workshop selling none.
        let buy = Work::Buy {
            supply: new(&catalogue, "tessel.rear-subframe.engine"),
            to: Dest::Here,
        };
        let bought = run(&catalogue, &seller, &before, &[buy]).unwrap();
        assert_eq!(bought.held.len(), 1);
        let workshop = shop(ShopKind::Car, &[]);
        let brought = Work::Fit {
            slots: vec![vec![subframe]],
            supply: Supply::Held(0),
            keep: Vec::new(),
        };
        let mut bench = Bench::new(&catalogue, &workshop, &bought.spec, &bought.held);
        bench.work(&brought).unwrap();
        let done = bench.finish().unwrap();
        let mid = done.spec;
        let car = &mid.car;
        let subframe_at = at(Kind::FrontSubframe)[0];
        assert!(car.slots[usize::from(subframe_at)].as_ref().unwrap().slots[0].is_none());
        assert!(car.fitted(&catalogue, Kind::DriveShafts).next().is_none());
        let holder = crate::items::powertrain(&catalogue, car);
        assert!(!std::ptr::eq(holder, car));
        assert_eq!(holder.slots.iter().flatten().count(), 2);
        let bench = Kind::Seat(Seat::RearBench);
        assert!(car.fitted(&catalogue, bench).next().is_none());
        // Into the trunk if there's room left, else held.
        let off = mid.cargo.iter().chain(&done.held);
        assert!(off.clone().any(|item| item.def(&catalogue).kind == bench));
        assert_eq!(mid.build.bay().place, "middle, transverse");
        let line = crate::items::driveline(&catalogue, car);
        assert_eq!(line.drive, Drive::Rear);
        assert_eq!(line.differentials[1], Differential::LIMITED_SLIP);
        assert!(line.shafts[0].is_infinite() && line.shafts[1] == 1850.0);
        // The weight moves back; the K20R's long tubes still fit (no maps to bake).
        let (old, new) = (before.setup(), mid.setup());
        assert_eq!(old.engine.parts.hardware(), new.engine.parts.hardware());
        let front = |setup: &CarSetup| setup.kerb_front_weight_with(setup.tank.litres);
        let full = |setup: &CarSetup| setup.kerb_mass_with(setup.tank.litres);
        println!(
            "Tessel 2.0R: {:.0} kg, {:.1} % front; mid-engined {:.0} kg, {:.1} % front",
            full(&old),
            100.0 * front(&old),
            full(&new),
            100.0 * front(&new)
        );
        assert!((0.42..0.5).contains(&front(&new)), "{}", front(&new));
        assert!(new.inertia.y > old.inertia.y * 0.9);
        // The bay takes the hold's room where the bench was and the trunk's front.
        let mut benchless = before.car.clone();
        benchless.slots[usize::from(at(bench)[0])] = None;
        let room = |car: &Item| crate::cargo::grid(&catalogue, car).unwrap().room();
        assert!(
            room(car) < room(&benchless) / 2,
            "{} {}",
            room(car),
            room(&benchless)
        );
        // One engine to a car, nothing left at the front to turn.
        let k20 = catalogue
            .assemblies
            .iter()
            .position(|a| a.id == "engine.k20")
            .unwrap();
        let any = shop(ShopKind::Car, &["*"]);
        let refused = |works: &[Work], says: &str| {
            let why = run(&catalogue, &any, &mid, works).unwrap_err();
            assert!(why.contains(says), "{why}");
        };
        let engine = Work::Fit {
            slots: vec![vec![subframe_at, 0, 0]],
            supply: Supply::Assembly(k20 as u16),
            keep: Vec::new(),
        };
        let mounts = fit(vec![subframe_at, 0], "tessel.engine-mounts.k-series");
        refused(&[mounts, engine], "One engine to a car");
        refused(&[fit(at(bench), "rear-bench.stock")], "rear bench's place");
        // Front drive shafts turn nothing with the engine at the rear; without the
        // subframe's drive shafts nothing drives the wheels. Both are cars all the same.
        let idle = |works: &[Work]| run(&catalogue, &any, &mid, works).unwrap().spec;
        let front = idle(&[fit(at(Kind::DriveShafts), "tessel.drive-shafts")]);
        let line = crate::items::driveline(&catalogue, &front.car);
        assert!(line.driven && line.drive == Drive::Rear);
        let shafts = vec![subframe, 1];
        let undriven = idle(&[Work::Remove { slot: shafts }]);
        let line = crate::items::driveline(&catalogue, &undriven.car);
        assert!(!line.driven);
        assert!(line.problem.unwrap().contains("Nothing drives the wheels"));
        // Car workshops work on what's in it as on the front's: another gearbox.
        let gearbox = fit(
            slots_of(&catalogue, &mid.car, Kind::Gearbox),
            "gearbox.k-5-speed-transverse",
        );
        let swapped = run(&catalogue, &any, &mid, &[gearbox]).unwrap().spec;
        assert_eq!(swapped.build.gearbox().name, "K 5-speed (transverse)");
        // On the wire and saved, as it is.
        let bytes = encode(&mid);
        let read: CarSpec = crate::net::wire::decode_with(&bytes, Some(&catalogue)).unwrap();
        assert_eq!(read, mid);
        let condition = crate::saved::Condition::of_parts(&catalogue, &mid.car, 40.0, 95.0);
        let text = crate::saved::write(&catalogue, &mid, &condition);
        let (saved, _) = crate::saved::read(&catalogue, &text).unwrap();
        assert_eq!(saved.car, mid.car);
        assert_eq!(saved.build, mid.build);
        // Back to the front with the factory subframe (the bench stays where it went).
        let back = fit(vec![subframe], "tessel.rear-subframe");
        let back = run(&catalogue, &any, &mid, &[back]).unwrap().spec;
        assert_eq!(back.build, before.build);
        let mut expected = benchless;
        expected.slots[usize::from(subframe)] = before.car.slots[usize::from(subframe)].clone();
        assert_eq!(back.car, expected);
        assert_eq!(
            crate::items::driveline(&catalogue, &back.car).drive,
            Drive::Front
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
        let workshop = shop(ShopKind::Car, &["merrow.*", "differential.*"]);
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
        // An open differential at the back instead is fine.
        let subframe = slots_of(&catalogue, &before.car, Kind::RearSubframe)[0];
        let open = Work::Fit {
            slots: vec![vec![subframe, 0]],
            supply: new(&catalogue, "differential.open"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &workshop, &before, &[open]).unwrap();
        let line = crate::items::driveline(&catalogue, &done.spec.car);
        assert_eq!(line.differentials[1], Differential::OPEN);
        let vireo = spec(0);
        assert!(slots_of(&catalogue, &vireo.car, Kind::PropShaft).is_empty());
        assert!(slots_of(&catalogue, &vireo.car, Kind::Tunnel).is_empty());
    }

    #[test]
    fn a_k_gearbox_doesnt_go_on_a_b_engine() {
        let catalogue = builtin();
        let before = spec(2);
        let workshop = shop(ShopKind::Car, &["gearbox.*", "adapter-plate.*"]);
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
        // No plate helps, and a transverse gearbox has no place for one.
        let after = with_fitted(
            &catalogue,
            &before.car,
            &gearbox,
            Item::new(
                &catalogue,
                def(&catalogue, "gearbox.k-5-speed-transverse").into(),
                0,
            ),
            ShopKind::Car,
            &[],
        )
        .unwrap();
        let misbolt = crate::items::drivetrain_misfit(&catalogue, &after).unwrap();
        assert_eq!(misbolt.fix, None);
        assert_eq!(adapter_slot(&catalogue, &after), None);
        // The B close-ratio box goes on.
        let done = run(
            &catalogue,
            &workshop,
            &before,
            &[fit("gearbox.6-speed-close-ratio-transverse")],
        )
        .unwrap();
        assert_eq!(done.spec.build.gearbox, 1);
    }

    /// A stock ECU is locked to its factory's maps, on whatever engine; a programmable one
    /// takes a tune; neither fires more cylinders than it's made for (the engine is dead
    /// with it, the tune kept).
    #[test]
    fn stock_ecus_are_locked_and_ecus_fire_their_cylinders() {
        let catalogue = builtin();
        let before = spec(0);
        let ecu_slot = vec![slots_of(&catalogue, &before.car, Kind::Ecu)[0]];
        let engine = slots_of(&catalogue, &before.car, Kind::LongBlock);
        let dyno = shop(ShopKind::Dyno, &[]);
        let mut tuned = before.ecu.clone();
        tuned.rev_limit -= 500.0;
        let tune = Work::Tune(Box::new(tuned.clone()));
        let err = run(&catalogue, &dyno, &before, std::slice::from_ref(&tune)).unwrap_err();
        assert!(err.contains("locked"), "{err}");
        let workshop = shop(ShopKind::Car, &["*"]);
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
        assert!(!triple.ecu.model.locked);
        let short = run(&catalogue, &workshop, &before, &[fit("ecu.t15")])
            .unwrap()
            .spec;
        assert!(!short.parts.runs());
        let why = crate::items::engine_lacks(&catalogue, &short.car).unwrap();
        assert!(why.contains("4 cylinders"), "{why}");
        // Four cylinders' ECU and the V10.
        let v10 = CarSpec::of(&CarSetup::factory(1, 0));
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

    /// The sixties V8's carburettor gives way to the fuel injection conversion; without
    /// injectors (it comes without) the engine has no fuel (it won't start).
    #[test]
    fn injection_needs_injectors() {
        let catalogue = builtin();
        let corwin = (catalogue.chassis.iter())
            .position(|c| c.name == "Corwin")
            .unwrap();
        let before = CarSpec::of(&CarSetup::factory(corwin, 0));
        assert!(before.parts.hardware().injectors.is_none());
        let tuning = shop(ShopKind::Car, &["*"]);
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
        let catalogue = builtin();
        let before = spec(0);
        let workshop = shop(ShopKind::Car, &["*"]);
        let engine = slots_of(&catalogue, &before.car, Kind::LongBlock);
        let wheel = slots_of(&catalogue, &before.car, Kind::Wheel)[0];
        let pistons = Work::Fit {
            slots: vec![in_block(&catalogue, &before.car, "pistons.b16.race-forged").0],
            supply: new(&catalogue, "pistons.b16.race-forged"),
            keep: Vec::new(),
        };
        let err = run(&catalogue, &workshop, &before, &[pistons]).unwrap_err();
        assert!(err.contains("engine shop"), "{err}");
        let tire = Work::Fit {
            slots: vec![vec![wheel, 1]],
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
        "b16",
        "b20",
        "camshafts.*",
    ];

    #[test]
    fn phasers_and_switching_cams_need_overhead_cams() {
        let catalogue = builtin();
        let before = spec(0);
        let engines = shop(ShopKind::Engine, &["*"]);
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
        let pushrods = crate::catalogue::builtin_changed(|c| {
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
        let catalogue = builtin();
        let mut before = spec(0);
        // Worn pistons, as the car was.
        let mut condition = crate::saved::Condition::of_parts(&catalogue, &before.car, 30.0, 95.0);
        condition.damage.cylinders[2].piston = 0.6;
        condition.damage.cylinders[0].rod = 0.2;
        condition.put_on(&catalogue, &mut before.car);
        let engines = shop(ShopKind::Engine, ENGINE_SHOP);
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
        let now = crate::saved::Condition::of_parts(&catalogue, &done.spec.car, 30.0, 95.0);
        assert_eq!(now.damage.cylinders[2].piston, 0.0);
        assert_eq!(now.damage.cylinders[0].rod, 0.2);
        let old: Vec<&Item> = done.spec.cargo.iter().chain(&done.held).collect();
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].wear, [0.0, 0.0, 0.6]);
        // Nothing but long blocks: no clutch, no bolt-ons.
        let clutch = Work::Fit {
            slots: vec![slots_of(&catalogue, &before.car, Kind::Clutch)],
            supply: new(&catalogue, "clutch.race"),
            keep: Vec::new(),
        };
        let all = shop(ShopKind::Engine, &["*"]);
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
        let done = run(&catalogue, &engines, &before, &[swap("b16")]).unwrap();
        assert_eq!(done.spec.cargo.len() + done.held.len(), 1);
        let swapped = crate::saved::Condition::of_parts(&catalogue, &done.spec.car, 30.0, 95.0);
        assert_eq!(swapped.damage.cylinders[0].rod, 0.2);
        let bare = run(&catalogue, &engines, &before, &[swap("b20")]).unwrap();
        assert!(!bare.spec.parts.runs());
        let why = crate::items::engine_lacks(&catalogue, &bare.spec.car).unwrap();
        assert!(why.contains("crankshaft"), "{why}");
    }

    /// A Roots blower goes only on its family's blower manifold, in place of the intake
    /// manifold, and needs a bonnet with a cut-out; the manifold alone doesn't run, and
    /// the blower doesn't go with the centrifugal supercharger.
    #[test]
    fn a_roots_blower_sits_on_its_blower_manifold_under_a_cut_out() {
        use crate::catalogue::items::INTAKE_MANIFOLD;
        let catalogue = builtin();
        let before = spec(0);
        let workshop = shop(
            ShopKind::Car,
            &["turbocharger.*", "vireo.bonnet*", "b.*", "k.*"],
        );
        let charger = slots_of(
            &catalogue,
            &before.car,
            Kind::EnginePart(crate::catalogue::SUPERCHARGER),
        );
        let intake = slots_of(&catalogue, &before.car, Kind::EnginePart(INTAKE_MANIFOLD));
        let fit = |slot: &Path, id: &str, keep: Vec<u8>| Work::Fit {
            slots: vec![slot.clone()],
            supply: new(&catalogue, id),
            keep,
        };
        let manifold = fit(&intake, "b.blower-manifold", Vec::new());
        let blower = fit(
            &[intake.clone(), vec![2]].concat(),
            "b.roots-blower",
            Vec::new(),
        );
        let bonnet = fit(
            &slots_of(
                &catalogue,
                &before.car,
                Kind::Body(crate::items::Panel::Bonnet),
            ),
            "vireo.bonnet.cut-out",
            Vec::new(),
        );
        // Not on the block, nor another family's manifold on the B-series head.
        assert!(
            run(
                &catalogue,
                &workshop,
                &before,
                &[fit(&charger, "b.roots-blower", vec![])]
            )
            .is_err()
        );
        assert!(
            run(
                &catalogue,
                &workshop,
                &before,
                &[fit(&intake, "k.blower-manifold", vec![])]
            )
            .is_err()
        );
        // The manifold alone: no blower, no plenum, no running.
        let bare = run(
            &catalogue,
            &workshop,
            &before,
            std::slice::from_ref(&manifold),
        )
        .unwrap();
        assert!(!bare.spec.parts.runs());
        let why = crate::items::engine_lacks(&catalogue, &bare.spec.car).unwrap();
        assert!(why.contains("Roots blower"), "{why}");
        let err = run(
            &catalogue,
            &workshop,
            &before,
            &[manifold.clone(), blower.clone()],
        )
        .unwrap_err();
        assert!(err.contains("bonnet with a cut-out"), "{err}");
        let works = [bonnet.clone(), manifold.clone(), blower.clone()];
        let done = run(&catalogue, &workshop, &before, &works).unwrap();
        assert!(done.spec.parts.runs());
        let hardware = done.spec.parts.hardware();
        assert!(hardware.supercharger.is_some_and(|s| s.roots));
        assert!(hardware.injectors.is_some() && hardware.intake.throttle_diameter > 0.0);
        // Without a bonnet it sticks out into the open air.
        let off = Work::Remove {
            slot: slots_of(
                &catalogue,
                &before.car,
                Kind::Body(crate::items::Panel::Bonnet),
            ),
        };
        let works = [off, manifold.clone(), blower.clone()];
        let done = run(&catalogue, &workshop, &before, &works).unwrap();
        assert!(done.spec.parts.hardware().supercharger.is_some());
        // The centrifugal one goes under the plain bonnet, but not with a Roots blower.
        let centrifugal = fit(
            &charger,
            "turbocharger.centrifugal-supercharger",
            Vec::new(),
        );
        let done = run(
            &catalogue,
            &workshop,
            &before,
            std::slice::from_ref(&centrifugal),
        )
        .unwrap();
        assert!(
            done.spec
                .parts
                .hardware()
                .supercharger
                .is_some_and(|s| !s.roots)
        );
        let err = run(
            &catalogue,
            &workshop,
            &before,
            &[bonnet, manifold, blower, centrifugal],
        )
        .unwrap_err();
        assert!(err.contains("Only one supercharger"), "{err}");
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

    const TUNING: &[&str] = &["b.*", "r.*", "turbocharger.*"];

    #[test]
    fn long_tubes_have_no_mount_for_a_turbo() {
        let catalogue = builtin();
        let before = spec(0);
        let tuning = shop(ShopKind::Car, TUNING);
        let manifold = manifold_at(&catalogue, &before);
        let headers = Work::Fit {
            slots: vec![manifold.clone()],
            supply: new(&catalogue, "b.headers.long-tube"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &tuning, &before, std::slice::from_ref(&headers)).unwrap();
        assert!(turbos(&catalogue, &done.spec).is_empty());
        assert_eq!(done.spec.parts.manifold, 2);
        let carried: Vec<&str> = (done.spec.cargo.iter())
            .map(|item| item.def(&catalogue).id.as_str())
            .collect();
        assert_eq!(carried, ["b.manifold.stock"]);
        // Nowhere to put a turbo on them; on the turbo manifold, it goes on its mount.
        let mut mount = manifold.clone();
        mount.push(0);
        let turbo = Work::Fit {
            slots: vec![mount],
            supply: new(&catalogue, "turbocharger.45-mm"),
            keep: Vec::new(),
        };
        assert!(run(&catalogue, &tuning, &before, &[headers, turbo.clone()]).is_err());
        let turbo_manifold = Work::Fit {
            slots: vec![manifold],
            supply: new(&catalogue, "b.manifold.turbo"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &tuning, &before, &[turbo_manifold, turbo]).unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["turbocharger.45-mm"]);
        // The B16 has no intercooler or diverter valve from the factory, and a turbo comes
        // alone: neither until they're fitted too.
        use crate::catalogue::{DIVERTER, INTERCOOLER, NO_DIVERTER, NO_INTERCOOLER};
        let charge = |spec: &CarSpec| (spec.parts.chosen[INTERCOOLER], spec.parts.chosen[DIVERTER]);
        assert_eq!(charge(&before), (NO_INTERCOOLER, NO_DIVERTER));
        assert_eq!(charge(&done.spec), (NO_INTERCOOLER, NO_DIVERTER));
        let hardware = done.spec.parts.hardware();
        let turbo = hardware.turbo.as_ref().expect("a turbo");
        assert!(turbo.diverter.is_none() && hardware.intercooler.is_none());
        // With them (the small intercooler), the tests' turbo engine.
        let mut old = crate::physics::engine::parts::Parts::turbo();
        old.chosen[crate::catalogue::PISTONS] = 0;
        old.header_room = done.spec.parts.header_room;
        let mut kitted = done.spec.parts.clone();
        (kitted.chosen[INTERCOOLER], kitted.chosen[DIVERTER]) = (NO_INTERCOOLER + 1, 0);
        assert_eq!(kitted.hardware(), old.hardware());
    }

    /// Intercoolers and radiators go into the room the car's nose has for them: the Vireo
    /// takes the medium intercooler but not the large one, nor the huge radiator the
    /// Merrow's V10 cools with.
    #[test]
    fn a_small_cars_nose_takes_no_big_intercooler_or_radiator() {
        use crate::catalogue::{INTERCOOLER, RADIATOR};
        let catalogue = builtin();
        let shop = shop(ShopKind::Car, &["intercooler.*", "radiator.*"]);
        let fits = |spec: &CarSpec, slot: usize, id: &str| {
            let at = path_of(&catalogue, &spec.car, Kind::EnginePart(slot)).unwrap();
            let work = Work::Fit {
                slots: vec![at],
                supply: new(&catalogue, id),
                keep: Vec::new(),
            };
            run(&catalogue, &shop, spec, &[work]).is_ok()
        };
        let (vireo, merrow) = (spec(0), CarSpec::of(&CarSetup::factory(1, 0)));
        assert!(fits(&vireo, INTERCOOLER, "intercooler.medium"));
        assert!(!fits(&vireo, INTERCOOLER, "intercooler.large"));
        assert!(fits(&merrow, INTERCOOLER, "intercooler.very-large"));
        assert!(fits(&vireo, RADIATOR, "radiator.race"));
        assert!(!fits(&vireo, RADIATOR, "radiator.huge"));
        assert!(fits(&merrow, RADIATOR, "radiator.race-huge"));
    }

    #[test]
    fn a_turbo_goes_on_every_mount_alike() {
        let catalogue = builtin();
        let before = CarSpec::of(&CarSetup::factory(1, 0));
        let tuning = shop(ShopKind::Car, TUNING);
        let manifold = manifold_at(&catalogue, &before);
        let pair = Work::Fit {
            slots: vec![manifold.clone()],
            supply: new(&catalogue, "r.manifolds.turbo"),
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
            supply: new(&catalogue, "turbocharger.38-mm"),
            keep: Vec::new(),
        };
        let done = run(&catalogue, &tuning, &before, &[pair.clone(), both]).unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["turbocharger.38-mm"; 2]);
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
            &[pair.clone(), fit(&mounts[0], "turbocharger.38-mm")],
        )
        .unwrap_err();
        assert!(one.contains("every mount"), "{one}");
        let mixed = run(
            &catalogue,
            &tuning,
            &before,
            &[
                pair,
                fit(&mounts[0], "turbocharger.38-mm"),
                fit(&mounts[1], "turbocharger.63-mm"),
            ],
        )
        .unwrap_err();
        assert!(mixed.contains("the same"), "{mixed}");
        // The 10-into-1 has one mount, for one big turbo.
        let crossover = Work::Fit {
            slots: vec![manifold.clone()],
            supply: new(&catalogue, "r.manifold.turbo-crossover"),
            keep: Vec::new(),
        };
        let done = run(
            &catalogue,
            &tuning,
            &before,
            &[crossover, fit(&first, "turbocharger.63-mm")],
        )
        .unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["turbocharger.63-mm"]);
    }

    #[test]
    fn turbos_move_to_another_manifold_only_all_together() {
        let catalogue = builtin();
        let before = CarSpec::of(&CarSetup::factory(1, 0));
        let tuning = shop(ShopKind::Car, TUNING);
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
            fit("r.manifolds.turbo", vec![manifold.clone()]),
            fit("turbocharger.38-mm", vec![left, right]),
        ];
        // From the pair to the 10-into-1: its one mount stays empty, the turbos on the
        // pair taken off.
        let mut works = pair.to_vec();
        works.push(fit("r.manifold.turbo-crossover", vec![manifold.clone()]));
        let done = run(&catalogue, &tuning, &before, &works).unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["-"]);
        let off = (done.spec.cargo.iter().chain(&done.held))
            .find(|item| item.def(&catalogue).id == "r.manifolds.turbo")
            .unwrap();
        assert_eq!(off.fitted(&catalogue, Kind::Turbo).count(), 2);
        // From one pair of turbo manifolds to another alike, they move over.
        let mut works = pair.to_vec();
        works.push(fit("r.manifolds.turbo", vec![manifold]));
        let done = run(&catalogue, &tuning, &before, &works).unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["turbocharger.38-mm"; 2]);
    }

    /// A turbo manifold swapped for long tubes: the turbo can't move over (it stays on the
    /// old one), the lambda sensor does; without the sensor nothing moves (the window then
    /// greys "Move what's on it over"). Onto another turbo manifold both move. "Take everything off it" (the old one off first,
    /// then the new one in) leaves the turbo on the old manifold in the trunk or held,
    /// and the new one bare.
    #[test]
    fn what_moves_over_onto_a_new_manifold_and_what_comes_off() {
        let catalogue = builtin();
        let tuning = shop(ShopKind::Car, TUNING);
        let manifold = manifold_at(&catalogue, &spec(0));
        let mut mount = manifold.clone();
        mount.push(0);
        let fit = |slot: &Path, id: &str| Work::Fit {
            slots: vec![slot.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let turbo = [
            fit(&manifold, "b.manifold.turbo"),
            fit(&mount, "turbocharger.45-mm"),
        ];
        let before = run(&catalogue, &tuning, &spec(0), &turbo).unwrap().spec;
        let part = |id: &str| Item::new(&catalogue, usize::from(def(&catalogue, id)), 0);
        let ids = |items: &[Item]| -> Vec<String> {
            (items.iter())
                .map(|item| item.def(&catalogue).id.clone())
                .collect()
        };
        // Onto long tubes the turbo stays behind; the lambda sensor moves.
        let tubes = part("b.headers.long-tube");
        let (moved, left) =
            moves_over(&catalogue, &before.car, &manifold, &tubes, tuning.kind, &[]).unwrap();
        assert_eq!(ids(&moved), ["lambda-sensor.narrowband"]);
        assert_eq!(ids(&left), ["turbocharger.45-mm"]);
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
            moves_over(&catalogue, &bare, &manifold, &tubes, tuning.kind, &[]).unwrap();
        assert!(moved.is_empty(), "{:?}", ids(&moved));
        assert_eq!(ids(&left), ["turbocharger.45-mm"]);
        let other = part("b.manifold.turbo");
        let (moved, left) =
            moves_over(&catalogue, &before.car, &manifold, &other, tuning.kind, &[]).unwrap();
        assert_eq!(
            ids(&moved),
            ["turbocharger.45-mm", "lambda-sensor.narrowband"]
        );
        assert!(left.is_empty());
        // Everything off: onto another turbo manifold too, the turbo stays on the old one.
        let off = [
            Work::Remove {
                slot: manifold.clone(),
            },
            fit(&manifold, "b.manifold.turbo"),
        ];
        let done = run(&catalogue, &tuning, &before, &off).unwrap();
        assert_eq!(turbos(&catalogue, &done.spec), ["-"]);
        let old = (done.spec.cargo.iter().chain(&done.held))
            .find(|item| item.def(&catalogue).id == "b.manifold.turbo")
            .expect("the old manifold comes off");
        assert_eq!(
            ids(&old
                .fitted(&catalogue, Kind::Turbo)
                .cloned()
                .collect::<Vec<_>>()),
            ["turbocharger.45-mm"]
        );
    }

    #[test]
    fn a_turbo_and_a_supercharger_dont_go_together() {
        let catalogue = builtin();
        let before = spec(0);
        let tuning = shop(ShopKind::Car, TUNING);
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
                supply: new(&catalogue, "b.manifold.turbo"),
                keep: Vec::new(),
            },
            Work::Fit {
                slots: vec![mount],
                supply: new(&catalogue, "turbocharger.38-mm"),
                keep: Vec::new(),
            },
            Work::Fit {
                slots: vec![charger],
                supply: new(&catalogue, "turbocharger.centrifugal-supercharger"),
                keep: Vec::new(),
            },
        ];
        assert!(run(&catalogue, &tuning, &before, &works[..2]).is_ok());
        let err = run(&catalogue, &tuning, &before, &works).unwrap_err();
        assert!(err.contains("supercharger"), "{err}");
    }

    #[test]
    fn a_manifold_fits_only_its_engine_family() {
        let catalogue = builtin();
        let before = CarSpec::of(&CarSetup::factory(1, 0));
        let tuning = shop(ShopKind::Car, TUNING);
        let manifold = manifold_at(&catalogue, &before);
        let fit = |id: &str| Work::Fit {
            slots: vec![manifold.clone()],
            supply: new(&catalogue, id),
            keep: Vec::new(),
        };
        let err = run(&catalogue, &tuning, &before, &[fit("b.manifold.stock")]).unwrap_err();
        assert!(err.contains("R80"), "{err}");
        let done = run(&catalogue, &tuning, &before, &[fit("r.headers.long-tube")]).unwrap();
        assert_eq!(done.spec.parts.manifold, 1);
        // What the shop offers for the slot is only the family's.
        let slot = slot_at(&catalogue, &before.car, &manifold).unwrap();
        let b_stock = &catalogue.defs[usize::from(def(&catalogue, "b.manifold.stock"))];
        let r_stock = &catalogue.defs[usize::from(def(&catalogue, "r.manifolds.stock"))];
        assert!(!slot.takes(b_stock) && slot.takes(r_stock));
    }

    #[test]
    fn a_rebored_block_takes_pistons_of_its_size() {
        let catalogue = builtin();
        let before = spec(0);
        let engines = shop(ShopKind::Engine, ENGINE_SHOP);
        let (pistons, block) = in_block(&catalogue, &before.car, "pistons.b16.stock-cast");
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
                def: def(&catalogue, "pistons.b16.stock-cast"),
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
        let workshop = shop(ShopKind::Car, &["*"]);
        assert!(run(&catalogue, &workshop, &before, &[rebore]).is_err());
        // Rebores go over the wire.
        let work = Work::Rebore {
            at: vec![HELD, 0, 0],
            size: 3,
        };
        assert_eq!(decode::<Work>(&encode(&work)), Some(work));
    }

    /// A stroker crank goes in with new rods of the old ones' kind (as the window asks):
    /// the old pistons, with their wear, move onto the new rods; the old crank and rods go
    /// into the trunk. Alone it leaves the block without rods: an engine that doesn't run.
    #[test]
    fn a_crank_swap_ends_with_matching_rods_and_the_old_pistons_on_them() {
        let catalogue = builtin();
        let mut before = spec(0);
        let mut condition = crate::saved::Condition::of_parts(&catalogue, &before.car, 30.0, 95.0);
        condition.damage.cylinders[1].piston = 0.3;
        condition.put_on(&catalogue, &mut before.car);
        let engines = shop(ShopKind::Engine, ENGINE_SHOP);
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
        assert_eq!(id(&under(&rods, &[0])), "pistons.b16.stock-cast");
        let now = crate::saved::Condition::of_parts(&catalogue, car, 30.0, 95.0);
        assert_eq!(now.damage.cylinders[1].piston, 0.3);
        // The old crank with its rods (no pistons) off.
        let off: Vec<&Item> = done.spec.cargo.iter().chain(&done.held).collect();
        assert_eq!(off.len(), 1);
        assert_eq!(off[0].def(&catalogue).id, "crankshaft.b16.stock");
        assert!(off[0].slots[0].as_ref().unwrap().slots[0].is_none());
        let (was, stroked) = (before.parts.hardware(), done.spec.parts.hardware());
        assert!(stroked.stroke > was.stroke && stroked.rod_length < was.rod_length);
    }

    /// Pistons not made for the block, anywhere under it, keep the engine from running
    /// (the tree reads): another engine's, or another bore size's.
    #[test]
    fn pistons_of_another_engine_or_size_keep_it_from_running() {
        let catalogue = builtin();
        let before = spec(0);
        assert!(before.car.fine(&catalogue));
        let (pistons, _) = in_block(&catalogue, &before.car, "pistons.b16.stock-cast");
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
        let why = bores_mismatch(&catalogue, &with("pistons.b20.stock-cast", 0)).unwrap();
        assert!(why.contains("another engine"), "{why}");
    }

    #[test]
    fn an_engine_kept_at_the_engine_shop_is_worked_on_and_swapped_in() {
        let catalogue = builtin();
        let before = spec(0);
        let engines = shop(ShopKind::Engine, ENGINE_SHOP);
        // The B20 engine kept there, its rods worn.
        let mut kept = catalogue.assemblies[1].item.clone();
        let (rods, block) = in_block(&catalogue, &before.car, "connecting-rods.b16.stock.cast");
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
        assert_eq!(done.spec.parts.version, 1);
        let held: Vec<Kind> = done.held.iter().map(|i| i.def(&catalogue).kind).collect();
        assert!(held.contains(&Kind::LongBlock), "{held:?}");
        let now = crate::saved::Condition::of_parts(&catalogue, &done.spec.car, 30.0, 95.0);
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
        let catalogue = builtin();
        let merrow = catalogue.find_chassis("Merrow").unwrap();
        let before = CarSpec::of(&CarSetup::factory(merrow, 0));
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

    #[test]
    fn a_k_goes_into_the_roadster_only_with_its_adapter_plate() {
        let catalogue = builtin();
        let (before, k20) = roadster_with("K20");
        let engines = shop(ShopKind::Engine, &["adapter-plate.*"]);
        let engine = slots_of(&catalogue, &before.car, Kind::EngineMounts);
        let plate = adapter_slot(&catalogue, &before.car).expect("an inline gearbox's plate");
        let swap = Work::Fit {
            slots: vec![engine],
            supply: Supply::Held(0),
            keep: Vec::new(),
        };
        let fit_plate = Work::Fit {
            slots: vec![plate.clone()],
            supply: new(&catalogue, "adapter-plate.k-to-r"),
            keep: Vec::new(),
        };
        let at = |works: &[Work], spec: &CarSpec, held: &[Item]| {
            let mut bench = Bench::new(&catalogue, &engines, spec, held);
            for work in works {
                bench.work(work)?;
            }
            bench.finish()
        };
        let held = std::slice::from_ref(&k20);
        // On its own the K doesn't bolt to the V10's gearbox, nor the plate to the V10.
        let err = undriven(&catalogue, at(std::slice::from_ref(&swap), &before, held));
        assert!(err.contains("adapter plate"), "{err}");
        let err = undriven(
            &catalogue,
            at(std::slice::from_ref(&fit_plate), &before, &[]),
        );
        assert!(err.contains("bolts straight"), "{err}");
        // Together they do: the plate sits on the gearbox.
        let done = at(&[swap.clone(), fit_plate.clone()], &before, held).unwrap();
        assert_eq!(done.spec.parts.hardware().name, "K20 2.0 DOHC four");
        assert_eq!(
            crate::items::drivetrain_misfit(&catalogue, &done.spec.car),
            None
        );
        let on = item_at(&done.spec.car, &plate).unwrap();
        assert_eq!(on.def(&catalogue).id, "adapter-plate.k-to-r");
        // Without the plate the K doesn't drive.
        let off = Work::Remove { slot: plate };
        let err = undriven(
            &catalogue,
            at(std::slice::from_ref(&off), &done.spec, &done.held),
        );
        assert!(err.contains("adapter plate"), "{err}");
        // The V10 back in (held there) takes the plate off with it.
        let v10 = (done.held.iter())
            .position(|item| item.def(&catalogue).kind == Kind::EngineMounts)
            .expect("the V10 held at the shop") as u16;
        let back = Work::Fit {
            slots: vec![slots_of(&catalogue, &before.car, Kind::EngineMounts)],
            supply: Supply::Held(v10),
            keep: Vec::new(),
        };
        let err = undriven(
            &catalogue,
            at(std::slice::from_ref(&back), &done.spec, &done.held),
        );
        assert!(err.contains("bolts straight"), "{err}");
        let done = at(&[back, off], &done.spec, &done.held).unwrap();
        assert_eq!(done.spec.parts.hardware().name, "R80 8.0 V10");
    }

    /// The hatch takes a K on K engine mounts at a car workshop, the engine's own transverse
    /// gearbox coming with it and the B with its gearbox coming off on the old mounts; the
    /// roadster keeps its own gearbox, the K's transverse one staying out.
    #[test]
    fn a_k_goes_into_the_hatch_on_its_engine_mounts() {
        use crate::physics::drivetrain::Drive;
        let catalogue = builtin();
        let shops = crate::shops::parse(crate::shops::LIST).unwrap();
        // What the tuning shop sells, fitted as a car workshop fits it once bought.
        let bastei = shops.iter().find(|s| s.name == "Tuning Bastei").unwrap();
        let tuning = &Shop {
            kind: ShopKind::Car,
            ..bastei.clone()
        };
        let before = spec(0);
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
        let any = shop(ShopKind::Car, &["*"]);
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
        let catalogue = builtin();
        let (before, b16) = roadster_with("B16");
        let engine = slots_of(&catalogue, &before.car, Kind::EngineMounts);
        let after = with_fitted(
            &catalogue,
            &before.car,
            &engine,
            b16.clone(),
            ShopKind::Engine,
            &[],
        )
        .unwrap();
        let why = crate::items::drivetrain_misfit(&catalogue, &after).unwrap();
        assert!(why.why.contains("no adapter plate"), "{}", why.why);
        assert_eq!(why.fix, None);
        let engines = shop(ShopKind::Engine, &["adapter-plate.*"]);
        let mut bench = Bench::new(&catalogue, &engines, &before, std::slice::from_ref(&b16));
        bench
            .work(&Work::Fit {
                slots: vec![engine],
                supply: Supply::Held(0),
                keep: Vec::new(),
            })
            .unwrap();
        assert_eq!(undriven(&catalogue, bench.finish()), why.why);
    }

    /// A D or H series engine doesn't bolt to the roadster's gearbox (no adapter plate is
    /// made for them), but goes in with the two families' own inline gearbox in its place,
    /// driving the rear wheels through the roadster's prop shaft and limited slip.
    #[test]
    fn a_d_or_h_goes_into_the_roadster_with_its_own_gearbox() {
        use crate::physics::drivetrain::Drive;
        let catalogue = builtin();
        let tuning = shop(ShopKind::Car, &["merrow.engine-mounts.*", "gearbox.*"]);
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
            assert!(why.contains("no adapter plate"), "{code}: {why}");
            let done = at(&[swap, gearbox]).unwrap();
            let block = done.spec.car.find(&catalogue, Kind::LongBlock).unwrap();
            assert_eq!(block.def(&catalogue).id, code.to_lowercase());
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
        let shops = crate::shops::parse(crate::shops::LIST).unwrap();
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

    /// The Linnet, its engine and mounts' paths, its adapter plate's, its ECU's.
    fn linnet() -> (CarSpec, Path, Path, Path, Path) {
        let catalogue = builtin();
        let linnet = catalogue.find_chassis("Linnet").unwrap();
        let before = CarSpec::of(&CarSetup::factory(linnet, 0));
        let mounts = slots_of(&catalogue, &before.car, Kind::EngineMounts);
        let engine = under(&mounts, &[0]);
        let plate = adapter_slot(&catalogue, &before.car).unwrap();
        let ecu = slots_of(&catalogue, &before.car, Kind::Ecu);
        (before, mounts, engine, plate, ecu)
    }

    /// The place of Gerach's shop `name` in its list (`assets/shops.cfg`), as
    /// `Dest::Ship` takes it.
    fn place_of(name: &str) -> u16 {
        let shops = crate::shops::parse(crate::shops::LIST).unwrap();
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

    /// The part `id` (an engine by its block) held, as a supply.
    fn held(catalogue: &Catalogue, held: &[Item], id: &str) -> Supply {
        let at = (held.iter()).position(|item| item.def(catalogue).id == id);
        Supply::Held(at.unwrap_or_else(|| panic!("no {id} held")) as u16)
    }

    /// The K20 swapped into the Linnet a part at a time, as the user tried it: K engine
    /// mounts, the engine and the K-to-N plate bought at the tuning shop south of Gerach
    /// (which fits nothing) and shipped to the car workshop in Reckendorf, which fits them
    /// and sells the K20's ECU: each step leaves a car (the N16 out, the K's mounts on
    /// empty, the K in without the plate, driving nothing), the K's own transverse
    /// gearbox stays out (the Linnet keeps its inline one) and the end drives its rear
    /// wheels, the N gearbox taking the K through the plate.
    #[test]
    fn a_k20_goes_into_the_linnet_a_part_at_a_time() {
        use crate::physics::drivetrain::Drive;
        let catalogue = builtin();
        let (tuning, workshop) = (
            named("Motorteile am Feldrand"),
            named("Werkstatt Knockäcker"),
        );
        let (before, mounts, engine, plate, ecu) = linnet();
        let fit = |slot: &Path, supply: Supply| Work::Fit {
            slots: vec![slot.clone()],
            supply,
            keep: Vec::new(),
        };
        let original = before.car.find(&catalogue, Kind::Gearbox).unwrap().clone();
        // The tuning shop only sells.
        let k_mounts = new(&catalogue, "linnet.engine-mounts.k-series");
        let why = run(
            &catalogue,
            &tuning,
            &before,
            &[fit(&mounts, k_mounts.clone())],
        );
        assert_eq!(why.unwrap_err(), ONLY_SELLS);
        let why = run(
            &catalogue,
            &tuning,
            &before,
            &[Work::Remove {
                slot: engine.clone(),
            }],
        );
        assert_eq!(why.unwrap_err(), ONLY_SELLS);
        let parts = [
            k_mounts,
            assembly(&catalogue, "engine.k20"),
            new(&catalogue, "adapter-plate.k-to-n"),
        ];
        let shipped = bought(
            &catalogue,
            &tuning,
            &before,
            &parts,
            place_of(&workshop.name),
        );
        // The N16 out: a car without an engine.
        let out = Work::Remove {
            slot: engine.clone(),
        };
        let (spec, there) = at_shop(&catalogue, &workshop, (&before, &shipped), &[out]);
        assert!(spec.car.find(&catalogue, Kind::LongBlock).is_none());
        assert!(off_ids(&catalogue, &spec, &there).contains(&"n16"));
        let line = crate::items::driveline(&catalogue, &spec.car);
        assert_eq!(line.problem.as_deref(), Some("There's no engine"));
        // K mounts on, empty.
        let k_mounts = fit(
            &mounts,
            held(&catalogue, &there, "linnet.engine-mounts.k-series"),
        );
        let (spec, there) = at_shop(&catalogue, &workshop, (&spec, &there), &[k_mounts]);
        assert!(off_ids(&catalogue, &spec, &there).contains(&"linnet.engine-mounts.n-series"));
        // The K20 in: its transverse gearbox stays out, the car's inline one stays; without
        // the plate it doesn't bolt.
        let k20 = fit(&engine, held(&catalogue, &there, "k20"));
        let (spec, there) = at_shop(&catalogue, &workshop, (&spec, &there), &[k20]);
        assert_eq!(spec.car.find_all(&catalogue, Kind::Gearbox).len(), 1);
        assert_eq!(spec.car.find(&catalogue, Kind::Gearbox), Some(&original));
        let off = off_ids(&catalogue, &spec, &there);
        assert!(off.contains(&"gearbox.k-5-speed-transverse"), "{off:?}");
        let line = crate::items::driveline(&catalogue, &spec.car);
        assert!(!line.driven);
        assert!(line.problem.unwrap().contains("adapter plate"));
        // The plate: it drives the rear wheels.
        let plate_on = fit(&plate, held(&catalogue, &there, "adapter-plate.k-to-n"));
        let (spec, there) = at_shop(&catalogue, &workshop, (&spec, &there), &[plate_on]);
        let line = crate::items::driveline(&catalogue, &spec.car);
        assert!(line.driven, "{:?}", line.problem);
        assert_eq!(line.drive, Drive::Rear);
        assert_eq!(spec.parts.hardware().name, "K20 2.0 DOHC four");
        // Its own ECU, new there (the N16's, locked to its maps, went with the car).
        let k_ecu = fit(&ecu, new(&catalogue, "ecu.k20"));
        let (spec, _) = at_shop(&catalogue, &workshop, (&spec, &there), &[k_ecu]);
        // Quicker than the N16 (the K20 makes more, the N gearbox's 200 N·m still taking it).
        let (speed, stock) = (pulls_away(&spec), pulls_away(&before));
        println!("the Linnet with a K20: {speed:.1} m/s after 6 s, with its N16 {stock:.1}");
        assert!(speed > stock, "{speed} against {stock}");
    }

    /// The same swap in another order, the parts bought as before: the plate first (the
    /// N16 still in: it drives nothing then), the K mounts with the N16 still on the old
    /// ones (it comes off with them), then the K20. It ends as the other order does.
    #[test]
    fn a_k20_goes_into_the_linnet_plate_first() {
        let catalogue = builtin();
        let (tuning, workshop) = (
            named("Motorteile am Feldrand"),
            named("Werkstatt Knockäcker"),
        );
        let (before, mounts, engine, plate, _) = linnet();
        let fit = |slot: &Path, supply: Supply| Work::Fit {
            slots: vec![slot.clone()],
            supply,
            keep: Vec::new(),
        };
        let parts = [
            new(&catalogue, "adapter-plate.k-to-n"),
            new(&catalogue, "linnet.engine-mounts.k-series"),
            assembly(&catalogue, "engine.k20"),
        ];
        let shipped = bought(
            &catalogue,
            &tuning,
            &before,
            &parts,
            place_of(&workshop.name),
        );
        let plate_on = fit(&plate, held(&catalogue, &shipped, "adapter-plate.k-to-n"));
        let (spec, there) = at_shop(&catalogue, &workshop, (&before, &shipped), &[plate_on]);
        let line = crate::items::driveline(&catalogue, &spec.car);
        assert!(!line.driven);
        assert!(line.problem.unwrap().contains("bolts straight"));
        assert!(spec.parts.runs());
        let k_mounts = fit(
            &mounts,
            held(&catalogue, &there, "linnet.engine-mounts.k-series"),
        );
        let (spec, there) = at_shop(&catalogue, &workshop, (&spec, &there), &[k_mounts]);
        assert!(spec.car.find(&catalogue, Kind::LongBlock).is_none());
        let off = off_ids(&catalogue, &spec, &there);
        assert!(off.contains(&"linnet.engine-mounts.n-series"), "{off:?}");
        let k20 = fit(&engine, held(&catalogue, &there, "k20"));
        let (spec, _) = at_shop(&catalogue, &workshop, (&spec, &there), &[k20]);
        // As the other order made it (the N16's ECU still in), all in one request.
        let other = [
            Work::Remove {
                slot: engine.clone(),
            },
            fit(
                &mounts,
                held(&catalogue, &shipped, "linnet.engine-mounts.k-series"),
            ),
        ];
        let mut bench = Bench::new(&catalogue, &workshop, &before, &shipped);
        for work in &other {
            bench.work(work).unwrap();
        }
        // (The mounts taken: the plate is held first, the K20 second.)
        let rest = [fit(&engine, Supply::Held(1)), fit(&plate, Supply::Held(0))];
        for work in &rest {
            bench.work(work).unwrap();
        }
        let first = bench.finish().unwrap().spec;
        assert_eq!(spec.car, first.car);
        assert!(crate::items::driveline(&catalogue, &spec.car).driven);
        assert!(pulls_away(&spec) > 15.0);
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
        let offered = choices(&catalogue, &before.car, &engine, &part, ShopKind::Car);
        let gearbox = (part.def(&catalogue).slots.iter())
            .position(|slot| slot.kind == Kind::Gearbox)
            .unwrap() as u8;
        assert!(offered.contains(&(gearbox, true)), "{offered:?}");
        let swap = |keep: Vec<u8>| Work::Fit {
            slots: vec![engine.clone()],
            supply: Supply::Held(0),
            keep,
        };
        // The engine's own: front drive only.
        let (own, _) = at_shop(
            &catalogue,
            &workshop,
            (&before, &shipped),
            &[swap(Vec::new())],
        );
        let line = crate::items::driveline(&catalogue, &own.car);
        assert_eq!(line.drive, Drive::Front);
        assert!(line.problem.unwrap().contains("nothing to turn it"));
        // The car's kept.
        let kept = [swap(vec![gearbox])];
        let (spec, there) = at_shop(&catalogue, &workshop, (&before, &shipped), &kept);
        assert_eq!(spec.car.find(&catalogue, Kind::Gearbox), Some(&awd));
        let block = spec.car.find(&catalogue, Kind::LongBlock).unwrap();
        assert_eq!(block.def(&catalogue).id, "k20r");
        let off = off_ids(&catalogue, &spec, &there);
        assert!(off.contains(&"k24"), "{off:?}");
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

    /// Where a swapped engine goes: on the front subframe's engine mounts, or on an
    /// engine subframe's (the chassis' rear-engine conversion fitted first).
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Bay {
        Front,
        Rear,
    }

    /// The swaps the shops seem to offer (engine mounts for the family are made for the
    /// chassis' bay or its engine subframe's) that give no car that drives: the chassis,
    /// the bay, the family's mounts (the end of their id) and why. Known gaps for the user
    /// to decide (`docs/backlog.md`); `every_swap_drives` fails if one drives or a new one
    /// appears.
    const IMPOSSIBLE: &[(&str, Bay, &str, &str)] = &[
        ("Vireo", Bay::Front, "n-series", ACROSS),
        ("Vireo", Bay::Rear, "n-series", ACROSS),
        ("Merrow", Bay::Front, "b-series", ALONG),
        ("Tessel", Bay::Front, "d-series", ACROSS),
        ("Tessel", Bay::Front, "h-series", ACROSS),
        ("Tessel", Bay::Front, "f-series", ACROSS),
        ("Tessel", Bay::Front, "n-series", ACROSS),
        ("Tessel", Bay::Rear, "d-series", ACROSS),
        ("Tessel", Bay::Rear, "h-series", ACROSS),
        ("Tessel", Bay::Rear, "f-series", ACROSS),
        ("Tessel", Bay::Rear, "n-series", ACROSS),
        ("Aldine", Bay::Front, "d-series", ACROSS),
        ("Aldine", Bay::Front, "h-series", ACROSS),
        ("Aldine", Bay::Front, "f-series", ACROSS),
        ("Aldine", Bay::Front, "n-series", ACROSS),
        ("Aldine", Bay::Rear, "d-series", ACROSS),
        ("Aldine", Bay::Rear, "h-series", ACROSS),
        ("Aldine", Bay::Rear, "f-series", ACROSS),
        ("Aldine", Bay::Rear, "n-series", ACROSS),
        ("Bothy", Bay::Front, "d-series", ACROSS),
        ("Bothy", Bay::Front, "h-series", ACROSS),
        ("Bothy", Bay::Front, "f-series", ACROSS),
        ("Bothy", Bay::Front, "n-series", ACROSS),
        ("Harlow", Bay::Front, "b-series", ALONG),
        ("Corwin", Bay::Front, "b-series", ALONG),
        ("Skerry", Bay::Front, "b-series", TRANSAXLE),
        ("Skerry", Bay::Front, "d-series", TRANSAXLE),
        ("Skerry", Bay::Front, "h-series", TRANSAXLE),
        ("Skerry", Bay::Front, "f-series", TRANSAXLE),
        ("Skerry", Bay::Front, "n-series", TRANSAXLE),
        ("Linnet", Bay::Front, "b-series", ALONG),
        ("Merrow", Bay::Front, "t-series", T_ALONG),
        ("Harlow", Bay::Front, "t-series", T_ALONG),
        ("Corwin", Bay::Front, "t-series", T_ALONG),
        ("Linnet", Bay::Front, "t-series", T_ALONG),
        ("Skerry", Bay::Front, "t-series", TRANSAXLE),
        ("Pipit", Bay::Front, "n-series", ACROSS),
        ("Pipit", Bay::Rear, "n-series", ACROSS),
        ("Vireo", Bay::Front, "s-series", S_PATTERN),
        ("Vireo", Bay::Rear, "s-series", S_PATTERN),
        ("Merrow", Bay::Front, "s-series", S_PATTERN),
        ("Tessel", Bay::Front, "s-series", S_PATTERN),
        ("Tessel", Bay::Rear, "s-series", S_PATTERN),
        ("Aldine", Bay::Front, "s-series", S_PATTERN),
        ("Aldine", Bay::Rear, "s-series", S_PATTERN),
        ("Bothy", Bay::Front, "s-series", S_PATTERN),
        ("Harlow", Bay::Front, "s-series", S_PATTERN),
        ("Corwin", Bay::Front, "s-series", S_PATTERN),
        ("Linnet", Bay::Front, "s-series", S_PATTERN),
        ("Pipit", Bay::Front, "s-series", S_PATTERN),
        ("Pipit", Bay::Rear, "s-series", S_PATTERN),
    ];
    /// A family whose gearboxes are all inline (D, H, F, N) in a transverse bay: none
    /// goes on its bellhousing across the car, and the shell has no slot for an inline one.
    const ACROSS: &str = "no transverse gearbox of its pattern";
    /// The B series lying along the car: its gearboxes are all transverse (they drive
    /// nothing there), and no adapter plate bolts an inline one to it.
    const ALONG: &str = "no inline gearbox or adapter plate for the B pattern";
    /// The T series likewise: both its gearboxes are transverse.
    const T_ALONG: &str = "no inline gearbox or adapter plate for the T pattern";
    /// The S series' only gearbox is the Shrike's transaxle (across a front bay the flat six
    /// is too long besides), and no adapter plate bolts another to it.
    const S_PATTERN: &str = "no gearbox of the S pattern but the Shrike's transaxle";
    /// The Skerry's slot takes a transaxle; both are of the K pattern, and no adapter
    /// plate bolts one to another family.
    const TRANSAXLE: &str = "no transaxle but the K pattern's, no adapter plate for it";

    /// Swaps that are made but stall pulling away with the automatic clutch (as the test
    /// drivers and keyboard players drive), in the order they're tried: the chassis, the
    /// bay, the engine, the gearbox; another gearbox then pulls away.
    const STALLS: &[(&str, Bay, &str, &str)] = &[
        ("Merrow", Bay::Front, "K20", HEAVY_DUTY),
        ("Merrow", Bay::Front, "K20R", HEAVY_DUTY),
        ("Merrow", Bay::Front, "K20S", HEAVY_DUTY),
        ("Harlow", Bay::Front, "K20", HEAVY_DUTY),
        ("Harlow", Bay::Front, "K20R", HEAVY_DUTY),
        ("Harlow", Bay::Front, "K24", HEAVY_DUTY),
        ("Harlow", Bay::Front, "K20S", HEAVY_DUTY),
    ];
    /// The R80's gearbox, through the K-to-R plate: 2.66 × the final drive (3.07 in the
    /// Merrow: 8.2 to 1 in first) is too long a first gear for a K to pull away in with
    /// the automatic clutch, but for the K24 in the Merrow and the Corwin (in the Harlow it
    /// pulled away only just, and stalls on the dampers' valving, rebound stiffer than
    /// bump), and for the K20, K20R and K20S in the Corwin (on the edge: they stalled
    /// only just, small changes to the car tip them); the N gearbox through the K-to-N
    /// plate takes them all.
    const HEAVY_DUTY: &str = "6-speed heavy duty (inline)";

    /// `chassis`' first trim with the factory engine `code` swapped into `bay` at a car
    /// workshop selling everything (standing for the parts bought and brought): the engine
    /// subframe first for `Bay::Rear`, the family's engine mounts unless the car has them
    /// (then the car's gearbox stays where it bolts, `choices`' defaults), the engine,
    /// the gearbox of `route`, and the engine's own stock ECU (the car's is locked to the
    /// old engine). Route 0 is the gearbox the swap leaves (with the adapter plate it
    /// needs), each further one another gearbox of the kind the slot takes (the shell's,
    /// else the engine's bellhousing) that bolts, straight on or through a plate, in the
    /// catalogue's order. None past the last route; else the car, the gearbox's name and
    /// the ids of the new parts it took, or why it doesn't drive.
    fn swapped(chassis: &str, bay: Bay, code: &str, route: usize) -> Option<Result<Swap, String>> {
        use crate::catalogue::Bolting;
        let catalogue = builtin();
        let workshop = shop(ShopKind::Car, &["*"]);
        let c = catalogue.find_chassis(chassis).unwrap();
        let id = chassis.to_lowercase();
        let (family, _) = catalogue.find_engine(code).unwrap();
        let mut spec = CarSpec::of(&CarSetup::factory(c, 0));
        let mut held = Vec::new();
        let mut used = Vec::new();
        let own = |kind: Kind| {
            (catalogue.defs[spec.car.def].slots.iter())
                .position(|slot| slot.kind == kind)
                .map(|at| at as u8)
        };
        let fit = |slot: Path, part: &str, used: &mut Vec<String>| {
            used.push(part.to_string());
            Work::Fit {
                slots: vec![slot],
                supply: new(&catalogue, part),
                keep: Vec::new(),
            }
        };
        let subframe = match bay {
            Bay::Front => own(Kind::FrontSubframe).unwrap(),
            Bay::Rear => own(Kind::RearSubframe).unwrap(),
        };
        let (ecu, shell_gearbox) = (own(Kind::Ecu).unwrap(), own(Kind::Gearbox));
        let mut work = |spec: &mut CarSpec, work: Work| {
            let mut bench = Bench::new(&catalogue, &workshop, spec, &held);
            bench
                .work(&work)
                .map_err(|why| format!("{work:?}: {why}"))?;
            let done = bench.finish()?;
            if !done.thrown.is_empty() {
                return Err(format!("thrown away: {:?}", done.thrown));
            }
            (*spec, held) = (done.spec, done.held);
            Ok::<_, String>(())
        };
        let made = (|| {
            if bay == Bay::Rear {
                let conversion = fit(
                    vec![subframe],
                    &format!("{id}.rear-subframe.engine"),
                    &mut used,
                );
                work(&mut spec, conversion)?;
            }
            let at = vec![subframe, 0];
            let mounts = (catalogue.defs.iter())
                .find(|def| {
                    def.id.starts_with(&format!("{id}.engine-mounts."))
                        && def.does == Does::EngineMounts { family }
                })
                .unwrap();
            if item_at(&spec.car, &at).is_none_or(|item| item.def(&catalogue).id != mounts.id) {
                let mounts = fit(at.clone(), &mounts.id, &mut used);
                work(&mut spec, mounts)?;
            }
            let engine = format!("engine.{}", code.to_lowercase());
            let Supply::Assembly(a) = assembly(&catalogue, &engine) else {
                unreachable!()
            };
            let part = &catalogue.assemblies[usize::from(a)].item;
            let engine_at = under(&at, &[0]);
            let keep = choices(&catalogue, &spec.car, &engine_at, part, ShopKind::Car);
            let swap = Work::Fit {
                slots: vec![engine_at.clone()],
                supply: Supply::Assembly(a),
                keep: (keep.iter().filter(|(_, kept)| *kept))
                    .map(|(slot, _)| *slot)
                    .collect(),
            };
            used.push(engine);
            work(&mut spec, swap)?;
            Ok(engine_at)
        })();
        let engine_at = match made {
            Ok(at) => at,
            Err(why) => return (route == 0).then_some(Err(why)),
        };
        // The gearbox's slot and the kind it takes, and what's in it.
        let (slot, kind) = match shell_gearbox {
            Some(slot) => (
                vec![slot],
                catalogue.gearboxes[catalogue.chassis[c].gearbox].kind,
            ),
            None => {
                let block = item_at(&spec.car, &engine_at).unwrap();
                let bellhousing = path_of(&catalogue, block, Kind::Gearbox).unwrap();
                (
                    under(&engine_at, &bellhousing),
                    crate::chassis::GearboxKind::Transverse,
                )
            }
        };
        let there = item_at(&spec.car, &slot).map(|item| item.def);
        let others: Vec<usize> = (0..catalogue.gearboxes.len())
            .filter(|&g| catalogue.gearboxes[g].kind == kind)
            .filter(|&g| catalogue.bolting(g, family) != Bolting::Never)
            .filter(|&g| there.is_none_or(|def| catalogue.defs[def].does != Does::Gearbox(g)))
            .collect();
        let gearbox = match route {
            0 => None,
            n => Some(*others.get(n - 1)?),
        };
        let geared = (|| {
            if let Some(g) = gearbox {
                let def = (catalogue.defs.iter())
                    .find(|def| def.does == Does::Gearbox(g))
                    .unwrap();
                let gearbox_on = fit(slot.clone(), &def.id, &mut used);
                work(&mut spec, gearbox_on)?;
                // A new gearbox comes bare: a final drive and a differential where none
                // moved over.
                for (kind, part) in [
                    (Kind::FinalDrive, "final-drive"),
                    (Kind::Differential, "differential.open"),
                ] {
                    let gearbox = item_at(&spec.car, &slot).unwrap();
                    let at = (def.slots.iter().zip(&gearbox.slots))
                        .position(|(hole, item)| hole.kind == kind && item.is_none());
                    if let Some(at) = at {
                        let part = fit(under(&slot, &[at as u8]), part, &mut used);
                        work(&mut spec, part)?;
                    }
                }
            }
            let misbolt = crate::items::drivetrain_misfit(&catalogue, &spec.car);
            if let Some(crate::items::Fix::Fit(plate)) = misbolt.and_then(|misbolt| misbolt.fix) {
                let at = adapter_slot(&catalogue, &spec.car).unwrap();
                let plate = fit(at, &catalogue.adapters[plate].id, &mut used);
                work(&mut spec, plate)?;
            }
            let own_ecu = fit(
                vec![ecu],
                &format!("ecu.{}", code.to_lowercase()),
                &mut used,
            );
            work(&mut spec, own_ecu)?;
            let line = crate::items::driveline(&catalogue, &spec.car);
            if !line.driven {
                return Err(line.problem.unwrap_or_default());
            }
            if let Some(misbolt) = crate::items::drivetrain_misfit(&catalogue, &spec.car) {
                return Err(misbolt.why);
            }
            if !spec.parts.runs() {
                return Err("the engine doesn't run".to_string());
            }
            Ok(())
        })();
        Some(geared.map(|()| {
            let gearbox = spec.build.gearbox().name.clone();
            Swap {
                spec,
                gearbox,
                used,
            }
        }))
    }

    /// A swap made (`swapped`): the car, its gearbox's name, the new parts it took.
    struct Swap {
        spec: CarSpec,
        gearbox: String,
        used: Vec<String>,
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
        let workshops: Vec<Shop> = (crate::shops::parse(crate::shops::LIST).unwrap())
            .into_iter()
            .filter(|shop| shop.kind == ShopKind::Car)
            .collect();
        let tuning = shop(ShopKind::Tuning, &["*"]);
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
        let catalogue = builtin();
        let corwin = catalogue.find_chassis("Corwin").unwrap();
        let before = CarSpec::of(&CarSetup::factory(corwin, 0));
        let cluster = Cluster::of(&catalogue, &before.car).unwrap().clone();
        // (The first gearbox that bolts to it and drives.)
        let swap = (0..)
            .map_while(|route| swapped("Corwin", Bay::Front, "H50", route))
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
    /// its front bay and its engine subframe's where it has one (`swapped`, route after
    /// route until one pulls away): the car runs and pulls away, and a Gerach shop sells
    /// every part it took; or the family is in `IMPOSSIBLE` for that bay (and nothing of
    /// it drives there). A route that's made but stalls pulling away must be in `STALLS`.
    fn every_swap_into(chassis: &str) {
        use crate::shops::ShopKind::{Car, Engine, Tuning};
        let catalogue = builtin();
        let shops = crate::shops::parse(crate::shops::LIST).unwrap();
        let id = chassis.to_lowercase();
        let mut bays = vec![Bay::Front];
        if crate::items::by_id(&catalogue, &format!("{id}.rear-subframe.engine")).is_some() {
            bays.push(Bay::Rear);
        }
        let mut wrong = Vec::new();
        let (mut seen, mut stalled) = (Vec::new(), Vec::new());
        for &bay in &bays {
            for def in &catalogue.defs {
                let Does::EngineMounts { family } = def.does else {
                    continue;
                };
                let Some(mounts) = def.id.strip_prefix(&format!("{id}.engine-mounts.")) else {
                    continue;
                };
                let known = (IMPOSSIBLE.iter())
                    .find(|(c, b, m, _)| *c == chassis && *b == bay && *m == mounts);
                seen.push((bay, mounts));
                for version in &catalogue.families[family].versions {
                    let code = version.code.as_str();
                    let pair = format!("{chassis} ({bay:?}) with a {code}");
                    let (mut drove, mut why) = (None, None);
                    for route in 0.. {
                        match swapped(chassis, bay, code, route) {
                            None => break,
                            Some(Err(not)) => _ = why.get_or_insert(not),
                            Some(Ok(swap)) => {
                                let speed = pulls_away(&swap.spec);
                                if speed > 5.0 {
                                    drove = Some((swap, speed));
                                    break;
                                }
                                println!("{pair}: stalls with the {}", swap.gearbox);
                                stalled.push((bay, code, swap.gearbox));
                            }
                        }
                    }
                    match (drove, known) {
                        (Some((swap, speed)), None) => {
                            for part in &swap.used {
                                let sold = (shops.iter()).any(|shop| {
                                    matches!(shop.kind, Car | Tuning | Engine) && shop.sells(part)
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
        for (_, bay, mounts, _) in IMPOSSIBLE.iter().filter(|(c, ..)| *c == chassis) {
            if !seen.contains(&(*bay, *mounts)) {
                wrong.push(format!("{chassis} ({bay:?}) has no {mounts} mounts"));
            }
        }
        let listed: Vec<(Bay, &str, String)> = (STALLS.iter())
            .filter(|(c, ..)| *c == chassis)
            .map(|(_, bay, code, gearbox)| (*bay, *code, gearbox.to_string()))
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
        let catalogue = builtin();
        let (before, k20) = roadster_with("K20");
        let engine = slots_of(&catalogue, &before.car, Kind::EngineMounts);
        let after =
            with_fitted(&catalogue, &before.car, &engine, k20, ShopKind::Engine, &[]).unwrap();
        let misbolt = crate::items::drivetrain_misfit(&catalogue, &after).unwrap();
        let crate::items::Fix::Fit(plate) = misbolt.fix.unwrap() else {
            panic!("an adapter plate fixes it");
        };
        assert_eq!(catalogue.adapters[plate].id, "adapter-plate.k-to-r");
    }

    /// Tires too wide for the hatch's arches go on once widebody fenders (front) and welded
    /// rear flares (rear) make the room.
    #[test]
    fn wider_arches_take_wider_tires() {
        let catalogue = builtin();
        let before = spec(0);
        let room = |car: &Item, axle| crate::items::wheel_room(&catalogue, car, axle).width;
        let (front, rear) = (room(&before.car, 0), room(&before.car, 1));
        // A wheel (rim and tire) wider than the arches take now, and within 40 mm more.
        let wider = |now: u16| {
            let room = crate::items::wheel_room(&catalogue, &before.car, 0);
            let tire = TireSize::all().position(|t| {
                t.width > now
                    && t.width <= now + 40
                    && 2.0 * t.radius() <= room.diameter
                    && t.rim >= room.min_rim.max(14)
                    && Rim::all().any(|r| t.fits(&r))
            })?;
            let size = TireSize::all().nth(tire)?;
            let rim = Rim::all().position(|r| size.fits(&r))?;
            Some((rim, tire))
        };
        let tires = shop(ShopKind::Tire, &["tire.*", "rim.*"]);
        let fit_tires = |at: &[u8], (rim, tire): (usize, usize)| Work::Fit {
            slots: at.iter().map(|&w| vec![w]).collect(),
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
        let wheels = slots_of(&catalogue, &before.car, Kind::Wheel);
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
        let tuning = shop(ShopKind::Car, &["vireo.fender.wide"]);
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
        let welder = shop(ShopKind::Chassis, &["vireo.flares.rear"]);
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
    #[test]
    fn a_tire_shop_puts_new_tires_on_all_four() {
        let catalogue = builtin();
        let before = spec(0);
        let tires = shop(ShopKind::Tire, &["tire.*", "rim.*"]);
        let wheels = slots_of(&catalogue, &before.car, Kind::Wheel);
        let size = TireSize::all()
            .position(|t| t == before.build.wheels[0].tire)
            .unwrap() as u16;
        let fit = Work::Fit {
            slots: wheels.iter().map(|&w| vec![w, 1]).collect(),
            supply: Supply::Part {
                def: def(&catalogue, "tire.sport"),
                variant: size,
                paint: 0,
            },
            keep: Vec::new(),
        };
        // The old tires are worn: they keep it, the new ones are new.
        let mut worn = before.clone();
        let mut condition = crate::saved::Condition::of_parts(&catalogue, &worn.car, 40.0, 95.0);
        condition.treads = [[0.3; crate::physics::tire::RIBS]; 4];
        // One has popped: the new one hasn't.
        condition.cords = [0.0, 1.0, 0.0, 0.0];
        condition.put_on(&catalogue, &mut worn.car);
        let done = run(&catalogue, &tires, &worn, &[fit]).unwrap();
        let now = crate::saved::Condition::of_parts(&catalogue, &done.spec.car, 40.0, 95.0);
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
        let other = TireSize::all()
            .position(|t| t.rim != before.build.wheels[0].rim.diameter)
            .unwrap() as u16;
        let wrong = Work::Fit {
            slots: vec![vec![wheels[0], 1]],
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
        let catalogue = builtin();
        let before = spec(1);
        let workshop = shop(ShopKind::Car, &["vireo.*"]);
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
        let workshop = shop(ShopKind::Car, &["*"]);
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
    /// puts it, `stash::try_work`); what it doesn't sell, a fit, a part taken off and the
    /// final drive's ratio are refused.
    #[test]
    fn a_tuning_shop_sells_into_the_trunk_held_or_shipped() {
        let catalogue = builtin();
        let tuning = named("Motorteile am Feldrand");
        let before = spec(0);
        let buy = |supply: Supply, to: Dest| Work::Buy { supply, to };
        let clutch = new(&catalogue, "clutch.sport");
        let done = run(
            &catalogue,
            &tuning,
            &before,
            &[buy(clutch.clone(), Dest::Trunk)],
        )
        .unwrap();
        assert_eq!(
            off_ids(&catalogue, &done.spec, &done.held),
            ["clutch.sport"]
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
        assert_eq!(off_ids(&catalogue, &done.spec, &done.held), ["k20"]);
        let to = place_of("Werkstatt Knockäcker");
        let done = run(&catalogue, &tuning, &before, &[buy(k20, Dest::Ship(to))]).unwrap();
        assert!(done.held.is_empty() && done.spec == before);
        assert_eq!(done.shipped.len(), 1);
        assert_eq!(done.shipped[0].0, to);
        // Held here only up to `SHOP_HOLD`.
        let full = vec![Item::new(&catalogue, def(&catalogue, "clutch.race").into(), 0); SHOP_HOLD];
        let mut bench = Bench::new(&catalogue, &tuning, &before, &full);
        assert!(bench.work(&buy(clutch.clone(), Dest::Here)).is_err());
        // Not what it doesn't sell, nor a part brought.
        let stock = new(&catalogue, "clutch.stock");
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
        // No fitting, nothing off, no ratio.
        let at = slots_of(&catalogue, &before.car, Kind::Clutch);
        let fit = Work::Fit {
            slots: vec![at.clone()],
            supply: clutch,
            keep: Vec::new(),
        };
        assert_eq!(
            run(&catalogue, &tuning, &before, &[fit]).unwrap_err(),
            ONLY_SELLS
        );
        let off = Work::Remove { slot: at };
        assert_eq!(
            run(&catalogue, &tuning, &before, &[off]).unwrap_err(),
            ONLY_SELLS
        );
        let ratio = Work::Knob {
            at: slots_of(&catalogue, &before.car, Kind::FinalDrive),
            knob: 0,
            value: 4.0,
        };
        assert!(run(&catalogue, &tuning, &before, std::slice::from_ref(&ratio)).is_err());
        let workshop = shop(ShopKind::Car, &[]);
        assert!(run(&catalogue, &workshop, &before, &[ratio]).is_ok());
        // On the wire as it was.
        let work = buy(new(&catalogue, "clutch.race"), Dest::Ship(7));
        assert_eq!(decode::<Work>(&encode(&work)), Some(work));
    }

    /// A car workshop selling only stock parts fits an aftermarket part brought, from the
    /// trunk or held there: track springs bought at a tuning shop.
    #[test]
    fn a_car_workshop_fits_an_aftermarket_part_brought() {
        let catalogue = builtin();
        let (tuning, workshop) = (
            named("Motorteile am Feldrand"),
            named("Werkstatt Knockäcker"),
        );
        assert!(!workshop.sells("vireo.spring.track"));
        let before = spec(0);
        let springs = new(&catalogue, "vireo.spring.track");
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
        assert_eq!(fitted.def(&catalogue).id, "vireo.spring.track");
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

    #[test]
    fn knobs_are_set_where_they_belong() {
        let catalogue = builtin();
        let before = spec(0);
        let damper = slots_of(&catalogue, &before.car, Kind::Damper)[0];
        let camber = Work::Knob {
            at: vec![damper],
            knob: 0,
            value: -1.5,
        };
        let aligner = shop(ShopKind::Alignment, &[]);
        let done = run(&catalogue, &aligner, &before, std::slice::from_ref(&camber)).unwrap();
        assert_eq!(done.spec.build.camber[0], -1.5);
        let dyno = shop(ShopKind::Dyno, &[]);
        assert!(run(&catalogue, &dyno, &before, &[camber]).is_err());
        let far = Work::Knob {
            at: vec![damper],
            knob: 0,
            value: -40.0,
        };
        assert!(run(&catalogue, &aligner, &before, &[far]).is_err());
    }

    #[test]
    fn settings_shown_in_the_game_become_works() {
        let catalogue = builtin();
        let before = spec(0);
        let setup = CarSetup::factory(0, 0);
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
        let catalogue = builtin();
        let before = spec(0);
        let tires = shop(ShopKind::Tire, &["tire.*", "rim.*"]);
        let rim = Rim::all()
            .position(|r| r == before.build.wheels[0].rim)
            .unwrap() as u16;
        let size = TireSize::all()
            .position(|t| t == before.build.wheels[0].tire)
            .unwrap() as u16;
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
        let catalogue = builtin();
        let before = spec(0);
        let tires = shop(ShopKind::Tire, &["tire.*", "rim.*"]);
        let wheels = slots_of(&catalogue, &before.car, Kind::Wheel);
        let rim = Rim::all()
            .position(|r| r == before.build.wheels[0].rim)
            .unwrap() as u16;
        let size = TireSize::all()
            .position(|t| t == before.build.wheels[0].tire)
            .unwrap() as u16;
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
        let race_id = |spec: &CarSpec, w: u8| {
            let wheel = spec.car.slots[usize::from(w)].as_ref().unwrap();
            (wheel.slots.iter().flatten())
                .map(|part| part.def(&catalogue).id.clone())
                .collect::<Vec<_>>()
        };
        for slots in [&wheels[..2], &wheels[..]] {
            let fit = Work::Fit {
                slots: slots.iter().map(|&w| vec![w]).collect(),
                supply: wheel(race.clone()),
                keep: Vec::new(),
            };
            let done = run(&catalogue, &tires, &before, &[fit]).unwrap();
            for &w in &wheels {
                let ids = race_id(&done.spec, w);
                assert_eq!(
                    ids.contains(&"tire.race".to_string()),
                    slots.contains(&w),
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
            slots: wheels[..2].iter().map(|&w| vec![w]).collect(),
            supply: wheel(Supply::Trunk(0)),
            keep: Vec::new(),
        };
        let refused = run(&catalogue, &tires, &with_tire, &[brought]).err();
        assert_eq!(
            refused.as_deref(),
            Some("A part brought goes into one place")
        );
    }
}
