//! The server's side of what players own (see `owned`): what they own read from what was
//! saved and back, and what they ask done with it.

use bevy::prelude::*;

use super::accounts::{Accounts, Belongings, GARAGE, held_at};
use super::bakes::BakedMaps;
use super::protocol::ToClient;
use super::server::Peer;
use super::shadow::Spot;
use crate::car::CarSetup;
use crate::cargo;
use crate::catalogue::{Catalogue, Shared};
use crate::fitting::{Bench, Work};
use crate::geometry::Fit;
use crate::geometry::fit::{self, Hit};
use crate::items::Item;
use crate::owned::{GARAGE_CARS, GARAGE_PARTS, Owned, Parked, SHOP_HOLD, Source, Stash, name};
use crate::physics::fuel::Grade;
use crate::saved::{self, Condition};
use crate::shops::{Shop, ShopKind};
use crate::spec::CarSpec;
use crate::trade::euros;

/// What `belongings` (as saved) come to: the car driven, if it reads, and the rest.
pub fn read(
    catalogue: &Shared,
    belongings: &Belongings,
    who: &str,
) -> (Option<(CarSpec, Condition)>, Owned) {
    let car = (belongings.car.as_ref()).and_then(|text| match saved::read(catalogue, text) {
        Ok(car) => Some(car),
        Err(e) => {
            warn!("{who}'s saved car: {e}; they get the start car");
            None
        }
    });
    let mut owned = Owned::default();
    for text in &belongings.garage {
        match saved::read(catalogue, text) {
            Ok((spec, condition)) => owned.cars.push(Parked { spec, condition }),
            Err(e) => warn!("A car in {who}'s garage: {e}; left out"),
        }
    }
    for (place, text) in &belongings.items {
        let items = saved::read_items(catalogue, text);
        if place == GARAGE {
            owned.parts.extend(items);
        } else if let Some(shop) = place.strip_prefix(&held_at("")) {
            owned.held_at_mut(shop).extend(items);
        } else {
            warn!("{who}'s parts at \"{place}\"? Left out");
        }
    }
    (car, owned)
}

/// What `peer` owns as it's saved: their car driven and the rest. A car the server is
/// building anew (it has no state yet) is saved as it's to be (its parts as worn as they
/// are and its tank full, unless it's to be in another condition).
pub fn belongings(peer: &Peer, catalogue: &Catalogue) -> Belongings {
    let one = |item: &Item| saved::write_items(catalogue, std::slice::from_ref(item));
    let owned = &peer.owned;
    let held = (owned.held.iter())
        .flat_map(|(shop, items)| items.iter().map(move |item| (held_at(shop), item)));
    let car = match peer.shadow.kept() {
        Some((spec, car)) => Some(saved::write(catalogue, spec, &Condition::of(car))),
        None => (peer.shadow.spec().filter(|_| !peer.shadow.lent())).map(|spec| {
            let condition = peer.shadow.condition_waiting().cloned().unwrap_or_else(|| {
                let tank = spec.build.chassis().tank.litres;
                let grade = Grade::petrol(spec.parts.octane());
                Condition::of_parts(catalogue, &spec.car, tank, grade)
            });
            saved::write(catalogue, spec, &condition)
        }),
    };
    Belongings {
        car,
        garage: (owned.cars.iter())
            .map(|parked| saved::write(catalogue, &parked.spec, &parked.condition))
            .collect(),
        items: (owned
            .parts
            .iter()
            .map(|item| (GARAGE.to_string(), one(item))))
        .chain(held.map(|(place, item)| (place, one(item))))
        .collect(),
    }
}

/// Tells `peer` what they own (and why what they asked wasn't done, if it wasn't).
pub fn tell(peer: &mut Peer, shops: &[Shop], why: Option<String>) {
    let mut owned = Box::new(peer.owned.view(shops));
    owned.money = peer.money;
    peer.tell(&ToClient::Owned { owned, why });
}

/// `peer`'s car is built as `spec` from now on: the server's copy is built anew, and the
/// player told.
pub(super) fn drive(peer: &mut Peer, spec: CarSpec, baked: &mut BakedMaps) {
    peer.shadow.set_spec(spec, baked);
    if let Some(spec) = peer.shadow.driven().cloned() {
        peer.tell(&ToClient::YourCar(Box::new(spec)));
    }
}

/// How full a new car's tank comes (the start car, one from a car dealer): half.
const NEW_TANK: f32 = 0.5;

/// The condition a new car `spec` comes in: new parts, the tank `NEW_TANK` full of pump
/// fuel.
pub fn new_condition(catalogue: &Catalogue, spec: &CarSpec) -> Condition {
    let litres = spec.build.chassis().tank.litres * NEW_TANK;
    Condition::of_parts(
        catalogue,
        &spec.car,
        litres,
        Grade::petrol(spec.parts.octane()),
    )
}

/// `drive`, another car than the one before: what didn't fit in that one is no concern of it.
pub(super) fn drive_another(peer: &mut Peer, spec: CarSpec, baked: &mut BakedMaps) {
    peer.fitting.known.clear();
    drive(peer, spec, baked);
}

/// The parents' gift: the server's start car, factory-built, for a player in the garage
/// park's hall with no car at all (none driven, none in the garage), out at the garage
/// park's marker.
fn free_car(peer: &mut Peer, catalogue: &Shared, baked: &mut BakedMaps) -> Result<(), String> {
    let Some((_, at, yaw)) = peer.home.filter(|_| peer.carless()) else {
        return Err("You have a car".into());
    };
    if !peer.owned.cars.is_empty() {
        return Err("You have cars in your garage".into());
    }
    let setup = CarSetup::start_car(catalogue);
    peer.shadow.anchor(Spot {
        at,
        yaw,
        parked: true,
        hold: 0.0,
        start: false,
    });
    info!("Player {}: given the start car", peer.id);
    let spec = CarSpec::of(&setup);
    peer.shadow.set_condition(new_condition(catalogue, &spec));
    drive_another(peer, spec, baked);
    Ok(())
}

/// Does what `peer` asked (as far as the rules allow), and tells them what they own now.
pub fn act(
    peer: &mut Peer,
    stash: Stash,
    shops: &[Shop],
    catalogue: &Shared,
    baked: &mut BakedMaps,
) {
    let why = try_act(peer, stash, shops, catalogue, baked).err();
    if let Some(why) = &why {
        info!("Player {}: {stash:?} not done: {why}", peer.id);
    }
    tell(peer, shops, why);
}

/// The shop the car is at (`here`), if it keeps loose parts (`ShopKind::keeps_parts`):
/// only there are they loaded, unloaded or shipped home.
fn keeping<'a>(here: Option<(usize, &'a Shop)>, what: &str) -> Result<&'a Shop, String> {
    match here {
        Some((_, shop)) if shop.kind.keeps_parts() => Ok(shop),
        Some((_, shop)) => Err(format!(
            "{} doesn't keep parts: {what} at the garage park or a shop that fits or buys them",
            shop.name
        )),
        None => Err(format!("Stop at a shop or the garage park to {what}")),
    }
}

fn try_act(
    peer: &mut Peer,
    stash: Stash,
    shops: &[Shop],
    catalogue: &Shared,
    baked: &mut BakedMaps,
) -> Result<(), String> {
    let here = peer.at_shop().and_then(|i| Some((i, shops.get(i)?)));
    if let (Stash::Drive { car }, Some((_, at, yaw))) = (stash, peer.home)
        && peer.carless()
    {
        // Out of the garage park's hall without a car: in one of the garage's.
        let picked = (usize::from(car) < peer.owned.cars.len())
            .then(|| peer.owned.cars.remove(usize::from(car)))
            .ok_or("That's gone already")?;
        peer.owned.touch();
        let spot = Spot {
            at,
            yaw,
            parked: true,
            hold: 0.0,
            start: false,
        };
        peer.shadow.anchor(spot);
        peer.shadow.set_condition(picked.condition);
        drive_another(peer, picked.spec, baked);
        return Ok(());
    }
    if stash == Stash::FreeCar {
        return free_car(peer, catalogue, baked);
    }
    let Some(mut spec) = peer.shadow.spec().cloned() else {
        return Err("You have no car yet".into());
    };
    if peer.shadow.lent() {
        return Err("Not while you drive a lent car".into());
    }
    let none = || "That's gone already".to_string();
    let garage =
        |here: Option<(usize, &Shop)>| here.is_some_and(|(_, shop)| shop.kind == ShopKind::Garage);
    let owned = &mut peer.owned;
    match stash {
        Stash::Unload { item } => {
            let shop = keeping(here, "unload")?;
            let part = spec.cargo.get(usize::from(item)).ok_or_else(none)?;
            if shop.kind == ShopKind::Garage {
                if owned.parts.len() >= GARAGE_PARTS {
                    return Err("Your garage is full".into());
                }
                owned.parts.push(part.clone());
            } else {
                let held = owned.held_at_mut(&shop.name);
                if held.len() >= SHOP_HOLD {
                    return Err(format!(
                        "{} holds {SHOP_HOLD} parts for you at most",
                        shop.name
                    ));
                }
                if !shop.kind.room_for(catalogue, held, Some(part)) {
                    return Err(format!("{} keeps no more engines for you", shop.name));
                }
                held.push(part.clone());
            }
            spec.cargo.remove(usize::from(item));
        }
        Stash::Load { item } => {
            let shop = keeping(here, "load")?;
            let from = if shop.kind == ShopKind::Garage {
                &mut owned.parts
            } else {
                owned.held_at_mut(&shop.name)
            };
            let part = from.get(usize::from(item)).ok_or_else(none)?;
            if !cargo::fits(catalogue, &spec.car, &spec.cargo, part) {
                return Err(format!(
                    "No room in the trunk for the {}",
                    name(catalogue, part)
                ));
            }
            spec.cargo.push(from.remove(usize::from(item)));
        }
        Stash::ShipHome { from, item } => {
            let shop = keeping(here, "ship parts to your garage")?;
            if owned.parts.len() >= GARAGE_PARTS {
                return Err("Your garage is full".into());
            }
            let part = match from {
                Source::Trunk => {
                    (spec.cargo.get(usize::from(item))).ok_or_else(none)?;
                    spec.cargo.remove(usize::from(item))
                }
                Source::Here if shop.kind == ShopKind::Garage => {
                    return Err("It's in your garage".into());
                }
                Source::Here => {
                    let held = owned.held_at_mut(&shop.name);
                    held.get(usize::from(item)).ok_or_else(none)?;
                    held.remove(usize::from(item))
                }
            };
            owned.parts.push(part);
        }
        Stash::Ship { item, shop: to } => {
            if !garage(here) {
                return Err("Parts are shipped to shops from the garage park".into());
            }
            let to = shops
                .get(usize::from(to))
                .filter(|shop| shop.kind != ShopKind::Garage && shop.kind.keeps_parts());
            let to = to.ok_or("Not a shop")?;
            owned.parts.get(usize::from(item)).ok_or_else(none)?;
            if owned.held_at(&to.name).len() >= SHOP_HOLD {
                return Err(format!(
                    "{} holds {SHOP_HOLD} parts for you at most",
                    to.name
                ));
            }
            let part = &owned.parts[usize::from(item)];
            if !(to.kind).room_for(catalogue, owned.held_at(&to.name), Some(part)) {
                return Err(format!("{} keeps no more engines for you", to.name));
            }
            let part = owned.parts.remove(usize::from(item));
            owned.held_at_mut(&to.name).push(part);
        }
        // (Handled above.)
        Stash::FreeCar => return Err("You have a car".into()),
        Stash::Drive { car } => {
            if !garage(here) {
                return Err("Cars are switched at the garage park".into());
            }
            owned.cars.get(usize::from(car)).ok_or_else(none)?;
            let Some((_, now)) = peer.shadow.kept() else {
                return Err("Your car isn't there yet".into());
            };
            let condition = Condition::of(now);
            // The wear on its parts, for what the player is told.
            condition.put_on(catalogue, &mut spec.car);
            let picked = owned.cars.remove(usize::from(car));
            owned
                .cars
                .insert(usize::from(car), Parked { spec, condition });
            owned.touch();
            peer.shadow.set_condition(picked.condition);
            drive_another(peer, picked.spec, baked);
            return Ok(());
        }
    }
    owned.touch();
    drive(peer, spec, baked);
    Ok(())
}

/// Does the works `peer` asked for (request `id`) at the shop their car is at, all or
/// none, and tells them the car as it is now, what they own (and why it wasn't done, if it
/// wasn't), and that the request is answered.
pub fn work(
    peer: &mut Peer,
    id: u32,
    works: &[Work],
    shops: &[Shop],
    catalogue: &Shared,
    baked: &mut BakedMaps,
    accounts: Option<&Accounts>,
) {
    let (why, misfits) = match try_work(peer, works, shops, catalogue, baked) {
        Ok((said, price)) => {
            if price != 0 {
                peer.pay(-price, accounts, catalogue);
            }
            (said, Vec::new())
        }
        Err(Refusal { why, misfits }) => {
            info!("Player {}: works not done: {why}", peer.id);
            (Some(why), misfits)
        }
    };
    if let Some(car) = peer.shadow.spec().map(|spec| spec.car.clone()) {
        tell_fit(peer, catalogue, &car, &misfits);
    }
    if let Some(spec) = peer.shadow.driven().cloned() {
        peer.tell(&ToClient::YourCar(Box::new(spec)));
    }
    tell(peer, shops, why);
    peer.tell(&ToClient::Done { id });
}

/// How many cars' misfits are kept for a player.
const KEPT: usize = 4;

/// How the parts of a player's car fit it: worked out once for each change of the car, and what
/// the player was told of it last.
#[derive(Default)]
pub struct Fitting {
    /// What hits what in the last few cars asked about (the one there is, those a dialog tries), by
    /// what they're built of and set to (`fit::key`), the latest last.
    found: Vec<(u64, Vec<Hit>)>,
    /// What hit what in the car since it's this one, each as deep as it was at the most: a part
    /// that didn't fit may go back where it was.
    known: Vec<Hit>,
    told: Fit,
}

impl Fitting {
    /// How many misfits of the car are known, for tests.
    #[cfg(test)]
    pub fn knows(&self) -> usize {
        self.known.len()
    }

    /// What hits what in `car`.
    fn of(&mut self, catalogue: &Shared, car: &Item) -> &[Hit] {
        let key = fit::key(catalogue, car);
        let found = match self.found.iter().position(|(of, _)| *of == key) {
            Some(at) => self.found.remove(at),
            None => (key, fit::check(catalogue, car)),
        };
        if self.found.len() >= KEPT {
            self.found.remove(0);
        }
        self.found.push(found);
        &self.found[self.found.len() - 1].1
    }
}

/// Tells `peer` what hits what in their `car`, and in what was just `refused`, unless that's what
/// they know.
pub fn tell_fit(peer: &mut Peer, catalogue: &Shared, car: &Item, refused: &[Hit]) {
    let solids = |hits: &[Hit]| hits.iter().map(Hit::collision).collect();
    let fit = Fit {
        hits: solids(peer.fitting.of(catalogue, car)),
        refused: solids(refused),
    };
    // (A refusal is told again: the game forgets the last one as it asks.)
    if peer.fitting.told != fit || !refused.is_empty() {
        peer.tell(&ToClient::Fit(Box::new(fit.clone())));
        peer.fitting.told = fit;
    }
}

/// Why works aren't done, and what would hit what if they were, if that's why.
#[derive(Debug)]
struct Refusal {
    why: String,
    misfits: Vec<Hit>,
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self {
            why,
            misfits: Vec::new(),
        }
    }
}

impl From<&str> for Refusal {
    fn from(why: &str) -> Self {
        why.to_string().into()
    }
}

/// Tells `peer` what would come of `works` at the shop their car is at (their trial `id`): why
/// they'd be refused, and what would hit what.
pub fn try_out(peer: &mut Peer, id: u32, works: &[Work], shops: &[Shop], catalogue: &Shared) {
    let refused = worked_out(peer, works, shops, catalogue).err();
    let (why, hits) = refused.map_or((None, Vec::new()), |Refusal { why, misfits }| {
        (Some(why), misfits.iter().map(Hit::collision).collect())
    });
    peer.tell(&ToClient::Tried { id, why, hits });
}

/// What comes of works, before any of it is so.
struct Worked<'s> {
    shop: &'s Shop,
    done: crate::fitting::Done,
    /// What the player has to pay for them (cents).
    price: i64,
    /// Where parts bought to be shipped go (`shipping`).
    shipped: Vec<(Option<&'s str>, Item)>,
    /// How the car is that they're done on, if it's not one still being built.
    condition: Option<Condition>,
    /// Nothing's any different.
    same: bool,
}

/// The works done (what the player should hear about it, if anything: parts thrown away; and what
/// they have to pay), or why not.
fn try_work(
    peer: &mut Peer,
    works: &[Work],
    shops: &[Shop],
    catalogue: &Shared,
    baked: &mut BakedMaps,
) -> Result<(Option<String>, i64), Refusal> {
    let Worked {
        shop,
        done,
        price,
        shipped,
        condition,
        same,
    } = worked_out(peer, works, shops, catalogue)?;
    if same {
        return Ok((None, 0));
    }
    // So many engines a day a player has the server work out.
    let counted = peer.counted();
    let hardware = done.spec.parts.hardware();
    let same_engine = (peer.shadow.spec()).is_some_and(|spec| spec.parts == done.spec.parts);
    if done.spec.parts.runs()
        && !same_engine
        && !baked.at_hand(&hardware)
        && let Some(why) = baked.too_many(counted.as_deref())
    {
        return Err(why.into());
    }
    // The car is as worn as the parts in it now: a new part is new, one brought as worn
    // as it was (the server says so, not the game).
    let condition = condition.map(|condition| {
        Condition::of_parts(catalogue, &done.spec.car, condition.fuel, condition.grade)
    });
    if done.held != peer.owned.held_at(&shop.name) {
        *peer.owned.held_at_mut(&shop.name) = done.held;
        peer.owned.touch();
    }
    for (to, part) in shipped {
        match to {
            None => peer.owned.parts.push(part),
            Some(to) => peer.owned.held_at_mut(to).push(part),
        }
        peer.owned.touch();
    }
    peer.shadow.counted = counted;
    peer.shadow.set_spec(done.spec, baked);
    if let Some(condition) = condition {
        peer.shadow.set_condition(condition);
    }
    let baking = peer.shadow.pending();
    let mut said = Vec::new();
    if !done.thrown.is_empty() {
        said.push(format!(
            "No room in the trunk or the shop for the old {}: thrown away",
            done.thrown.join(", ")
        ));
    }
    if baking {
        let queue = match peer.shadow.bakes_before(baked) {
            0 => String::new(),
            1 => " (one other comes first)".to_string(),
            before => format!(" ({before} others come first)"),
        };
        said.push(format!(
            "The engine's maps are being worked out{queue}: it runs as it was until they're done"
        ));
    }
    Ok(((!said.is_empty()).then(|| said.join(". ")), price))
}

/// What comes of `works` on `peer`'s car at the shop it's at, or why they aren't done.
fn worked_out<'s>(
    peer: &mut Peer,
    works: &[Work],
    shops: &'s [Shop],
    catalogue: &Shared,
) -> Result<Worked<'s>, Refusal> {
    let here = peer.at_shop().filter(|&i| i < shops.len());
    let shop = here.map(|i| &shops[i]).ok_or("Stop at a shop for that")?;
    let mut spec = peer.shadow.spec().cloned().ok_or("You have no car yet")?;
    if peer.shadow.lent() {
        return Err("Not while you drive a lent car".into());
    }
    // The parts as worn as the car is now (unless the car driven is still the one before
    // a change whose maps are baking: then the parts are as they went in).
    let condition = (peer.shadow.kept())
        .filter(|_| !peer.shadow.pending())
        .map(|(_, car)| Condition::of(car));
    if let Some(condition) = &condition {
        condition.put_on(catalogue, &mut spec.car);
    }
    let mut bench = Bench::new(catalogue, shop, &spec, peer.owned.held_at(&shop.name));
    for work in works {
        bench.work(work)?;
    }
    let done = bench.finish()?;
    let price = crate::fitting::price(catalogue, &shop.kind, works);
    if price > peer.money {
        let (costs, has) = (euros(price), euros(peer.money));
        return Err(format!("That costs {costs}, and there's {has} in your wallet").into());
    }
    // Nothing new may be in anything's way. (What already is stays, and stays drivable: a change
    // of the catalogue can do that to a car.)
    // (Settings that move the wheels count: `fit::key`.)
    if fit::key(catalogue, &done.spec.car) != fit::key(catalogue, &spec.car) {
        let fitting = &mut peer.fitting;
        let had = fitting.of(catalogue, &spec.car).to_vec();
        fit::remember(&mut fitting.known, had);
        let misfits = {
            let known = std::mem::take(&mut fitting.known);
            let misfits = fit::new_hits(&known, fitting.of(catalogue, &done.spec.car));
            fitting.known = known;
            misfits
        };
        if let Some(why) = fit::line(&misfits) {
            return Err(Refusal { why, misfits });
        }
    }
    let shipped = shipping(&peer.owned, &done.shipped, here, shops, catalogue)?;
    let same =
        done.spec == spec && done.held == peer.owned.held_at(&shop.name) && shipped.is_empty();
    Ok(Worked {
        shop,
        done,
        price,
        shipped,
        condition,
        same,
    })
}

/// Where parts bought to be shipped (`Dest::Ship`, from the shop `here`) go: `None` the
/// garage, else the shop's name; or why not (not a shop that keeps parts, this very shop,
/// no room there: the rules of `Stash::Ship`).
fn shipping<'s>(
    owned: &Owned,
    shipped: &[(u16, Item)],
    here: Option<usize>,
    shops: &'s [Shop],
    catalogue: &Catalogue,
) -> Result<Vec<(Option<&'s str>, Item)>, String> {
    let mut out: Vec<(Option<&str>, Item)> = Vec::new();
    for (to, part) in shipped {
        let i = usize::from(*to);
        let to = (shops.get(i))
            .filter(|shop| shop.kind.keeps_parts())
            .ok_or("Parts are shipped only to shops that keep them")?;
        if Some(i) == here {
            return Err(format!("You're at {}: it holds it for you here", to.name));
        }
        if to.kind == ShopKind::Garage {
            let going = out.iter().filter(|(at, _)| at.is_none()).count();
            if owned.parts.len() + going >= GARAGE_PARTS {
                return Err("Your garage is full".into());
            }
            out.push((None, part.clone()));
            continue;
        }
        let mut there = owned.held_at(&to.name).to_vec();
        there.extend(
            (out.iter())
                .filter(|(at, _)| *at == Some(to.name.as_str()))
                .map(|(_, p)| p.clone()),
        );
        if there.len() >= SHOP_HOLD {
            return Err(format!(
                "{} holds {SHOP_HOLD} parts for you at most",
                to.name
            ));
        }
        if !to.kind.room_for(catalogue, &there, Some(part)) {
            return Err(format!("{} keeps no more engines for you", to.name));
        }
        out.push((Some(to.name.as_str()), part.clone()));
    }
    Ok(out)
}

/// A player at a car dealer buys its trim `trim` (in the catalogue's `trims`): the car they
/// drove goes into their garage with what's in its trunk, or is traded in (gone, trunk and
/// all). Away from a dealer only with `trust` (`Server::trust_placements`). The trim's name,
/// or why not.
pub fn buy(
    peer: &mut Peer,
    trim: u16,
    trade_in: bool,
    trust: bool,
    shops: &[Shop],
    catalogue: &Shared,
    baked: &mut BakedMaps,
) -> Result<String, String> {
    let shop = (peer.at_shop())
        .and_then(|i| shops.get(i))
        .filter(|shop| shop.kind == ShopKind::Showroom);
    let made = catalogue
        .trims
        .get(usize::from(trim))
        .ok_or("No such car")?;
    match shop {
        Some(shop) if !shop.sells(&made.id) => {
            return Err(format!("{} doesn't sell the {}", shop.name, made.name));
        }
        None if !trust => {
            return Err("Cars are bought at car dealers".into());
        }
        _ => {}
    }
    let spec = CarSpec::of(&CarSetup::of_trim(catalogue, &made.id).ok_or("No such car")?);
    let condition = new_condition(catalogue, &spec);
    bought(peer, (spec, Some(condition)), catalogue, baked, trade_in)?;
    Ok(made.name.clone())
}

/// The car a catalogue's trim makes (`trim`, by its place), but its tree as `car` (worn,
/// another paint): a used car's.
pub(super) fn spec_of_trim(catalogue: &Shared, trim: usize, car: &Item) -> Option<CarSpec> {
    let made = catalogue.trims.get(trim)?;
    let mut spec = CarSpec::of(&CarSetup::of_trim(catalogue, &made.id)?);
    let (build, parts) = car.resolve(catalogue).ok()?;
    (spec.car, spec.build, spec.parts) = (car.clone(), build, parts);
    Some(spec)
}

/// A player bought a car (`spec`, in a condition if it's not just built): the one they drove goes
/// into their garage, with what's in its trunk (refused if the garage is full), unless it's
/// traded in.
pub(super) fn bought(
    peer: &mut Peer,
    (spec, condition): (CarSpec, Option<Condition>),
    catalogue: &Catalogue,
    baked: &mut BakedMaps,
    trade_in: bool,
) -> Result<(), String> {
    if peer.shadow.lent() {
        return Err("Not while you drive a lent car".into());
    }
    if let Some((old, car)) = peer.shadow.kept().filter(|_| !trade_in) {
        if peer.owned.cars.len() >= GARAGE_CARS {
            return Err(format!("Your garage holds {GARAGE_CARS} cars at most"));
        }
        let mut parked = Parked {
            spec: old.clone(),
            condition: Condition::of(car),
        };
        parked.condition.put_on(catalogue, &mut parked.spec.car);
        peer.owned.cars.push(parked);
        peer.owned.touch();
    }
    if let Some(condition) = condition {
        peer.shadow.set_condition(condition);
    }
    drive_another(peer, spec, baked);
    Ok(())
}

/// The least time between two tunes from a car's laptop (s): a slider moved along sends
/// one when it settles, not every step.
const RETUNE_GAP: f64 = 0.1;

/// A tune `peer`'s game sent from the laptop in their car (`ToServer::LaptopTune`): put on
/// the car's ECU as it drives (`Shadow::retune`), if the car has a laptop and a
/// programmable ECU this tune is for. Told back with the ECU as it is now and why not.
pub fn laptop_tune(
    peer: &mut Peer,
    ecu: crate::physics::engine::ecu::Ecu,
    catalogue: &Catalogue,
    now: f64,
) {
    let Some(spec) = peer.shadow.driven() else {
        return;
    };
    let had = spec.ecu.clone();
    let why = laptop_refuses(peer, &ecu, catalogue, now);
    if why.is_none() {
        peer.retuned = now;
        peer.shadow.retune(ecu.clone());
    } else if let Some(why) = &why {
        info!("Player {}: laptop tune refused: {why}", peer.id);
    }
    let ecu = if why.is_none() { ecu } else { had };
    peer.tell(&ToClient::Retuned {
        ecu: Box::new(ecu),
        why,
    });
}

/// `peer`'s seat or a mirror set from the driver's seat (`ToServer::Adjust`): put on the car as it
/// drives, if it's one of those and goes that far (`crate::adjust::refused`). Told back.
pub fn adjust(
    peer: &mut Peer,
    at: crate::fitting::Path,
    knob: u8,
    value: f32,
    catalogue: &Catalogue,
) {
    let Some(spec) = peer.shadow.driven() else {
        return;
    };
    let speed = (peer.shadow.car()).map_or(0.0, |car| car.body.velocity.length());
    let why = if peer.shadow.lent() {
        Some("Not while you drive a lent car".into())
    } else if peer.shadow.pending() {
        Some("Not while the engine's maps are worked out".into())
    } else {
        crate::adjust::refused(catalogue, &spec.car, (&at, knob, value), speed)
    };
    if why.is_none() {
        peer.shadow.adjust(&at, knob, value);
    }
    peer.tell(&ToClient::Adjusted {
        at,
        knob,
        value,
        why,
    });
}

/// Why a laptop's tune `ecu` can't go on `peer`'s car now, if it can't.
fn laptop_refuses(
    peer: &Peer,
    ecu: &crate::physics::engine::ecu::Ecu,
    catalogue: &Catalogue,
    now: f64,
) -> Option<String> {
    let spec = peer.shadow.driven()?;
    if peer.shadow.lent() {
        return Some("Not while you drive a lent car".into());
    }
    if peer.shadow.pending() {
        return Some("Not while the engine's maps are worked out".into());
    }
    if !crate::items::Gadgets::of(catalogue, &spec.car).laptop {
        return Some("There's no laptop in the car".into());
    }
    let model = spec.parts.ecu_def();
    if model.model.carburettor {
        return Some(format!("The {} can't be tuned", model.name));
    }
    if model.model.flashed {
        return Some(format!(
            "The {} is only flashed at a dyno: from a laptop it can't be tuned",
            model.name
        ));
    }
    let fitted = &spec.ecu;
    if ecu.model != fitted.model
        || ecu.cylinders != fitted.cylinders
        || ecu.displacement != fitted.displacement
    {
        return Some("That tune isn't for the car's ECU and engine".into());
    }
    if let Err(why) = ecu.fine() {
        return Some(why);
    }
    if now - peer.retuned < RETUNE_GAP {
        return Some("Too many tunes at once".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every trim makes its own car, also where a chassis has two with the same engine
    /// (the Bothy's 2.4 and 2.4 AWD): buying one was looked up by its engine.
    #[test]
    fn every_trim_makes_its_own_car() {
        let catalogue = crate::catalogue::builtin();
        for (i, trim) in catalogue.trims.iter().enumerate() {
            let spec = spec_of_trim(&catalogue, i, &trim.car).expect(&trim.id);
            assert_eq!(spec.car, trim.car, "{}", trim.id);
            let new = CarSetup::of_trim(&catalogue, &trim.id).expect(&trim.id);
            assert_eq!(CarSpec::of(&new).car, trim.car, "{}", trim.id);
        }
        let awd = (catalogue.trims.iter())
            .find(|trim| trim.name.contains("AWD"))
            .expect("an AWD trim");
        let new = CarSetup::of_trim(&catalogue, &awd.id).unwrap();
        assert!(
            matches!(
                new.engine.drive,
                crate::physics::drivetrain::Drive::All { .. }
            ),
            "{}",
            awd.id
        );
    }
}
