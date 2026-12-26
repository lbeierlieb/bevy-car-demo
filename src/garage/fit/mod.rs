//! The window of car workshops, tuning shops, tire shops and engine shops (in the
//! workshop, `bay`). Tuning shops only sell (user's decision): their tree is only to look
//! at, and their fitting dialog ends in "Buy it" (into the trunk, held there, or shipped
//! to a shop that keeps parts). Its first screen is the car's tree as it is: every slot a row, with
//! what's in it, parts opening and closing; the slots the shop works on go on to their
//! screens, the others are greyed; what the car lacks to run or drive is marked. A slot's
//! screen: what's fitted (and how worn), taking it off (with what's on it), replacing it
//! with the same part new, new parts the shop sells (in a size and paint), parts brought
//! in the trunk or held here. Tire shops also make new wheels of a rim and a tire, make
//! loose wheels and take them apart. Engine shops also work on an engine or long block
//! brought (in the trunk or held there), and rebore blocks (with pistons of the new size).
//! An exhaust manifold's screen says what it is (primaries, branches, collectors, mounts)
//! and lists its mounts; turbos go on, and come off, every mount at once (new ones, or as
//! many alike brought). A new part that would leave the gearbox not bolting to the engine
//! says why, and is still offered (a swap goes a part at a time). Where the new part and
//! the one fitted both have something in a slot, it asks which stays ("What stays": a
//! whole engine keeps the car's gearbox by default where it bolts). Every change is asked
//! of the server (`fitting::Work`), which answers with the car.

mod dialog;
mod engines;
mod facts;
mod list;
mod slot;
mod tree;
mod tubes;
mod wheels;

use bevy_egui::egui;

use super::spot::Route;
use crate::car::Car;
use crate::catalogue::Catalogue;
use crate::chassis::RollBar;
use crate::fitting::{
    Dest, HELD, IN_TRUNK, Path, Supply, Work, bore_name, choices, drives_nothing, engine_on,
    fits_into, goes_into, hub_at, item_in, lists_into, loose, mounts, new_paints, root_of, slot_at,
    slot_in, wares, wares_of, wheel_of, with_fitted, worked_on,
};
use crate::items::{Does, Item, Kind, OVERSIZES, Size, drivetrain_misfit};
use crate::menu::kit;
use crate::net::Connection;
use crate::owned::name;
use crate::physics::drivetrain::Coupler;
use crate::physics::engine::hardware::{Collector, Made};
use crate::physics::springs::Spring;
use crate::shops::{Job, Shop, ShopKind, Trades};
use crate::trade::worn_name;
use crate::wheels::{TireSize, Wheel};

use dialog::*;
use engines::*;
use facts::*;
use list::*;
use slot::*;
use tree::*;
use tubes::*;
use wheels::*;

/// The works that put springs on, and what those are, for people.
type SpringSet = Option<(Vec<Work>, String)>;

/// What springs were looked for with (`Fitter::springs`): the works they go on with, the car, and
/// what's in its trunk and held here (a spring brought is told by its place there).
#[derive(PartialEq)]
struct SpringsFor {
    works: Vec<Work>,
    car: Item,
    trunk: Vec<Item>,
    held: Vec<Item>,
}

/// The window's screens, in a stack (the first the car's slots).
#[derive(Clone, Debug, PartialEq)]
pub enum Screen {
    /// A slot (the car's own slots at none): what's in it, and what can go in.
    Slot(Path),
    /// What the shop sells that fits the car, by group (and what would fit once something
    /// else is in).
    Parts,
    /// The fitting dialog: a new part (one of the shop's wares, as `fitting::wares` gives
    /// it) or one brought (`Supply::Trunk`, `Held`), from the slot whose screen it was
    /// picked on (none: from the parts list). At a tuning shop it buys the part instead.
    Ware(Supply, Option<Path>),
    /// A new wheel, rim and tire, for a wheel's slot (tire shops).
    NewWheel(Path),
    /// A loose wheel of a rim brought (tire shops).
    MakeWheel,
    /// A loose part (`[IN_TRUNK, i]` or `[HELD, i]`): its slots the shop works on (engine
    /// shops: an engine or long block brought).
    Loose(Path),
    /// A part made of tube for the slot at a path (fabrication shops).
    Tubes(Path),
    /// The block at a path bored over (engine shops).
    Rebore(Path),
}

/// The screens open, and what's picked on them.
pub struct Fitter {
    screens: Vec<Screen>,
    /// Per screen under the top one, the row that went on from it: focused again on
    /// coming back (as in the central menu).
    came_from: Vec<Option<egui::Id>>,
    /// Focus this row next pass (coming back to a screen).
    refocus: Option<egui::Id>,
    /// The screen the picks are for (made afresh for another).
    picks_for: Option<Screen>,
    /// A new part's size (`PartDef::variants`) and paint.
    variant: usize,
    paint: usize,
    /// A new wheel's rim (its definition and fitment: `PartDef::variants`) and tire (its
    /// definition and size).
    rim: (usize, usize),
    tire: (usize, TireSize),
    /// A loose wheel's rim, among the rims brought (trunk first, then what's held).
    brought_rim: usize,
    /// The oversize a block is to be bored to.
    bore: usize,
    /// A new part's slots where it and the part it replaces both have something: each
    /// place with whether the old one's stays (`fitting::choices`).
    keep: Vec<(u8, bool)>,
    /// The fitting dialog's place (among `places`), whether what's on the part fitted
    /// there comes off with it rather than moving over, and whether every "What stays"
    /// choice is shown.
    place: usize,
    take_off: bool,
    more: bool,
    /// The parts list shows only what fits now.
    only_now: bool,
    /// Where a part bought goes (a tuning shop's dialog), as picked.
    dest: Option<Dest>,
    /// Where on the car what the screen is about is (its slot), for looking at it.
    pub at: Option<Path>,
    /// The springs that go on with a damper (`spring_set`), and what they were looked for with.
    springs: Option<(SpringsFor, SpringSet)>,
    /// What would hit what if the part in the dialog were fitted, as the server says.
    pub would: Vec<crate::geometry::Collision>,
    /// The part being made of tube, and how it's drawn in the car (in the body's design frame).
    making: Option<Making>,
    pub drawn: Vec<crate::geometry::Solid>,
    /// The tree's parts opened or closed by the player (by path; others as `open_at_first`).
    open: std::collections::HashMap<Path, bool>,
}

impl Default for Fitter {
    fn default() -> Self {
        let tire = TireSize {
            width: 185,
            aspect: 60,
            rim: 14,
        };
        Self {
            screens: Vec::new(),
            came_from: Vec::new(),
            refocus: None,
            picks_for: None,
            variant: 0,
            paint: 0,
            rim: (0, 0),
            tire: (0, tire),
            brought_rim: 0,
            bore: 1,
            keep: Vec::new(),
            place: 0,
            take_off: false,
            more: false,
            only_now: false,
            dest: None,
            at: None,
            springs: None,
            would: Vec::new(),
            making: None,
            drawn: Vec::new(),
            open: std::collections::HashMap::new(),
        }
    }
}

impl Fitter {
    /// The springs that go on with `works` on `car` with `trunk` in it and `held` here: looked for
    /// with `find` when any of them changed.
    fn springs_with(
        &mut self,
        works: &[Work],
        (car, trunk, held): Tree,
        find: impl FnOnce() -> SpringSet,
    ) -> &SpringSet {
        let known = (self.springs.as_ref()).is_some_and(|(of, _)| {
            of.works == works && of.car == *car && of.trunk == trunk && of.held == held
        });
        if !known {
            let of = SpringsFor {
                works: works.to_vec(),
                car: car.clone(),
                trunk: trunk.to_vec(),
                held: held.to_vec(),
            };
            self.springs = Some((of, find()));
        }
        &self.springs.as_ref().expect("just found").1
    }

    /// Whether a screen past the first is open (back goes to it, not to the car).
    pub fn deeper(&self) -> bool {
        self.screens.len() > 1
    }

    /// Back a screen: false at the first (back to the car).
    pub fn back(&mut self) -> bool {
        if self.screens.len() > 1 {
            self.pop();
            true
        } else {
            false
        }
    }

    /// Asks for the focus on the row gone on from, when back on a screen: before the
    /// window's panel claims the focus (it keeps a focus asked for before its widget is
    /// drawn).
    pub fn refocus(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.refocus.take() {
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    fn push(&mut self, screen: Screen, ctx: &egui::Context) {
        let focused = ctx.memory(|m| m.focused());
        // A click doesn't focus: the row clicked then.
        let clicked = ctx.interaction_snapshot(|i| i.clicked);
        self.came_from.push(focused.or(clicked));
        // Coming back, the tree shows the slot gone into.
        if let Screen::Slot(path) = &screen
            && !loose(path)
        {
            for n in 1..path.len() {
                self.open.insert(path[..n].to_vec(), true);
            }
        }
        self.screens.push(screen);
        // The new screen starts at its first row (rows on different screens can share
        // egui's ids, which would keep the focus where it was).
        if let Some(id) = focused {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }

    fn pop(&mut self) {
        self.screens.pop();
        self.refocus = self.came_from.pop().flatten();
    }

    /// Back to the first screen, on the row gone on from there.
    fn back_to_first(&mut self) {
        self.screens.truncate(1);
        self.refocus = self.came_from.first().copied().flatten();
        self.came_from.clear();
    }
}

/// What the window needs besides the screens.
pub struct Bench<'a> {
    pub catalogue: &'a crate::catalogue::Shared,
    pub shop: &'a Shop,
    pub car: &'a Car,
    /// The car's tree with its parts as worn as the car is now (`Condition::put_on`).
    pub worn: &'a Item,
    /// What the shop holds for the player.
    pub held: &'a [Item],
    pub connection: &'a mut Connection,
    /// The server's shops (where a part bought can be shipped), and this one's place.
    pub shops: &'a [crate::shops::Placed],
    pub here: usize,
    /// How what's looked at runs, if it's a tube.
    pub route: Option<&'a Route>,
}

impl<'a> Bench<'a> {
    /// The car's tree, the trunk and what's held: where paths go.
    fn tree(&self) -> (&'a Item, &'a [Item], &'a [Item]) {
        (self.worn, &self.car.setup.cargo, self.held)
    }

    fn at(&self, path: &[u8]) -> Option<&'a Item> {
        item_in(self.tree(), path)
    }

    fn kinds(&self, path: &[u8]) -> Option<(Kind, &'a crate::items::SlotDef)> {
        let slot = slot_in(self.catalogue, self.tree(), path)?;
        Some((slot.kind, slot))
    }

    /// What the shop sells for the slot at `path` (`wares_at`).
    fn wares_for(&self, path: &[u8]) -> Vec<Supply> {
        wares_at(self.catalogue, self.shop, self.tree(), path)
    }

    /// The long block the slot at `path` is in, if it's in one.
    fn block_above(&self, path: &[u8]) -> Option<&'a Item> {
        block_above(self.catalogue, self.tree(), path)
    }

    /// Whether the shop only sells (a tuning shop: its dialog buys, its tree is to look at).
    fn sells_only(&self) -> bool {
        self.shop.kind.only_sells()
    }

    /// The part `supply` says: new as it comes, or brought (as worn as it is).
    fn part(&self, supply: &Supply) -> Option<Item> {
        match *supply {
            Supply::Trunk(i) => self.car.setup.cargo.get(usize::from(i)).cloned(),
            Supply::Held(i) => self.held.get(usize::from(i)).cloned(),
            _ => ware_item(self.catalogue, supply),
        }
    }

    /// A part's name for the dialog: a new one's, or one brought with how worn it is.
    fn supply_name(&self, supply: &Supply) -> String {
        match supply {
            Supply::Trunk(_) | Supply::Held(_) => self
                .part(supply)
                .map_or_else(String::new, |item| worn_name(self.catalogue, &item)),
            _ => ware_name(self.catalogue, supply),
        }
    }
}

/// The car's tree, the trunk and what's held (`fitting::item_in`'s).
type Tree<'a> = (&'a Item, &'a [Item], &'a [Item]);

/// What `shop` sells for the slot at `path` in `tree` (what goes on its mount; pistons
/// made for the block they'd go into).
fn wares_at(catalogue: &Catalogue, shop: &Shop, tree: Tree, path: &[u8]) -> Vec<Supply> {
    let Some(slot) = slot_in(catalogue, tree, path) else {
        return Vec::new();
    };
    let block = block_above(catalogue, tree, path);
    let hub = hub_at(catalogue, tree, path);
    // (A disc's slot is on a hub, on a knuckle.)
    let knuckle = (path.len().checked_sub(2))
        .and_then(|n| item_in(tree, &path[..n]))
        .map(|holder| holder.def(catalogue))
        .filter(|def| def.kind == Kind::Knuckle);
    let dampers = damper_slot(catalogue, tree.0, path);
    (wares(catalogue, shop, slot).into_iter())
        // A rim that bolts to the hub in one of its fitments at least.
        .filter(|ware| match (ware_def(catalogue, ware), hub) {
            (Some(def), Some(hub)) if def.kind == Kind::Rim => bolts_on(def, hub),
            // A disc some caliper for that corner takes (many cars' hubs have the same bolts).
            (Some(def), Some(hub)) => match (&def.does, knuckle) {
                (Does::Disc(disc), Some(knuckle)) => {
                    crate::items::disc_for(catalogue, knuckle, hub, disc)
                }
                _ => true,
            },
            // (A coilover spring where some damper has a threaded body for it.)
            (Some(def), None) if def.kind == Kind::Spring => {
                dampers.is_none_or(|dampers| crate::items::spring_for(catalogue, dampers, def))
            }
            _ => true,
        })
        .filter(|ware| match (ware, block) {
            (Supply::Part { def, .. }, Some(block)) => crate::items::made_for_block(
                catalogue,
                &catalogue.defs[usize::from(*def)],
                block.def(catalogue),
            ),
            _ => true,
        })
        .collect()
}

/// The slot for a damper at the corner of `car` that the slot at `path` is at.
fn damper_slot<'a>(
    catalogue: &'a Catalogue,
    car: &Item,
    path: &[u8],
) -> Option<&'a crate::items::SlotDef> {
    let corner = crate::items::corner_of(catalogue, car, path)?;
    let slots = &car.def(catalogue).slots;
    (slots.iter())
        .filter(|slot| slot.kind == Kind::Damper)
        .nth(corner)
}

/// Whether the rim `def` is made in a fitment that bolts to `hub`.
fn bolts_on(def: &crate::items::PartDef, hub: crate::items::Hub) -> bool {
    (def.rims()).any(|(_, rim)| rim.misbolt(hub.bolts, hub.bore).is_none())
}

/// What the slot at `path` in `tree` is called (`items::slot_name`).
fn slot_title(catalogue: &Catalogue, tree: Tree, path: &[u8]) -> String {
    root_of(tree.0, tree.1, tree.2, path)
        .and_then(|(root, rest)| crate::items::slot_name(catalogue, root, rest))
        .unwrap_or_default()
}

/// The long block the slot at `path` in `tree` is in, if it's in one.
fn block_above<'a>(catalogue: &Catalogue, tree: Tree<'a>, path: &[u8]) -> Option<&'a Item> {
    (0..path.len()).rev().find_map(|n| {
        item_in(tree, &path[..n]).filter(|item| item.def(catalogue).kind == Kind::LongBlock)
    })
}

/// Whether a part, or one fitted into it, carries wear (so its condition is worth a row).
fn wears(catalogue: &Catalogue, item: &Item) -> bool {
    (item.all().iter()).any(|part| !part.def(catalogue).wear.is_empty())
}

/// What a fitted part is called in a slot's row, short (a part standing for nothing:
/// "none"; a wheel by its tire's size and rim; an engine by its block).
fn fitted_name(catalogue: &Catalogue, item: Option<&Item>) -> String {
    let Some(item) = item else {
        return "nothing".into();
    };
    let def = item.def(catalogue);
    if def.absent {
        return "none".into();
    }
    match def.does {
        Does::Wheel => {
            let rim = item.fitted(catalogue, Kind::Rim).next();
            let tire = item.fitted(catalogue, Kind::Tire).next();
            let size = tire.and_then(|t| t.tire(catalogue));
            match (rim, size) {
                (Some(rim), Some(size)) => {
                    format!("{} on {}", size.label(), rim.def(catalogue).name)
                }
                _ => "incomplete".into(),
            }
        }
        _ => worn_name(catalogue, item),
    }
}

/// A new part's name, in the size picked.
fn ware_name(catalogue: &Catalogue, ware: &Supply) -> String {
    match ware {
        Supply::Part { def, .. } | Supply::Made { def, .. } => {
            catalogue.defs[usize::from(*def)].name.clone()
        }
        Supply::Assembly(a) => catalogue.assemblies[usize::from(*a)].name.clone(),
        _ => String::new(),
    }
}

/// The slots like the one at `path` at every corner (the car's slots of its kind, if
/// there are four, with what's under them): those on the same axle, and all four (none where
/// the other axle's isn't there, or offers another mount).
fn corners(catalogue: &Catalogue, car: &Item, path: &[u8]) -> Option<(Vec<Path>, Vec<Path>)> {
    let top = usize::from(*path.first()?);
    let slots = &car.def(catalogue).slots;
    let kind = slots.get(top)?.kind;
    let same: Vec<usize> = (slots.iter().enumerate())
        .filter(|(_, slot)| slot.kind == kind)
        .map(|(i, _)| i)
        .collect();
    if same.len() != 4 {
        return None;
    }
    let corner = same.iter().position(|&i| i == top)?;
    let at = |i: usize| {
        let mut p = vec![i as u8];
        p.extend_from_slice(&path[1..]);
        p
    };
    let mount = |path: &[u8]| Some(slot_at(catalogue, car, path)?.mount.clone());
    let alike = |paths: Vec<Path>| -> Vec<Path> {
        let here = mount(path);
        match paths.iter().all(|other| mount(other) == here) {
            true => paths,
            false => Vec::new(),
        }
    };
    let axle = same[corner / 2 * 2..corner / 2 * 2 + 2]
        .iter()
        .map(|&i| at(i))
        .collect();
    Some((alike(axle), alike(same.iter().map(|&i| at(i)).collect())))
}

/// Both front knuckles' slots, if the slot at `path` is one of them (else none).
fn knuckle_pair(catalogue: &Catalogue, car: &Item, path: &[u8]) -> Vec<Path> {
    let steers = path.len() == 1
        && slot_at(catalogue, car, path).is_some_and(|slot| slot.kind == Kind::Knuckle)
        && axle_of(catalogue, car, path) == 0;
    match steers {
        true => corners(catalogue, car, path).map_or_else(Vec::new, |(axle, _)| axle),
        false => Vec::new(),
    }
}

/// Which axle the slot at `path` is on (its corner's), if it's at a corner.
fn axle_of(catalogue: &Catalogue, car: &Item, path: &[u8]) -> usize {
    crate::items::corner_of(catalogue, car, path).map_or(0, |corner| (corner / 2).min(1))
}

/// The window's contents (in the shop's panel).
pub fn window(ui: &mut egui::Ui, fitter: &mut Fitter, mut bench: Bench) {
    if fitter.screens.is_empty() {
        fitter.screens.push(Screen::Slot(Vec::new()));
    }
    if bench.connection.waiting() {
        kit::note(ui, "The workshop is on it…");
    }
    let screen = fitter.screens.last().cloned().expect("a screen");
    if fitter.picks_for.as_ref() != Some(&screen) {
        pick_for(fitter, &bench, &screen);
        fitter.picks_for = Some(screen.clone());
    }
    fitter.at = match &screen {
        Screen::Slot(path)
        | Screen::NewWheel(path)
        | Screen::Rebore(path)
        | Screen::Tubes(path)
            if !path.is_empty() && !loose(path) =>
        {
            Some(path.clone())
        }
        // (Its dialog says where it goes.)
        Screen::Ware(..) => fitter.at.take(),
        _ => None,
    };
    fitter.would.clear();
    fitter.drawn.clear();
    let mut ask = None;
    let mut asks = None;
    let mut go = None;
    match &screen {
        Screen::Slot(path) if path.is_empty() => car_screen(ui, fitter, &bench, &mut ask, &mut go),
        Screen::Slot(path) => slot_screen(ui, &bench, path, &mut ask, &mut asks, &mut go),
        Screen::Parts => parts_screen(ui, fitter, &bench, &mut go),
        Screen::Ware(ware, from) => {
            ware_screen(ui, fitter, &mut bench, ware, from.as_ref(), &mut asks);
        }
        Screen::NewWheel(path) => new_wheel_screen(ui, fitter, &bench, path, &mut ask),
        Screen::MakeWheel => make_wheel_screen(ui, fitter, &bench, &mut ask),
        Screen::Loose(path) => loose_screen(ui, &bench, path, &mut go),
        Screen::Rebore(path) => rebore_screen(ui, fitter, &bench, path, &mut asks),
        Screen::Tubes(path) => tube_screen(ui, fitter, &mut bench, path, &mut asks),
    }
    let works = ask.map(|work| vec![work]).or(asks);
    if let Some(works) = works {
        let done_with = matches!(
            screen,
            Screen::Ware(..) | Screen::NewWheel(_) | Screen::Rebore(_) | Screen::Tubes(_)
        );
        bench.connection.refused = None;
        bench.connection.fit.refused.clear();
        bench.connection.work(works);
        let in_loose = (fitter.screens.iter()).any(|screen| match screen {
            Screen::Slot(path) | Screen::Ware(_, Some(path)) | Screen::Loose(path) => loose(path),
            _ => false,
        });
        if in_loose {
            // Places in the trunk and what's held may change: back to the car.
            fitter.back_to_first();
        } else if done_with || screen == Screen::MakeWheel {
            // Back to the slot (or to the car from making a wheel): places in lists change.
            fitter.pop();
        }
    } else if let Some(screen) = go {
        fitter.push(screen, ui.ctx());
    }
}

/// Where the picks start on `screen`: the size and paint of what's fitted there.
fn pick_for(fitter: &mut Fitter, bench: &Bench, screen: &Screen) {
    let catalogue = bench.catalogue;
    let car = &bench.car.setup.car;
    fitter.paint = car.paint.unwrap_or(0);
    fitter.variant = 0;
    fitter.brought_rim = 0;
    fitter.keep.clear();
    fitter.dest = None;
    match screen {
        Screen::Ware(ware, from) => {
            let places = places(bench, ware, from.as_ref());
            fitter.place = (from.as_ref())
                .and_then(|from| {
                    (places.iter().position(|p| p.slots == [from.clone()]))
                        .or_else(|| places.iter().position(|p| p.slots.contains(from)))
                })
                .unwrap_or(0);
            if let Some(place) = places.get(fitter.place) {
                place_picks(fitter, bench, ware, place);
            }
        }
        Screen::Rebore(path) => {
            let now = bench.at(path).map_or(0, |block| block.variant);
            fitter.bore = (now + 1).min(OVERSIZES.len() - 1);
        }
        Screen::NewWheel(path) => {
            let fitted = bench.at(path);
            let wheel = fitted.and_then(|wheel| wheel_of(catalogue, wheel));
            let wheel = wheel.unwrap_or(bench.car.setup.build.wheels[0]);
            // What's on the wheel now if the shop sells it, else the first it has.
            let first = |kind: Kind| {
                let made = wares_of(catalogue, bench.shop, kind);
                let defs: Vec<usize> = (made.iter())
                    .filter_map(|ware| match ware {
                        Supply::Part { def, .. } => Some(usize::from(*def)),
                        _ => None,
                    })
                    .collect();
                let now = fitted.and_then(|w| w.fitted(catalogue, kind).next());
                now.map(|item| item.def)
                    .filter(|def| defs.contains(def))
                    .or(defs.first().copied())
                    .unwrap_or(0)
            };
            let rim = first(Kind::Rim);
            let made = &catalogue.defs[rim];
            fitter.rim = (rim, made.variant_of(Size::Rim(wheel.rim)).unwrap_or(0));
            fitter.tire = (first(Kind::Tire), wheel.tire);
        }
        Screen::MakeWheel => {
            fitter.tire.0 = match wares_of(catalogue, bench.shop, Kind::Tire).first() {
                Some(Supply::Part { def, .. }) => usize::from(*def),
                _ => 0,
            };
        }
        _ => {}
    }
}

/// The sizes a new part for the slot at `path` can have: for a rim or tire on a wheel,
/// those that go with the tire or rim there; anti-roll bars the chassis' sizes.
fn sizes(bench: &Bench, path: &Path, def: usize) -> Vec<usize> {
    let catalogue = bench.catalogue;
    let car = &bench.car.setup.car;
    let made = &catalogue.defs[def];
    let holder = (path.len() >= 2)
        .then(|| bench.at(&path[..path.len() - 1]))
        .flatten();
    if made.bores {
        // Pistons the size the block they go into is bored to; a new block comes with the
        // stock bore.
        return match bench.block_above(path) {
            Some(block) if made.kind != Kind::LongBlock => vec![block.variant],
            _ => vec![0],
        };
    }
    let wheel = holder;
    let axle = axle_of(catalogue, car, path);
    let room = &crate::items::wheel_room(bench.catalogue, bench.worn, axle);
    match made.does {
        Does::Rim(_) => {
            let tire = wheel.and_then(|w| w.fitted(catalogue, Kind::Tire).next());
            let tire = tire.and_then(|t| t.tire(catalogue));
            let hub = hub_at(catalogue, bench.tree(), path);
            made.rims()
                .filter(|(_, rim)| hub.is_none_or(|hub| rim.misbolt(hub.bolts, hub.bore).is_none()))
                .filter(|(_, rim)| tire.is_none_or(|tire| tire.fits(rim)))
                .map(|(i, _)| i)
                .collect()
        }
        Does::Tire(compound) => {
            let rim = wheel.and_then(|w| w.fitted(catalogue, Kind::Rim).next());
            let rim = rim.and_then(|r| r.rim(catalogue));
            made.tires()
                .filter(|(_, tire)| {
                    rim.is_none_or(|rim| {
                        room.misfit(&Wheel {
                            rim,
                            design: 0,
                            tire: *tire,
                            compound,
                        })
                        .is_none()
                    })
                })
                .map(|(i, _)| i)
                .collect()
        }
        _ => (0..made.variant_count().max(1)).collect(),
    }
}

/// A size's name.
fn size_name(bench: &Bench, def: usize, variant: usize) -> String {
    let catalogue = bench.catalogue;
    if catalogue.defs[def].bores {
        return bore_name(variant);
    }
    match catalogue.defs[def].does {
        Does::Rim(_)
        | Does::Tire(_)
        | Does::Spring { .. }
        | Does::Damper(_)
        | Does::AxleDrive(_) => (catalogue.defs[def].variants.get(variant))
            .map_or_else(String::new, |variant| variant.name.clone()),
        Does::AntiRollBar { rate, run, .. } => {
            match (catalogue.defs[def].variants.get(variant)).map(|made| made.size) {
                Some(Size::Bar(diameter)) => RollBar {
                    diameter,
                    rate,
                    run,
                }
                .label(),
                _ => String::new(),
            }
        }
        _ => String::new(),
    }
}

/// Every slot in `car`'s tree (but those the tree leaves out, `hidden`), with its path and
/// what's in it.
fn all_slots<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
) -> Vec<(Path, &'a crate::items::SlotDef, Option<&'a Item>)> {
    fn walk<'a>(
        catalogue: &'a Catalogue,
        item: &'a Item,
        path: &mut Path,
        out: &mut Vec<(Path, &'a crate::items::SlotDef, Option<&'a Item>)>,
        skip: &dyn Fn(&[u8]) -> bool,
    ) {
        let slots = &item.def(catalogue).slots;
        for (i, (slot, fitted)) in slots.iter().zip(&item.slots).enumerate() {
            path.push(i as u8);
            if !skip(path) {
                out.push((path.clone(), slot, fitted.as_ref()));
                if let Some(fitted) = fitted {
                    walk(catalogue, fitted, path, out, skip);
                }
            }
            path.pop();
        }
    }
    let mut out = Vec::new();
    let skip = |path: &[u8]| hidden(catalogue, car, path);
    walk(catalogue, car, &mut Vec::new(), &mut out, &skip);
    out
}

/// The definition a ware is (an assembly's: what it's put together on).
fn ware_def<'a>(catalogue: &'a Catalogue, ware: &Supply) -> Option<&'a crate::items::PartDef> {
    match *ware {
        Supply::Part { def, .. } | Supply::Made { def, .. } => catalogue.defs.get(usize::from(def)),
        Supply::Assembly(a) => Some(
            catalogue
                .assemblies
                .get(usize::from(a))?
                .item
                .def(catalogue),
        ),
        _ => None,
    }
}

/// The new part `supply` says (one of the shop's), as it comes.
fn ware_item(catalogue: &Catalogue, supply: &Supply) -> Option<Item> {
    match *supply {
        Supply::Made { def, ref shape } => {
            Some(Item::made(catalogue, usize::from(def), (**shape).clone()))
        }
        Supply::Part {
            def,
            variant,
            paint,
        } => {
            let mut part = Item::new(catalogue, usize::from(def), usize::from(paint));
            part.variant = usize::from(variant);
            Some(part)
        }
        Supply::Assembly(a) => Some(catalogue.assemblies.get(usize::from(a))?.item.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::engine::parts::Parts;
    use crate::physics::exhaust::Stage;

    /// The repo's shop `name` (`assets/shops.cfg`).
    fn named(name: &str) -> Shop {
        let shops = crate::shops::listed();
        shops.into_iter().find(|shop| shop.name == name).unwrap()
    }

    /// Prints the parts list's rows for the trim `TRIM` at the car workshop, each with how many
    /// presses down from the list's first row it is (for screenshots): `TRIM=vireo.1-6 cargo test
    /// --profile release-dev rows_of_the_parts_list -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn rows_of_the_parts_list() {
        let catalogue = crate::catalogue::builtin();
        let trim = std::env::var("TRIM").unwrap_or("vireo.1-6".into());
        let car = crate::car::CarSetup::of_trim(&catalogue, &trim)
            .unwrap()
            .car;
        let entries = parts_list(&catalogue, &named("Werkstatt Knockäcker"), &car);
        let mut row = 0;
        for heading in GROUPS {
            for later in [false, true] {
                for entry in (entries.iter())
                    .filter(|e| group(e.kind) == heading && e.needs.is_some() == later)
                {
                    row += 1;
                    let needs = entry.needs.as_ref().map_or("", |(needs, _)| needs);
                    println!(
                        "{row:3} {heading}: {} {needs}",
                        ware_name(&catalogue, &entry.ware)
                    );
                }
            }
        }
    }

    /// Prints the car's tree as the car workshop opens it for the trim `TRIM`, each row that can be
    /// chosen with how many presses down from the window's first row it is (for screenshots), as
    /// `rows_of_the_parts_list` does.
    #[test]
    #[ignore]
    fn rows_of_the_tree() {
        let catalogue = crate::catalogue::builtin();
        let trim = std::env::var("TRIM").unwrap_or("vireo.1-6".into());
        let car = crate::car::CarSetup::of_trim(&catalogue, &trim)
            .unwrap()
            .car;
        let engine = crate::fitting::path_of(&catalogue, &car, Kind::LongBlock).unwrap();
        let open = |path: &[u8]| open_at_first(std::slice::from_ref(&engine), path);
        let hidden = |path: &[u8]| hidden(&catalogue, &car, path);
        let shop = named("Werkstatt Knockäcker").kind;
        for (row, at) in tree_rows(&catalogue, (&car, &Parts::stock()), &open, &hidden)
            .iter()
            .filter(|row| row.branches || fits_into(&shop, row.slot))
            .zip(1..)
        {
            println!("{at:3} {}", row.slot.name);
        }
    }

    /// What lets the exhaust's gas out before its tips is marked where it is, in words.
    #[test]
    fn the_tree_says_where_the_exhaust_is_open() {
        let catalogue = crate::catalogue::with_every_variant();
        let car = &crate::catalogue::trim(&catalogue, "vireo.1-6").car;
        let said = |stage: Stage, part: Option<&str>| {
            let mut car = car.clone();
            let slots = &car.def(&catalogue).slots;
            let at = (slots.iter()).position(|slot| slot.kind == Kind::Piping(stage));
            let def = part.map(|id| crate::items::by_id(&catalogue, id).unwrap());
            car.slots[at.unwrap()] = def.map(|def| Item::new(&catalogue, def, 0));
            let (_, parts) = car.resolve(&catalogue).unwrap();
            let rows = tree_rows(&catalogue, (&car, &parts), &|_| true, &|_| false);
            let marked = rows
                .into_iter()
                .filter_map(|row| Some((row.slot.kind, row.why?.0)));
            marked.collect::<Vec<_>>()
        };
        assert_eq!(said(Stage::Front, Some("vireo.exhaust.b16.front-pipe")), []);
        assert_eq!(
            said(Stage::Catalyst, None),
            [(
                Kind::Piping(Stage::Catalyst),
                "No catalyst: the exhaust is open there, and loud".to_string()
            )]
        );
        let wide = said(Stage::Middle, Some("vireo.exhaust.middle-pipe-big-bore"));
        assert_eq!(wide.len(), 1, "{wide:?}");
        assert_eq!(wide[0].0, Kind::Piping(Stage::Middle));
        assert!(wide[0].1.contains("that takes a reducer"), "{wide:?}");
    }

    /// The parts list for a stock Vireo at a car workshop has its stock parts the shop
    /// sells, each going into the slot it's in, and nothing that goes nowhere.
    #[test]
    fn the_parts_list_has_what_goes_on_the_car() {
        let catalogue = crate::catalogue::builtin();
        let shop = named("Werkstatt Knockäcker");
        let car = crate::car::CarSetup::of_trim(&catalogue, "vireo.1-6")
            .unwrap()
            .car;
        let list = parts_list(&catalogue, &shop, &car);
        let mut stock = 0;
        for (path, slot, item) in all_slots(&catalogue, &car) {
            let Some(item) = item else { continue };
            let def = item.def(&catalogue);
            if def.absent || !fits_into(&shop.kind, slot) || !shop.sells(&def.id) {
                continue;
            }
            stock += 1;
            let entry = (list.iter())
                .find(|e| ware_def(&catalogue, &e.ware).is_some_and(|d| d.id == def.id))
                .unwrap_or_else(|| panic!("{} isn't listed", def.id));
            assert!(entry.fits.contains(&path), "{}: {:?}", def.id, entry.fits);
        }
        assert!(stock > 10, "{stock}");
        for entry in &list {
            let def = ware_def(&catalogue, &entry.ware).unwrap();
            assert!(
                !entry.fits.is_empty() || entry.needs.is_some(),
                "{}",
                def.id
            );
            for path in &entry.fits {
                let slot = slot_at(&catalogue, &car, path).unwrap();
                assert!(slot.takes(def), "{} at {path:?}", def.id);
            }
        }
        // Parts for other cars aren't in it.
        assert!(list.len() < sold(&catalogue, &shop).len());
        assert!(!(list.iter()).any(|e| {
            ware_def(&catalogue, &e.ware).is_some_and(|d| d.id.starts_with("linnet."))
        }));
    }

    /// At the tuning shop south of Gerach (which only sells), the K20 is listed for the
    /// Linnet greyed, needing K-series engine mounts (sold there: choosing it goes to
    /// them), until they're on (bought, and fitted at a car workshop); a transverse gearbox
    /// is never listed (the engine lies along the Linnet).
    #[test]
    fn the_k20_for_the_linnet_needs_its_engine_mounts_first() {
        use crate::fitting::{Bench, Work};
        let catalogue = crate::catalogue::with_every_variant();
        let shop = named("Motorteile am Feldrand");
        let linnet = catalogue.find_chassis("Linnet").unwrap();
        let spec =
            crate::spec::CarSpec::of(&crate::car::CarSetup::factory_in(&catalogue, linnet, 0));
        let k20 = |list: &[Entry]| {
            let at = (catalogue.assemblies.iter()).position(|a| a.id == "engine.k20");
            let k20 = Supply::Assembly(at.unwrap() as u16);
            (list.iter())
                .find(|e| same_ware(&e.ware, &k20))
                .map(|e| (e.fits.len(), e.needs.clone()))
        };
        let transverse = |list: &[Entry]| {
            list.iter().any(|e| {
                matches!(ware_def(&catalogue, &e.ware).map(|d| &d.does),
                    Some(Does::Gearbox(g)) if catalogue.gearboxes[*g].kind
                        == crate::chassis::GearboxKind::Transverse)
            })
        };
        let list = parts_list(&catalogue, &shop, &spec.car);
        let (fits, needs) = k20(&list).expect("the K20 is listed");
        assert_eq!(fits, 0);
        let (why, first) = needs.expect("it needs something first");
        assert_eq!(why, "Needs K-series engine mounts");
        let Some(Supply::Part { def, .. }) = first else {
            panic!("the mounts are sold there");
        };
        assert_eq!(
            catalogue.defs[usize::from(def)].id,
            "linnet.engine-mounts.k-series"
        );
        assert!(!transverse(&list));
        // The mounts on (the N16 comes off with the old ones): the K20 goes in now.
        let mounts = list
            .iter()
            .find(|e| same_ware(&e.ware, first.as_ref().unwrap()));
        let mounts = mounts.expect("the mounts are listed");
        // Bought there (it fits nothing: they're shipped) and fitted at a car workshop.
        let workshop = named("Werkstatt Knockäcker");
        let shops = crate::shops::listed();
        let to = shops.iter().position(|s| s.name == workshop.name).unwrap() as u16;
        let mut bench = Bench::new(&catalogue, &shop, &spec, &[]);
        let buy = Work::Buy {
            supply: first.unwrap(),
            to: crate::fitting::Dest::Ship(to),
        };
        bench.work(&buy).unwrap();
        let shipped: Vec<Item> = bench
            .finish()
            .unwrap()
            .shipped
            .into_iter()
            .map(|(_, p)| p)
            .collect();
        let mut bench = Bench::new(&catalogue, &workshop, &spec, &shipped);
        let work = Work::Fit {
            slots: vec![mounts.fits[0].clone()],
            supply: Supply::Held(0),
            keep: Vec::new(),
        };
        bench.work(&work).unwrap();
        let done = bench.finish().unwrap();
        let list = parts_list(&catalogue, &shop, &done.spec.car);
        assert_eq!(k20(&list), Some((1, None)));
        assert!(!transverse(&list));
    }

    #[test]
    fn turbos_brought_are_taken_from_the_end_of_their_lists_first() {
        let mounts = [vec![3, 2, 0], vec![3, 2, 1]];
        let works = fit_brought(&mounts, &[(IN_TRUNK, 1), (HELD, 0), (IN_TRUNK, 4)]);
        let supplies: Vec<Supply> = (works.into_iter())
            .map(|work| match work {
                Work::Fit { supply, .. } => supply,
                _ => panic!("not a fit"),
            })
            .collect();
        // Two mounts, two turbos: what's held first (a list of its own), then the trunk's
        // later one, so the places of the others don't move.
        assert_eq!(supplies, [Supply::Held(0), Supply::Trunk(4)]);
    }

    /// A coilover goes on with a spring for it in one go, and the car's own damper with its own
    /// spring again: of those there are, one the car stands about as high on; none where the
    /// springs there do.
    #[test]
    fn dampers_go_on_with_springs_for_them() {
        use crate::car::CarSetup;
        use crate::fitting::{Bench, Work};
        let catalogue = crate::catalogue::builtin();
        let shop = crate::swaps::shop_of_everything(ShopKind::named("car"));
        let mut setup = CarSetup::of_trim(&catalogue, "harlow.5-0").unwrap();
        let height = setup.front.stands;
        let new = |id: &str, variant: usize| {
            let def = crate::items::by_id(&catalogue, id).unwrap();
            let supply = Supply::Part {
                def: def as u16,
                variant: variant as u16,
                paint: 0,
            };
            let mut item = Item::new(&catalogue, def, 0);
            item.variant = variant;
            (supply, item)
        };
        let coils = crate::items::by_id(&catalogue, "coilover-spring.linear").unwrap();
        let offered = |_: u8, one: bool| {
            assert!(!one);
            let sizes = 0..catalogue.defs[coils].variant_count();
            let own = ["harlow.spring.front", "harlow.spring.front-sport"];
            (sizes.map(|size| new("coilover-spring.linear", size)))
                .chain(own.map(|id| new(id, 0)))
                .collect()
        };
        for (damper, spring) in [
            ("harlow.damper.front-coilover", "coilover-spring.linear"),
            ("harlow.damper.front-sport", "harlow.spring.front"),
        ] {
            let slots = &setup.car.def(&catalogue).slots;
            let front: Vec<Path> = (0..slots.len() as u8)
                .filter(|&at| slots[usize::from(at)].kind == Kind::Damper)
                .take(2)
                .map(|at| vec![at])
                .collect();
            let (supply, damper) = new(damper, 0);
            let (springs, _) = spring_set(&setup, &front, &damper, &offered).expect("springs");
            let mut works = vec![Work::Fit {
                slots: front.clone(),
                supply,
                keep: Vec::new(),
            }];
            works.extend(springs);
            let spec = crate::spec::CarSpec::of(&setup);
            let mut bench = Bench::new(&catalogue, &shop, &spec, &[]);
            for work in &works {
                bench.work(work).unwrap();
            }
            let done = bench.finish().unwrap();
            setup = CarSetup::looked_at(&catalogue, &done.spec.car, &[]).unwrap();
            let on = setup.car.find(&catalogue, Kind::Spring).unwrap();
            assert!(on.def(&catalogue).id.starts_with(spring));
            let off = setup.front.stands - height;
            assert!(off.abs() < 0.02, "{spring}: {off}");
            // The springs there now do.
            assert_eq!(spring_set(&setup, &front, &damper, &offered), None);
        }
    }

    /// The tree at first shows the car's slots and, opened, the parts the engine hangs on
    /// so the engine's row is in view (closed); a stock car has nothing marked, and one
    /// without its engine has the engine's slot marked.
    #[test]
    fn the_tree_shows_the_engine_and_marks_what_is_missing() {
        let catalogue = crate::catalogue::builtin();
        let car = crate::car::CarSetup::of_trim(&catalogue, "vireo.1-6")
            .unwrap()
            .car;
        let engine = crate::fitting::path_of(&catalogue, &car, Kind::LongBlock).unwrap();
        let open = |path: &[u8]| open_at_first(std::slice::from_ref(&engine), path);
        let rows = tree_rows(&catalogue, (&car, &Parts::stock()), &open, &|_| false);
        let at = rows
            .iter()
            .position(|row| row.path == engine)
            .expect("the engine's row");
        assert_eq!(rows[at].depth, engine.len() - 1);
        assert!(rows[at].branches);
        // Closed: nothing of the engine's own is listed.
        assert!(!rows.iter().any(|row| row.path.len() > engine.len()));
        assert!(
            rows.iter()
                .all(|row| row.why.is_none() && !row.marked_below)
        );
        let mut bare = car.clone();
        let (&last, holder) = engine.split_last().unwrap();
        crate::fitting::item_mut(&mut bare, holder).unwrap().slots[usize::from(last)] = None;
        let rows = tree_rows(&catalogue, (&bare, &Parts::stock()), &open, &|_| false);
        let row = rows.iter().find(|row| row.path == engine).unwrap();
        assert!(row.item.is_none());
        assert!(
            row.why
                .as_ref()
                .is_some_and(|(why, _)| why.contains("No engine"))
        );
    }

    /// The springs offered with a damper are looked for again when what's in the trunk or held
    /// changed: a spring brought is told by its place there.
    #[test]
    fn springs_offered_with_a_damper_follow_the_trunk() {
        let catalogue = crate::catalogue::builtin();
        let setup = crate::car::CarSetup::of_trim(&catalogue, "harlow.5-0").unwrap();
        let def = crate::items::by_id(&catalogue, "harlow.spring.front").unwrap();
        let spring = Item::new(&catalogue, def, 0);
        let mut fitter = Fitter::default();
        let mut found = |trunk: &[Item], held: &[Item]| {
            let mut looked = false;
            fitter.springs_with(&[], (&setup.car, trunk, held), || {
                looked = true;
                None
            });
            looked
        };
        let one = std::slice::from_ref(&spring);
        assert!(found(one, &[]));
        assert!(!found(one, &[]), "looked for again though nothing changed");
        assert!(found(&[], &[]), "the spring unloaded");
        assert!(found(&[], one), "the spring held here");
    }

    #[test]
    fn several_parts_coming_off_are_counted_by_where_they_go() {
        use super::dialog::where_to;
        assert_eq!(where_to([1, 0, 0]), "It goes into the trunk.");
        assert_eq!(where_to([4, 0, 0]), "They go into the trunk.");
        let split = where_to([2, 1, 0]);
        assert_eq!(split, "Of them: 2 in the trunk, 1 held here for you.");
    }
}
