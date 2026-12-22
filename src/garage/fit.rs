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

use bevy_egui::egui;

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
use crate::shops::{Shop, ShopKind};
use crate::trade::worn_name;
use crate::wheels::{TireSize, Wheel};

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
            open: std::collections::HashMap::new(),
        }
    }
}

impl Fitter {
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
    pub catalogue: &'a Catalogue,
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
        self.shop.kind == ShopKind::Tuning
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
        Supply::Part { def, .. } => catalogue.defs[usize::from(*def)].name.clone(),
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
pub fn window(ui: &mut egui::Ui, fitter: &mut Fitter, bench: Bench) {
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
    let mut ask = None;
    let mut asks = None;
    let mut go = None;
    match &screen {
        Screen::Slot(path) if path.is_empty() => car_screen(ui, fitter, &bench, &mut ask, &mut go),
        Screen::Slot(path) => slot_screen(ui, &bench, path, &mut ask, &mut asks, &mut go),
        Screen::Parts => parts_screen(ui, fitter, &bench, &mut go),
        Screen::Ware(ware, from) => ware_screen(ui, fitter, &bench, ware, from.as_ref(), &mut asks),
        Screen::NewWheel(path) => new_wheel_screen(ui, fitter, &bench, path, &mut ask),
        Screen::MakeWheel => make_wheel_screen(ui, fitter, &bench, &mut ask),
        Screen::Loose(path) => loose_screen(ui, &bench, path, &mut go),
        Screen::Rebore(path) => rebore_screen(ui, fitter, &bench, path, &mut asks),
    }
    let works = ask.map(|work| vec![work]).or(asks);
    if let Some(works) = works {
        let done_with = matches!(
            screen,
            Screen::Ware(..) | Screen::NewWheel(_) | Screen::Rebore(_)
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

/// The id of the tree's row for the slot at `path` (kept as rows open and close above it).
fn row_id(path: &[u8]) -> egui::Id {
    egui::Id::new(("fitting tree", path)).with("on")
}

/// Whether the part at `path` is open in the tree before the player opens or closes it:
/// the car itself, and the parts the slots at `shown` hang on (the engine's, what's
/// marked: so their rows are in view).
fn open_at_first(shown: &[Path], path: &[u8]) -> bool {
    path.is_empty() || (shown.iter()).any(|to| to.len() > path.len() && to.starts_with(path))
}

/// The path of `target` (an item in `item`'s tree, by address), if it's there.
fn path_to(item: &Item, target: &Item, path: &mut Path) -> bool {
    if std::ptr::eq(item, target) {
        return true;
    }
    for (i, fitted) in item.slots.iter().enumerate() {
        if let Some(fitted) = fitted {
            path.push(i as u8);
            if path_to(fitted, target, path) {
                return true;
            }
            path.pop();
        }
    }
    false
}

/// What the car lacks to run and drive, and where: what the tree marks.
struct Lacks<'a> {
    /// The engine, if there's one (marks what it needs inside it).
    block: Option<&'a Item>,
    /// The gearbox that doesn't bolt to the engine, the clutch and the shafts that don't go on it,
    /// and why.
    misbolts: Vec<(&'a Item, String)>,
    /// Whether the engine turns any wheels.
    driven: bool,
}

impl<'a> Lacks<'a> {
    fn of(catalogue: &'a Catalogue, car: &'a Item) -> Self {
        let holder = crate::items::powertrain(catalogue, car);
        let gearbox = drivetrain_misfit(catalogue, car).map(|why| (Kind::Gearbox, why));
        let clutch = crate::items::clutch_misfit(catalogue, car).map(|why| (Kind::Clutch, why));
        let shafts = crate::items::shafts(catalogue, car).into_iter();
        let shafts = shafts.zip(crate::items::shaft_misfits(catalogue, car));
        let misbolts = (gearbox.or(clutch).into_iter())
            .filter_map(|(kind, why)| Some((holder.find(catalogue, kind)?, why)))
            .chain(shafts.filter_map(|(shaft, why)| shaft.zip(why)))
            .collect();
        Self {
            block: car.find(catalogue, Kind::LongBlock),
            misbolts,
            driven: crate::items::driveline(catalogue, car).driven,
        }
    }

    /// Why the slot `slot` (holding `item`) matters to the car running or driving, if it
    /// does: something it lacks there, a gearbox that doesn't bolt. `inside` is what it's
    /// in: the engine, a wheel.
    fn at(
        &self,
        slot: &crate::items::SlotDef,
        item: Option<&Item>,
        (in_engine, in_wheel, top): (bool, bool, bool),
    ) -> Option<(String, kit::Tone)> {
        use kit::Tone::{Alarm, Caution};
        if let Some(item) = item {
            let odd = |(part, _): &&(&Item, String)| std::ptr::eq(item, *part);
            let (_, why) = self.misbolts.iter().find(odd)?;
            let undriven = match self.driven {
                true => "",
                false => ". Nothing drives the wheels",
            };
            return Some((format!("{why}{undriven}"), Alarm));
        }
        let kind = slot.kind;
        let says = |why: &str, tone| Some((why.to_string(), tone));
        match kind {
            Kind::LongBlock | Kind::EngineMounts if self.block.is_none() => {
                says("No engine: nothing drives the wheels", Alarm)
            }
            Kind::Wheel => says("The car rests on its body here", Alarm),
            Kind::Hub => says("There's nothing to bolt a wheel to here", Alarm),
            Kind::Knuckle if top => says("The wheel here hangs on nothing", Alarm),
            Kind::Rim if in_wheel => says("The wheel touches nothing without it", Alarm),
            Kind::Tire if in_wheel => {
                says("It rolls on the bare rim, with hardly any grip", Caution)
            }
            Kind::Gearbox
            | Kind::Clutch
            | Kind::AxleDrive
            | Kind::Differential
            | Kind::DriveShafts
            | Kind::PropShaft
                if slot.required && !self.driven && self.block.is_some() =>
            {
                says("Nothing drives the wheels without it", Alarm)
            }
            Kind::Gearbox | Kind::Clutch => None,
            _ if slot.required && in_engine => says("The engine can't run without it", Alarm),
            Kind::EnginePart(_) | Kind::Ecu if slot.required && top && self.block.is_some() => {
                says("The engine can't run without it", Alarm)
            }
            _ => None,
        }
    }
}

/// A row of the tree: a slot and what's in it.
struct TreeRow<'a> {
    path: Path,
    depth: usize,
    slot: &'a crate::items::SlotDef,
    item: Option<&'a Item>,
    /// Whether there are slots below it (it opens and closes).
    branches: bool,
    why: Option<(String, kit::Tone)>,
    /// Whether something below it is marked (said on it while it's closed).
    marked_below: bool,
}

/// The car's tree as it is, every slot a row (those of parts opened), with what's in it and
/// why it matters where it lacks something.
fn tree_rows<'a>(
    catalogue: &'a Catalogue,
    car: &'a Item,
    open: &dyn Fn(&[u8]) -> bool,
    hidden: &dyn Fn(&[u8]) -> bool,
) -> Vec<TreeRow<'a>> {
    let lacks = Lacks::of(catalogue, car);
    struct Walk<'w, 'a> {
        catalogue: &'a Catalogue,
        lacks: &'w Lacks<'a>,
        open: &'w dyn Fn(&[u8]) -> bool,
        hidden: &'w dyn Fn(&[u8]) -> bool,
        out: Vec<TreeRow<'a>>,
    }
    /// Walks `item`'s slots, adding the rows shown; returns whether anything below is
    /// marked.
    fn walk<'a>(
        w: &mut Walk<'_, 'a>,
        item: &'a Item,
        path: &mut Path,
        (in_engine, in_wheel): (bool, bool),
        shown: bool,
    ) -> bool {
        let def = item.def(w.catalogue);
        let mut any = false;
        for (i, (slot, fitted)) in def.slots.iter().zip(&item.slots).enumerate() {
            path.push(i as u8);
            if (w.hidden)(path) {
                path.pop();
                continue;
            }
            let fitted = fitted.as_ref();
            let why = w
                .lacks
                .at(slot, fitted, (in_engine, in_wheel, path.len() == 1));
            any |= why
                .as_ref()
                .is_some_and(|(_, tone)| *tone != kit::Tone::Quiet);
            let branches = fitted.is_some_and(|f| !f.def(w.catalogue).slots.is_empty());
            let at = w.out.len();
            if shown {
                w.out.push(TreeRow {
                    path: path.clone(),
                    depth: path.len() - 1,
                    slot,
                    item: fitted,
                    branches,
                    why,
                    marked_below: false,
                });
            }
            if let Some(fitted) = fitted {
                // What the engine needs to run is in its tree, but for the gearbox's and
                // the clutch's (as `items::engine_lacks` reads it).
                let drive = matches!(slot.kind, Kind::Gearbox | Kind::Clutch);
                let engine =
                    in_engine && !drive || w.lacks.block.is_some_and(|b| std::ptr::eq(b, fitted));
                let wheel = in_wheel || fitted.def(w.catalogue).kind == Kind::Wheel;
                let open = shown && (w.open)(path);
                let below = walk(w, fitted, path, (engine, wheel), open);
                any |= below;
                if shown {
                    w.out[at].marked_below = below;
                }
            }
            path.pop();
        }
        any
    }
    let mut w = Walk {
        catalogue,
        lacks: &lacks,
        open,
        hidden,
        out: Vec::new(),
    };
    walk(&mut w, car, &mut Vec::new(), (false, false), true);
    w.out
}

/// Whether the tree leaves out the car's slot at `path`: with an engine subframe there's
/// no rear bench (its place is the bay's); with the engine in it, the car's empty front
/// drive shafts go.
fn hidden(catalogue: &Catalogue, car: &Item, path: &[u8]) -> bool {
    let slots = &car.def(catalogue).slots;
    match *path {
        [i] => {
            let i = usize::from(i);
            let kind = slots[i].kind;
            let subframe = || crate::items::engine_subframe(catalogue, car).is_some();
            let rear = || crate::items::rear_engine(catalogue, car).is_some();
            kind == Kind::Seat(crate::items::Seat::RearBench) && subframe()
                || kind == Kind::DriveShafts && car.slots[i].is_none() && rear()
        }
        _ => false,
    }
}

/// The tree on the car's screen: every slot of the car as it is, those the shop works on
/// going on to their screens (`Screen::Slot`), the others greyed; right opens a part, left
/// closes it (or goes to the part it's on), choose on a greyed one opens or closes it.
fn tree_screen(ui: &mut egui::Ui, fitter: &mut Fitter, bench: &Bench, go: &mut Option<Screen>) {
    let catalogue = bench.catalogue;
    let car = bench.worn;
    // With an engine subframe there's no rear bench (its place is the bay's); with the
    // engine in it, the car's empty front drive shafts go.
    let hidden = |path: &[u8]| hidden(catalogue, car, path);
    let engine = car.find(catalogue, Kind::LongBlock).and_then(|block| {
        let mut path = Vec::new();
        path_to(car, block, &mut path).then_some(path)
    });
    // The way to the engine and to what's marked open at first.
    let marked = tree_rows(catalogue, car, &|_| true, &hidden);
    let shown: Vec<Path> = (marked.into_iter())
        .filter(|row| (row.why.as_ref()).is_some_and(|(_, tone)| *tone != kit::Tone::Quiet))
        .map(|row| row.path)
        .chain(engine.clone())
        // (A tire shop's work is the wheels, deep in the corners.)
        .chain(
            (worked_on(catalogue, bench.shop.kind, car, &[]).into_iter())
                .filter(|(_, slot, _)| slot.kind == Kind::Wheel)
                .map(|(path, ..)| path),
        )
        .collect();
    let opened = fitter.open.clone();
    let open =
        |path: &[u8]| (opened.get(path).copied()).unwrap_or_else(|| open_at_first(&shown, path));
    kit::section(ui, &name(catalogue, car));
    if engine.is_none() {
        kit::warning(ui, "There's no engine.");
    } else {
        if let Some(why) = crate::items::engine_lacks(catalogue, car) {
            kit::warning(ui, &format!("{why}: it can't run."));
        }
        if let Some(why) = crate::items::driveline(catalogue, car).problem {
            kit::warning(ui, &why);
        }
    }
    let rows = tree_rows(catalogue, car, &open, &hidden);
    kit::scoped(ui, "tree", |ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        tree_list(ui, fitter, bench, rows, &open, go);
    });
}

/// The tree's rows, and what pressing them does.
fn tree_list(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    rows: Vec<TreeRow>,
    open: &dyn Fn(&[u8]) -> bool,
    go: &mut Option<Screen>,
) {
    let catalogue = bench.catalogue;
    let shop = bench.shop.kind;
    for row in rows {
        let live = fits_into(shop, row.slot);
        let mut value = match row.item {
            None => "empty".to_string(),
            item => fitted_name(catalogue, item),
        };
        if live && row.item.is_none() && !bench.wares_for(&row.path).is_empty() {
            value = "empty (sold here)".into();
        }
        let is_open = row.branches.then(|| open(&row.path));
        let welded = row.slot.welded() && row.item.is_some() && shop != ShopKind::Chassis;
        let why = match (&row.why, is_open) {
            (Some((why, tone)), _) => Some((why.as_str(), *tone)),
            (None, Some(false)) if row.marked_below => {
                Some(("Something in it is missing", kit::Tone::Caution))
            }
            _ if welded => Some(("Welded in for good", kit::Tone::Quiet)),
            _ => None,
        };
        let pressed = kit::branch(
            ui,
            row_id(&row.path),
            kit::Branch {
                depth: row.depth,
                label: &row.slot.name,
                value: &value,
                open: is_open,
                live,
                why,
            },
        );
        let toggle = |fitter: &mut Fitter, to: bool| {
            fitter.open.insert(row.path.clone(), to);
        };
        match (pressed.side, is_open) {
            (1, Some(false)) => {
                toggle(fitter, true);
                // What opens below it comes into view.
                pressed.response.scroll_to_me(Some(egui::Align::Center));
            }
            (-1, Some(true)) => toggle(fitter, false),
            (-1, _) if row.depth > 0 => {
                let parent = row_id(&row.path[..row.path.len() - 1]);
                ui.memory_mut(|m| m.request_focus(parent));
            }
            _ => {}
        }
        if pressed.response.clicked() {
            match is_open {
                Some(now) if pressed.arrow || !live => toggle(fitter, !now),
                _ if live => *go = Some(Screen::Slot(row.path.clone())),
                _ => {}
            }
        }
    }
}

/// The car's tree; for an engine shop, engines brought; for a tire shop, loose wheels too.
fn car_screen(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    ask: &mut Option<Work>,
    go: &mut Option<Screen>,
) {
    let catalogue = bench.catalogue;
    // Buying starts at the parts list; the tree is the car as it is.
    if kit::submenu(ui, "Parts sold here").clicked() {
        *go = Some(Screen::Parts);
    }
    tree_screen(ui, fitter, bench, go);
    // Parts brought with slots this shop works on (an engine or long block at an engine
    // shop).
    let works_on = |item: &Item| !worked_on(catalogue, bench.shop.kind, item, &[]).is_empty();
    let trunk = (bench.car.setup.cargo.iter().enumerate()).map(|(i, item)| (IN_TRUNK, i, item));
    let held = (bench.held.iter().enumerate()).map(|(i, item)| (HELD, i, item));
    let brought: Vec<_> = trunk
        .chain(held)
        .filter(|(_, _, item)| works_on(item) && bench.shop.kind == ShopKind::Engine)
        .collect();
    if bench.shop.kind == ShopKind::Engine {
        kit::section(ui, "Brought");
        if brought.is_empty() {
            kit::note(ui, "No engine or long block in the trunk or kept here.");
        }
        for (list, i, item) in brought {
            let place = if list == IN_TRUNK {
                "In the trunk"
            } else {
                "Kept here"
            };
            if kit::submenu_with(ui, place, &worn_name(catalogue, item)).clicked() {
                *go = Some(Screen::Loose(vec![list, i as u8]));
            }
        }
    }
    if bench.shop.kind == ShopKind::Tire {
        kit::section(ui, "Loose wheels");
        let trunk = &bench.car.setup.cargo;
        let mut any = false;
        for (i, item) in trunk.iter().enumerate() {
            if item.def(catalogue).kind == Kind::Wheel {
                any = true;
                let label = format!("Take apart: {}", name(catalogue, item));
                if kit::button(ui, &label).clicked() {
                    *ask = Some(Work::Split { item: i as u16 });
                }
            }
        }
        if !any {
            kit::note(ui, "None in the trunk.");
        }
        if kit::submenu(ui, "Make a wheel of a rim brought").clicked() {
            *go = Some(Screen::MakeWheel);
        }
    }
    kit::note(
        ui,
        match bench.shop.kind {
            ShopKind::Tire => {
                "Tires go onto rims and off them only here. What comes off goes into the \
                 trunk while there's room, else the shop holds it."
            }
            ShopKind::Chassis => {
                "Welding is for good: a part welded into the shell never comes out again, and \
                 takes the car's paint."
            }
            ShopKind::Tuning => {
                "Tuning shops only sell: a part bought goes into the trunk, is held here, or \
                 is shipped to a shop that keeps parts, and a car workshop fits it. The car \
                 is here to look at."
            }
            ShopKind::Engine => {
                "Only long blocks: what's inside them, rebores, and engines swapped. What \
                 comes off goes into the trunk while there's room, else the shop keeps it \
                 (two engines for you at most). A changed engine runs as \
                 it was until its maps are worked out."
            }
            _ => {
                "What comes off goes into the trunk while there's room, else the shop holds it \
                 for you. Long blocks are the engine shop's work, rims and tires a tire \
                 shop's."
            }
        },
    );
}

/// A slot: what's fitted (and what's on it the shop works on), taking it off, new parts and
/// parts brought.
fn slot_screen(
    ui: &mut egui::Ui,
    bench: &Bench,
    path: &Path,
    ask: &mut Option<Work>,
    asks: &mut Option<Vec<Work>>,
    go: &mut Option<Screen>,
) {
    let catalogue = bench.catalogue;
    let holder_path = &path[..path.len() - 1];
    let (Some((kind, _)), Some(holder)) = (bench.kinds(path), bench.at(holder_path)) else {
        kit::note(ui, "That's gone.");
        return;
    };
    let slot = &holder.def(catalogue).slots[usize::from(path[path.len() - 1])];
    let fitted = bench.at(path);
    // A turbo's mount: every mount of the manifold takes one alike.
    let mounts = mounts(catalogue, bench.tree(), path);
    kit::section(ui, &slot_title(catalogue, bench.tree(), path));
    kit::info(ui, "Fitted", &fitted_name(catalogue, fitted));
    if kind == Kind::Turbo
        && let Some(litres) = behind_mount(bench, holder_path)
    {
        kit::info(ui, "A turbo here is sized for", &litres);
    }
    if let Some(item) = fitted.filter(|item| !item.def(catalogue).absent) {
        for (what, value) in crate::owned::facts(catalogue, item) {
            kit::info(ui, what, &value);
        }
        kit::info(
            ui,
            "Mass",
            &format!("{:.1} kg", crate::cargo::mass(catalogue, item)),
        );
        if wears(catalogue, item) {
            kit::info(ui, "Condition", &crate::trade::condition(catalogue, item));
        }
        if matches!(kind, Kind::Caliper | Kind::Disc | Kind::Pads) && !loose(path) {
            brake_holds(ui, bench, path);
        }
        if matches!(kind, Kind::Spring | Kind::Damper)
            && !loose(path)
            && let Some(corner) = crate::items::corner_of(catalogue, bench.worn, path)
        {
            let height = crate::garage::ride_height(&bench.car.setup, corner / 2);
            kit::info(ui, STANDS[corner / 2], &height);
        }
        if let Does::FrontSubframe { linkage, wider } | Does::RearSubframe { linkage, wider, .. } =
            item.def(catalogue).does
        {
            track_readout(ui, wider);
            let axle = usize::from(kind == Kind::RearSubframe);
            linkage_readout(
                ui,
                linkage,
                bench.car.setup.build.wheels[axle].tire.radius(),
            );
        }
        if kind == Kind::Manifold {
            manifold_readouts(ui, catalogue, item.def(catalogue));
            let all = mounts_of(catalogue, item, path);
            if !all.is_empty() {
                let on = turbos_on(catalogue, item).unwrap_or_else(|| "none".into());
                kit::info(ui, "Turbos", &on);
            }
        }
        let nothing = catalogue.defs.iter().any(|d| d.absent && d.kind == kind);
        let turbos = mounts_of(catalogue, item, path);
        if kind == Kind::Manifold && item.fitted(catalogue, Kind::Turbo).next().is_some() {
            // The turbos come off all together.
            if kit::button(ui, "Take the turbos off").clicked() {
                let on: Vec<Path> = turbos
                    .into_iter()
                    .filter(|p| bench.at(p).is_some())
                    .collect();
                *asks = Some(removes(&on));
            }
        }
        if mounts.len() > 1 {
            if kit::button(ui, "Take it off every mount").clicked() {
                *asks = Some(removes(&mounts));
            }
        } else if !slot.welded() && (loose(path) || nothing || still_a_car(bench, path)) {
            if kit::button(ui, "Take it off").clicked() {
                *ask = Some(Work::Remove { slot: path.clone() });
            }
            if !item.def(catalogue).absent {
                kit::note(ui, &coming_off(bench, item));
            }
        }
        if mounts.len() <= 1
            && !slot.welded()
            && let Some((supply, keep)) = replacement(bench, path, item)
        {
            if kit::button_with(ui, "Replace with new", &ware_name(catalogue, &supply)).clicked() {
                *ask = Some(Work::Fit {
                    slots: vec![path.clone()],
                    supply,
                    keep,
                });
            }
            kit::note(
                ui,
                "The same part, new. What's on it that this shop works on moves over onto \
                 the new one; the old one goes into the trunk or is held here.",
            );
        }
        rebore_row(ui, bench, path, item, go);
        // What's on it that this shop works on (an engine's bolt-ons, a wheel's rim and
        // tire).
        let on_it = worked_on(catalogue, bench.shop.kind, item, path);
        if !on_it.is_empty() {
            kit::section(ui, "On it");
        }
        for (deeper, sub, on) in on_it {
            let on = fitted_name(catalogue, on);
            if kit::submenu_with(ui, &sub.name, &on).clicked() {
                *go = Some(Screen::Slot(deeper));
            }
        }
    }
    if mounts.len() > 1 {
        kit::note(
            ui,
            &format!(
                "A turbo goes on every mount at once ({}), the same on each.",
                mounts.len()
            ),
        );
    }
    if slot.welded() && fitted.is_some() {
        kit::note(ui, "Welded in for good.");
        return;
    }
    kit::section(ui, &format!("New from {}", bench.shop.name));
    let made = bench.wares_for(path);
    if kind == Kind::Wheel && bench.shop.kind == ShopKind::Tire {
        if kit::submenu(ui, "A new wheel: rim and tire").clicked() {
            *go = Some(Screen::NewWheel(path.clone()));
        }
    } else if made.is_empty() {
        kit::note(ui, "Nothing for this here.");
    }
    for ware in &made {
        if kit::submenu(ui, &ware_name(catalogue, ware)).clicked() {
            *go = Some(Screen::Ware(ware.clone(), Some(path.clone())));
        }
    }
    kit::section(ui, "Brought");
    let fits = |item: &Item| goes_into(catalogue, holder.def(catalogue), slot, item);
    let trunk = &bench.car.setup.cargo;
    if mounts.len() > 1 {
        // Turbos brought go on every mount at once: as many alike as there are mounts.
        let brought: Vec<(u8, usize, &Item)> = (trunk.iter().enumerate())
            .map(|(i, item)| (IN_TRUNK, i, item))
            .chain((bench.held.iter().enumerate()).map(|(i, item)| (HELD, i, item)))
            .filter(|(_, _, item)| fits(item))
            .collect();
        let mut defs: Vec<usize> = brought.iter().map(|(_, _, item)| item.def).collect();
        defs.sort_unstable();
        defs.dedup();
        for def in defs {
            let alike: Vec<(u8, usize)> = (brought.iter())
                .filter(|(_, _, item)| item.def == def)
                .map(|&(list, i, _)| (list, i))
                .collect();
            let name = &catalogue.defs[def].name;
            if alike.len() >= mounts.len() {
                let label = format!("Fit {} brought", mounts.len());
                if kit::button_with(ui, &label, name).clicked() {
                    *asks = Some(fit_brought(&mounts, &alike));
                }
            } else {
                kit::note(
                    ui,
                    &format!(
                        "{} {name} brought: {} needed alike.",
                        alike.len(),
                        mounts.len()
                    ),
                );
            }
        }
        if brought.is_empty() {
            kit::note(ui, "Nothing for this in the trunk or held here.");
        }
        return;
    }
    let mut any = false;
    let trunk =
        (trunk.iter().enumerate()).map(|(i, item)| ("In the trunk", Supply::Trunk(i as u16), item));
    let held = (bench.held.iter().enumerate())
        .map(|(i, item)| ("Held here", Supply::Held(i as u16), item));
    for (place, supply, item) in trunk.chain(held).filter(|(_, _, item)| fits(item)) {
        any = true;
        let label = worn_name(catalogue, item);
        // Into a loose part (an engine brought, at the engine shop) at once, what's on the
        // old one moving over; into the car through the fitting dialog.
        if loose(path) {
            let place = if place == "In the trunk" {
                "Fit it, from the trunk"
            } else {
                "Fit it, held here"
            };
            if kit::button_with(ui, place, &label).clicked() {
                *ask = Some(Work::Fit {
                    slots: vec![path.clone()],
                    supply,
                    keep: Vec::new(),
                });
            }
        } else if kit::submenu_with(ui, &label, place).clicked() {
            *go = Some(Screen::Ware(supply, Some(path.clone())));
        }
    }
    if !any {
        kit::note(ui, "Nothing for this in the trunk or held here.");
    }
}

/// What taking `item` off says: what comes off with it, and where it goes (into the
/// trunk while there's room, else held here, else thrown away; as `fitting::Bench` puts
/// it).
fn coming_off(bench: &Bench, item: &Item) -> String {
    let catalogue = bench.catalogue;
    // What's on it first, then what's on those, and so on.
    let mut level: Vec<&Item> = vec![item];
    let mut on = Vec::new();
    while !level.is_empty() {
        level = (level.iter())
            .flat_map(|part| part.slots.iter().flatten())
            .collect();
        on.extend((level.iter()).filter(|part| !part.def(catalogue).absent));
    }
    let on: Vec<String> = on.into_iter().map(|part| name(catalogue, part)).collect();
    let with = match on.as_slice() {
        [] => String::new(),
        [one] => format!(" With it: {one}."),
        [a, b] => format!(" With it: {a} and {b}."),
        [a, b, rest @ ..] => format!(
            " With it: {a}, {b} and {} more part{}.",
            rest.len(),
            if rest.len() > 1 { "s" } else { "" }
        ),
    };
    let car = &bench.car.setup;
    let goes = if crate::cargo::fits(catalogue, &car.car, &car.cargo, item) {
        "It goes into the trunk."
    } else if bench.held.len() < crate::owned::SHOP_HOLD {
        "It doesn't fit in the trunk: it's held here for you."
    } else {
        "There's no room for it in the trunk or here: it's thrown away."
    };
    format!("{}{with}", goes)
}

/// The same part as `item` (at `path`) new, if the shop sells it (a part of the same
/// definition, in the same size and paint where it can be; a whole engine of the same
/// block), and the places where the old one's stays (`fitting::choices`' defaults).
fn replacement(bench: &Bench, path: &Path, item: &Item) -> Option<(Supply, Vec<u8>)> {
    let catalogue = bench.catalogue;
    if item.def(catalogue).absent || item.def(catalogue).does == Does::Wheel {
        return None;
    }
    let supply = (bench.wares_for(path).into_iter()).find_map(|ware| match ware {
        Supply::Part { def, .. } if usize::from(def) == item.def => {
            let sizes = sizes(bench, path, item.def);
            let variant = match sizes.contains(&item.variant) {
                true => item.variant,
                false => *sizes.first()?,
            };
            let paints = new_paints(catalogue, &bench.car.setup.car);
            let paint = (item.paint.filter(|p| paints.contains(p))).unwrap_or(paints[0]);
            Some(Supply::Part {
                def,
                variant: variant as u16,
                paint: paint as u16,
            })
        }
        Supply::Assembly(a) if catalogue.assemblies[usize::from(a)].item.def == item.def => {
            Some(ware)
        }
        _ => None,
    })?;
    let part = ware_item(catalogue, &supply)?;
    let keep = choices(catalogue, bench.worn, path, &part, bench.shop.kind);
    let keep = keep.into_iter().filter(|(_, kept)| *kept).map(|(p, _)| p);
    Some((supply, keep.collect()))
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

/// Fit buttons for `supply`: here, and at the axle's or every corner when it's a corner's.
fn fit_buttons(
    ui: &mut egui::Ui,
    bench: &Bench,
    path: &Path,
    supply: Supply,
    keep: &[u8],
    ask: &mut Option<Work>,
) {
    let car = &bench.car.setup.car;
    // A turbo goes on every mount of its manifold at once.
    let mounts = mounts(bench.catalogue, bench.tree(), path);
    if mounts.len() > 1 {
        if kit::button(ui, "Fit one on every mount").clicked() {
            *ask = Some(Work::Fit {
                slots: mounts,
                supply,
                keep: Vec::new(),
            });
        }
        return;
    }
    // Steering knuckles go on as a pair (the two must be alike).
    let pair = knuckle_pair(bench.catalogue, car, path);
    if !pair.is_empty() {
        if kit::button(ui, "Fit the pair").clicked() {
            *ask = Some(Work::Fit {
                slots: pair,
                supply,
                keep: Vec::new(),
            });
        }
        return;
    }
    if kit::button(ui, "Fit it here").clicked() {
        *ask = Some(Work::Fit {
            slots: vec![path.clone()],
            supply: supply.clone(),
            keep: keep.to_vec(),
        });
    }
    if let Some((axle, all)) = corners(bench.catalogue, car, path) {
        if !axle.is_empty() && kit::button(ui, "Fit both on this axle").clicked() {
            *ask = Some(Work::Fit {
                slots: axle,
                supply: supply.clone(),
                keep: Vec::new(),
            });
        }
        if !all.is_empty() && kit::button(ui, "Fit all four").clicked() {
            *ask = Some(Work::Fit {
                slots: all,
                supply,
                keep: Vec::new(),
            });
        }
    }
}

/// The fitting dialog for a new part `ware` (from the parts list, or the slot `from`'s
/// screen): where it goes, its size and paint, what it is; what's on the part fitted
/// there moves over or comes off with it, which of the old and the new part's stays
/// where both have one; the gearbox's bolting; fitting it.
fn ware_screen(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    ware: &Supply,
    from: Option<&Path>,
    asks: &mut Option<Vec<Work>>,
) {
    let catalogue = bench.catalogue;
    let car = &bench.car.setup.car;
    kit::section(ui, &bench.supply_name(ware));
    let places = places(bench, ware, from);
    if places.is_empty() {
        kit::note(ui, "It doesn't go on the car as it is.");
        return;
    }
    fitter.place = fitter.place.min(places.len() - 1);
    // A tuning shop sells it for a place (sizes go by it; one for each slot there).
    let where_ = if bench.sells_only() { "For" } else { "Where" };
    if places.len() > 1 {
        let options: Vec<usize> = (0..places.len()).collect();
        if kit::pick(ui, where_, &mut fitter.place, &options, |i| {
            places[i].label.clone()
        }) {
            place_picks(fitter, bench, ware, &places[fitter.place]);
        }
    } else {
        kit::info(ui, where_, &places[0].label);
    }
    let place = &places[fitter.place];
    let path = &place.slots[0];
    if bench.kinds(path).is_none() {
        return;
    };
    let supply = match *ware {
        Supply::Part { def, .. } => {
            let d = usize::from(def);
            let made = &catalogue.defs[d];
            let options = sizes(bench, path, d);
            if made.bores {
                // Only the one size that goes here.
                fitter.variant = options.first().copied().unwrap_or(0);
                kit::info(ui, "Size", &size_name(bench, d, fitter.variant));
            } else if options.len() > 1 || options.first().is_some_and(|&v| v != 0) {
                if !options.contains(&fitter.variant) {
                    fitter.variant = options[0];
                }
                kit::pick(ui, "Size", &mut fitter.variant, &options, |v| {
                    size_name(bench, d, v)
                });
            } else if options.is_empty() {
                kit::warning(ui, "No size of it goes here.");
                return;
            }
            if made.painted {
                let paints = new_paints(catalogue, car);
                if !paints.contains(&fitter.paint) {
                    fitter.paint = paints[0];
                }
                kit::pick(ui, "Paint", &mut fitter.paint, &paints, |p| {
                    catalogue.paints[p].name.clone()
                });
            }
            kit::info(
                ui,
                "Mass",
                &format!("{:.1} kg", made.mass_of(fitter.variant)),
            );
            match made.does {
                Does::Gearbox(g) => {
                    facts_of(ui, bench, d, 0);
                    if catalogue.gearboxes[g].transfer() {
                        kit::note(
                            ui,
                            "It has a transfer output for a prop shaft to the rear axle.",
                        );
                    }
                }
                Does::AxleDrive(_) => {
                    facts_of(ui, bench, d, fitter.variant);
                    kit::note(
                        ui,
                        "A shorter final drive (a higher number) pulls harder and tops out sooner.",
                    );
                }
                Does::Clutch(_)
                | Does::Differential(_)
                | Does::Centre { .. }
                | Does::DriveShafts(_)
                | Does::PropShaft(_)
                | Does::EnginePart {
                    slot: crate::catalogue::FLYWHEEL,
                    ..
                } => facts_of(ui, bench, d, 0),
                Does::Hub(hub) => hub_rows(ui, bench, d, &hub, path),
                Does::Tire(_) => tire_rows(ui, bench, d, fitter.variant, path),
                Does::Caliper(_) | Does::Disc(_) => {
                    if let Some(works) = brake_rows(ui, bench, d, place) {
                        *asks = Some(works);
                    }
                }
                Does::Pads(_)
                | Does::MasterCylinder(_)
                | Does::Booster(_)
                | Does::BrakeDucts(_) => {
                    facts_of(ui, bench, d, 0);
                }
                Does::BrakeValve => {
                    kit::note(
                        ui,
                        "Set at an alignment shop: how much of the braking the front wheels do.",
                    );
                }
                Does::Rim(_) => rim_rows(ui, bench, d, fitter.variant, path),
                Does::Knuckle(Some(steers)) => {
                    let chassis = bench.car.setup.build.chassis();
                    facts_of(ui, bench, d, 0);
                    if more_lock(chassis, &steers) {
                        kit::note(
                            ui,
                            "Made for steering wheels: the wheels turn further for drifting, \
                             and the steering gets quicker. On keys or a pad the same push \
                             turns the wheels further, so the car darts about at speed.",
                        );
                    }
                }
                Does::Bushings(give) => {
                    kit::info(ui, "Give", &format!("{:.0} % of rubber's", give * 100.0));
                    if give < 1.0 {
                        kit::note(
                            ui,
                            "The wheels toe and lean less under cornering and braking: \
                             the car answers the wheel more sharply and understeers less.",
                        );
                    }
                }
                Does::Spring { .. } | Does::Damper(_) => {
                    spring_rows(ui, bench, (d, fitter.variant), place);
                }
                Does::TopMounts(plates) => {
                    facts_of(ui, bench, d, 0);
                    if plates.is_some() {
                        kit::note(
                            ui,
                            "Set at an alignment shop. More caster means more trail: the \
                             steering is heavier and centres harder, and steered the wheels \
                             lean further into the turn.",
                        );
                    }
                }
                Does::FrontSubframe { linkage, wider }
                | Does::RearSubframe { linkage, wider, .. } => {
                    track_readout(ui, wider);
                    let axle = usize::from(made.kind == Kind::RearSubframe);
                    linkage_readout(
                        ui,
                        linkage,
                        bench.car.setup.build.wheels[axle].tire.radius(),
                    );
                }
                Does::EngineSubframe(ref bay) => {
                    kit::info(
                        ui,
                        "Engine bay",
                        &format!(
                            "{}, {:.2} × {:.2} × {:.2} m",
                            bay.place, bay.length, bay.width, bay.height
                        ),
                    );
                }
                _ => {}
            }
            // Mounts for another engine family: the engine there comes off with the old
            // ones, so they're offered together with an engine for them (or alone, the
            // engine to go in later).
            if let Does::EngineMounts { family } = made.does
                && !bench.sells_only()
                && let Some(engine) = bench
                    .at(path)
                    .and_then(|old| old.find(catalogue, Kind::LongBlock))
                && let Some(at) = (made.slots.iter()).position(|s| s.kind == Kind::LongBlock)
                && !made.slots[at].takes(engine.def(catalogue))
            {
                let slot = &made.slots[at];
                kit::note(
                    ui,
                    &format!(
                        "They take a {} engine: the {} comes off with the old ones.",
                        catalogue.families[family].name,
                        name(catalogue, engine)
                    ),
                );
                let mounts = Supply::Part {
                    def,
                    variant: 0,
                    paint: 0,
                };
                let engine_at = [path.as_slice(), &[at as u8]].concat();
                let with = |engine: Supply| {
                    vec![
                        Work::Fit {
                            slots: vec![path.clone()],
                            supply: mounts.clone(),
                            keep: Vec::new(),
                        },
                        Work::Fit {
                            slots: vec![engine_at.clone()],
                            supply: engine,
                            keep: Vec::new(),
                        },
                    ]
                };
                let mut any = false;
                for ware in wares(catalogue, bench.shop, slot) {
                    any = true;
                    let label = ware_name(catalogue, &ware);
                    if kit::button_with(ui, "Fit them with a new", &label).clicked() {
                        *asks = Some(with(ware));
                    }
                }
                let trunk = (bench.car.setup.cargo.iter().enumerate()).map(|(i, item)| {
                    (
                        "Fit them with, from the trunk",
                        Supply::Trunk(i as u16),
                        item,
                    )
                });
                let held = (bench.held.iter().enumerate())
                    .map(|(i, item)| ("Fit them with, held here", Supply::Held(i as u16), item));
                for (label, supply, item) in trunk.chain(held) {
                    if slot.takes(item.def(catalogue)) {
                        any = true;
                        if kit::button_with(ui, label, &worn_name(catalogue, item)).clicked() {
                            *asks = Some(with(supply));
                        }
                    }
                }
                if !any {
                    kit::note(ui, "No engine for them here, new or brought.");
                }
            }
            // An engine part whose own slot doesn't take what's in the old one's (a crank of
            // another stroke: rods are made for their crank) goes on with a new one for it of
            // the same kind (cast or forged rods), what's on the old one moving over onto it
            // (the pistons).
            if matches!(made.kind, Kind::EnginePart(_))
                && !bench.sells_only()
                && let Some(old) = bench.at(path)
                && let Some((at, inner, old_inner)) =
                    (made.slots.iter().enumerate()).find_map(|(i, slot)| {
                        let old_inner = old.fitted(catalogue, slot.kind).next()?;
                        (slot.mount.is_some() && !slot.takes(old_inner.def(catalogue)))
                            .then_some((i, slot, old_inner))
                    })
            {
                let does = &old_inner.def(catalogue).does;
                let inner_at = [path.as_slice(), &[at as u8]].concat();
                let block = bench.block_above(path).map(|block| block.def(catalogue));
                // (Another crank's own rods, where there are none doing the same as these.)
                let mut wares = wares(catalogue, bench.shop, inner);
                wares.retain(|ware| {
                    matches!(ware, Supply::Part { def, .. }
                    if block.is_none_or(|block| crate::items::made_for_block(
                        catalogue,
                        &catalogue.defs[usize::from(*def)],
                        block,
                    )))
                });
                let alike = wares.iter().position(|ware| {
                    matches!(ware, Supply::Part { def, .. }
                    if catalogue.defs[usize::from(*def)].does == *does)
                });
                let with = (!wares.is_empty()).then(|| wares.remove(alike.unwrap_or(0)));
                let Some(with) = with else {
                    kit::note(
                        ui,
                        &format!(
                            "The {} fitted aren't made for it, and there are none like them \
                             for it here.",
                            name(catalogue, old_inner).to_lowercase()
                        ),
                    );
                    return;
                };
                kit::note(
                    ui,
                    &format!(
                        "The {} fitted are made for the old one: new {} go on with it, and \
                         what's on the old ones moves over onto them.",
                        name(catalogue, old_inner).to_lowercase(),
                        ware_name(catalogue, &with).to_lowercase()
                    ),
                );
                let label = ware_name(catalogue, &with);
                if kit::button_with(ui, "Fit it with new", &label).clicked() {
                    *asks = Some(vec![
                        Work::Fit {
                            slots: vec![path.clone()],
                            supply: Supply::Part {
                                def,
                                variant: 0,
                                paint: 0,
                            },
                            keep: Vec::new(),
                        },
                        Work::Fit {
                            slots: vec![inner_at],
                            supply: with,
                            keep: Vec::new(),
                        },
                    ]);
                }
                return;
            }
            if made.kind == Kind::Manifold {
                // (What becomes of the turbos on the one fitted: `old_rows`.)
                manifold_readouts(ui, catalogue, made);
            }
            if made.kind == Kind::Turbo
                && let Some(litres) = behind_mount(bench, &path[..path.len() - 1])
            {
                kit::info(ui, "Sized for", &format!("{litres} behind each mount"));
            }
            Supply::Part {
                def,
                variant: fitter.variant as u16,
                paint: fitter.paint as u16,
            }
        }
        Supply::Assembly(a) => {
            let assembly = &catalogue.assemblies[usize::from(a)];
            kit::info(
                ui,
                "Mass",
                &format!("{:.0} kg", crate::cargo::mass(catalogue, &assembly.item)),
            );
            for item in assembly.item.slots.iter().flatten() {
                kit::note(ui, &name(catalogue, item));
            }
            kit::note(
                ui,
                "The ECU stays with the car: tune it for the new engine at a dyno.",
            );
            stays_out_note(ui, bench, path, &assembly.item);
            ware.clone()
        }
        Supply::Trunk(_) | Supply::Held(_) => {
            let Some(item) = bench.part(ware) else {
                return;
            };
            let place = match ware {
                Supply::Trunk(_) => "In the trunk",
                _ => "Held here",
            };
            kit::info(ui, "Brought", place);
            kit::info(
                ui,
                "Mass",
                &format!("{:.1} kg", crate::cargo::mass(catalogue, &item)),
            );
            if wears(catalogue, &item) {
                kit::info(ui, "Condition", &crate::trade::condition(catalogue, &item));
            }
            if item.def(catalogue).kind == Kind::LongBlock {
                stays_out_note(ui, bench, path, &item);
            }
            ware.clone()
        }
        _ => return,
    };
    let Some(part) = bench.part(&supply) else {
        return;
    };
    if bench.sells_only() {
        buy_rows(ui, fitter, bench, place, &part, supply, asks);
        return;
    }
    let (take_off, keep) = kit::scoped(ui, "old", |ui| old_rows(ui, fitter, bench, place, &part));
    if !made_whole(ui, bench, path, &supply) {
        return;
    }
    // Taking everything off is the old part off first, then the new one in as it comes.
    let mut works: Vec<Work> = match take_off {
        true => (place.slots.iter())
            .filter(|p| bench.at(p).is_some_and(|i| !i.def(catalogue).absent))
            .map(|p| Work::Remove { slot: p.clone() })
            .collect(),
        false => Vec::new(),
    };
    works.push(Work::Fit {
        slots: place.slots.clone(),
        supply,
        keep: keep.clone(),
    });
    let after = {
        let mut car = bench.worn.clone();
        if take_off {
            for p in &place.slots {
                if let Some((&last, holder)) = p.split_last()
                    && let Some(holder) = crate::fitting::item_mut(&mut car, holder)
                {
                    holder.slots[usize::from(last)] = None;
                }
            }
        }
        with_fitted(catalogue, &car, path, part.clone(), bench.shop.kind, &keep)
    };
    kit::scoped(ui, "bolting", |ui| {
        bolting_rows(ui, bench, path, after.as_ref());
    });
    // What has to change with it for the car to drive.
    if let Some(after) = after.as_ref().filter(|_| !loose(path)) {
        let (more, names) = crate::fitting::drive_set(catalogue, bench.shop, after);
        if !more.is_empty() {
            let label = format!("Fit it with a new {}", names.join(" and "));
            if kit::button_with(ui, &label, &place.label).clicked() {
                *asks = Some(works.iter().cloned().chain(more).collect());
            }
        }
    }
    if kit::button_with(ui, "Fit it", &place.label).clicked() {
        *asks = Some(works);
    }
}

/// What a whole engine `engine` fitted at `path` says of its gearbox where it stays out
/// (the car keeps one of its own elsewhere, or the engine lies along the car:
/// `fitting::with_fitted`). Not at a tuning shop (it fits nothing).
fn stays_out_note(ui: &mut egui::Ui, bench: &Bench, path: &[u8], engine: &Item) {
    let catalogue = bench.catalogue;
    let Some(own) = engine
        .find(catalogue, Kind::Gearbox)
        .filter(|_| !bench.sells_only())
    else {
        return;
    };
    let after = with_fitted(
        catalogue,
        bench.worn,
        path,
        engine.clone(),
        bench.shop.kind,
        &[],
    );
    let fitted = after
        .as_ref()
        .and_then(|after| crate::fitting::item_at(after, path));
    if fitted.is_some_and(|fitted| fitted.find(catalogue, Kind::Gearbox).is_none()) {
        kit::note(
            ui,
            &format!(
                "Its {} doesn't go in with it (the car keeps its own gearbox, or the \
                 engine lies along the car): it goes into the trunk or is held here.",
                name(catalogue, own)
            ),
        );
    }
}

/// Where a part bought at a tuning shop goes, and buying it (one for each slot of
/// `place`): into the trunk where they fit, held here while there's room, or shipped
/// (free) to a shop that keeps parts, nearest first; by default the trunk, else the
/// nearest car workshop (which fits it), else held here.
fn buy_rows(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    place: &Place,
    part: &Item,
    supply: Supply,
    asks: &mut Option<Vec<Work>>,
) {
    let catalogue = bench.catalogue;
    let count = place.slots.len();
    let car = &bench.car.setup;
    let mut cargo = car.cargo.clone();
    let trunk = (0..count).all(|_| {
        let fits = crate::cargo::fits(catalogue, &car.car, &cargo, part);
        cargo.push(part.clone());
        fits
    });
    let hold = crate::owned::SHOP_HOLD;
    let room_here = bench.held.len() + count <= hold;
    let from = bench
        .shops
        .get(bench.here)
        .map_or(Default::default(), |p| p.shop.at);
    let mut ships: Vec<(usize, f32)> = (bench.shops.iter().enumerate())
        .filter(|(i, placed)| *i != bench.here && placed.shop.kind.keeps_parts())
        .map(|(i, placed)| (i, placed.shop.at.distance(from)))
        .collect();
    ships.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut dests = Vec::new();
    if trunk {
        dests.push(Dest::Trunk);
    }
    if room_here {
        dests.push(Dest::Here);
    }
    dests.extend(ships.iter().map(|&(i, _)| Dest::Ship(i as u16)));
    let workshop = (ships.iter())
        .find(|(i, _)| bench.shops[*i].shop.kind == ShopKind::Car)
        .map(|&(i, _)| Dest::Ship(i as u16));
    let default = if trunk {
        Some(Dest::Trunk)
    } else {
        workshop.or(dests.first().copied())
    };
    let Some(mut dest) = fitter.dest.filter(|d| dests.contains(d)).or(default) else {
        kit::warning(ui, "There's nowhere for it to go.");
        return;
    };
    let label = |dest: Dest| match dest {
        Dest::Trunk => "Into the trunk".to_string(),
        Dest::Here => "Held here".to_string(),
        Dest::Ship(i) => {
            let km = (ships.iter())
                .find(|(s, _)| *s == usize::from(i))
                .map_or(0.0, |(_, d)| d / 1000.0);
            let shop = &bench.shops[usize::from(i)].shop;
            format!("Ship to {}, {km:.1} km", shop.name)
        }
    };
    kit::section(ui, "Where it goes");
    kit::pick(ui, "To", &mut dest, &dests, label);
    fitter.dest = Some(dest);
    let them = if count > 1 {
        "They don't"
    } else {
        "It doesn't"
    };
    if !trunk {
        kit::note(ui, &format!("{them} fit in the trunk."));
    }
    match dest {
        Dest::Trunk => {}
        Dest::Here => kit::note(
            ui,
            &format!(
                "{} holds it for you ({} of {hold} held now): load it into the trunk here \
                 later, or ship it on.",
                bench.shop.name,
                bench.held.len()
            ),
        ),
        Dest::Ship(i) => {
            let held = bench.connection.owned.held_at(usize::from(i)).len();
            let at = &bench.shops[usize::from(i)].shop;
            let room = if at.kind == ShopKind::Garage {
                format!("{held} parts in your garage")
            } else {
                format!("{held} of {hold} held for you there now")
            };
            kit::note(
                ui,
                &format!(
                    "Shipping is free. {} ({}) holds it for you ({room}).",
                    at.name,
                    at.kind.title().to_lowercase()
                ),
            );
        }
    }
    kit::note(
        ui,
        "Tuning shops only sell: a car workshop fits it (the engine shop an engine's insides, \
         the chassis shop what's welded in).",
    );
    let button = match count {
        1 => "Buy it".to_string(),
        n => format!("Buy {n}"),
    };
    if kit::button_with(ui, &button, &label(dest)).clicked() {
        *asks = Some(vec![Work::Buy { supply, to: dest }; count]);
    }
}

/// Where a new part can go in one fit: the slots it fills, and what that's called.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    label: String,
    slots: Vec<Path>,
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

/// Whether two wares are the same part (sizes and paints aside).
fn same_ware(a: &Supply, b: &Supply) -> bool {
    match (a, b) {
        (Supply::Part { def: a, .. }, Supply::Part { def: b, .. }) => a == b,
        (Supply::Assembly(a), Supply::Assembly(b)) => a == b,
        _ => false,
    }
}

/// The definition a ware is (an assembly's: what it's put together on).
fn ware_def<'a>(catalogue: &'a Catalogue, ware: &Supply) -> Option<&'a crate::items::PartDef> {
    match *ware {
        Supply::Part { def, .. } => catalogue.defs.get(usize::from(def)),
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

/// The car's slots that `ware` goes into now at `shop` (one the shop sells for them and
/// works on, not a gearbox that would drive nothing there: `fitting::drives_nothing`).
fn fits_now(catalogue: &Catalogue, shop: &Shop, car: &Item) -> Vec<(Supply, Vec<Path>)> {
    let mut out: Vec<(Supply, Vec<Path>)> = Vec::new();
    let tree = (car, &[][..], &[][..]);
    for (path, slot, _) in all_slots(catalogue, car) {
        if !lists_into(shop.kind, slot) {
            continue;
        }
        for ware in wares_at(catalogue, shop, tree, &path) {
            let def = ware_def(catalogue, &ware);
            if def.is_none_or(|def| def.does == Does::Wheel || drives_nothing(catalogue, car, def))
            {
                continue;
            }
            match out.iter_mut().find(|(w, _)| same_ware(w, &ware)) {
                Some((_, paths)) => paths.push(path.clone()),
                None => out.push((ware, vec![path.clone()])),
            }
        }
    }
    out
}

/// The car's slots this shop fits the part `part` brought into (not a turbo's mount of
/// several: turbos brought go on every mount at once, from the slot's screen; not a
/// gearbox that would drive nothing there).
fn brought_into(bench: &Bench, part: &Item) -> Vec<Path> {
    let catalogue = bench.catalogue;
    let def = part.def(catalogue);
    if drives_nothing(catalogue, bench.worn, def) {
        return Vec::new();
    }
    (all_slots(catalogue, bench.worn).into_iter())
        .filter(|(path, slot, _)| {
            let holder = bench.at(&path[..path.len() - 1]);
            fits_into(bench.shop.kind, slot)
                && holder.is_some_and(|on| goes_into(catalogue, on.def(catalogue), slot, part))
                && mounts(catalogue, bench.tree(), path).len() <= 1
        })
        .map(|(path, _, _)| path)
        .collect()
}

/// Where `ware` can go in one fit (from the slot `from`'s screen, if picked there): each
/// slot that takes it, then both on an axle and all four at the corners; a pair of front
/// knuckles only together, a turbo on every mount of its manifold at once.
fn places(bench: &Bench, ware: &Supply, from: Option<&Path>) -> Vec<Place> {
    let catalogue = bench.catalogue;
    let car = bench.worn;
    let slot_name = |p: &[u8]| slot_title(catalogue, bench.tree(), p);
    if let Some(from) = from.filter(|p| loose(p)) {
        return vec![Place {
            label: slot_name(from),
            slots: vec![from.clone()],
        }];
    }
    // A part brought goes into one slot.
    let brought = !ware.is_new();
    let mut paths: Vec<Path> = match brought {
        true => bench
            .part(ware)
            .map_or_else(Vec::new, |part| brought_into(bench, &part)),
        false => (fits_now(catalogue, bench.shop, car).into_iter())
            .find(|(w, _)| same_ware(w, ware))
            .map_or_else(Vec::new, |(_, paths)| paths),
    };
    if let Some(from) = from.filter(|from| !paths.contains(from)) {
        paths.insert(0, from.clone());
    }
    let mut singles: Vec<Place> = Vec::new();
    let mut groups: Vec<Place> = Vec::new();
    let add = |list: &mut Vec<Place>, label: &str, slots: Vec<Path>| {
        if !list.iter().any(|p| p.slots == slots) {
            list.push(Place {
                label: label.to_string(),
                slots,
            });
        }
    };
    for p in &paths {
        if brought {
            add(&mut singles, &slot_name(p), vec![p.clone()]);
            continue;
        }
        let mounts = mounts(catalogue, bench.tree(), p);
        if mounts.len() > 1 {
            let label = format!("Every mount ({})", mounts.len());
            add(&mut groups, &label, mounts);
            continue;
        }
        let pair = knuckle_pair(catalogue, car, p);
        if !pair.is_empty() {
            add(&mut groups, "Both front knuckles", pair);
            continue;
        }
        add(&mut singles, &slot_name(p), vec![p.clone()]);
        if let Some((axle, all)) = corners(catalogue, car, p) {
            let label = match axle_of(catalogue, car, p) {
                0 => "Both at the front",
                _ => "Both at the rear",
            };
            for (label, slots) in [(label, axle), ("All four", all)] {
                if !slots.is_empty() {
                    add(&mut groups, label, slots);
                }
            }
        }
    }
    // A name that's there more than once says what it's on.
    let names: Vec<String> = singles.iter().map(|p| p.label.clone()).collect();
    for place in &mut singles {
        let path = &place.slots[0];
        if names.iter().filter(|n| **n == place.label).count() > 1 && path.len() > 1 {
            place.label = format!("{}: {}", slot_name(&path[..1]), place.label);
        }
    }
    groups.sort_by_key(|p| p.slots.len());
    singles.extend(groups);
    singles
}

/// The dialog's picks for `place`: the size and paint of what's fitted there, what's on it
/// moving over, and which of the old and new part's stays by default (one place only).
fn place_picks(fitter: &mut Fitter, bench: &Bench, ware: &Supply, place: &Place) {
    let catalogue = bench.catalogue;
    let path = &place.slots[0];
    fitter.variant = 0;
    fitter.paint = bench.car.setup.car.paint.unwrap_or(0);
    fitter.take_off = false;
    fitter.more = false;
    fitter.keep.clear();
    if let Some(item) = bench.at(path) {
        fitter.variant = item.variant;
        fitter.paint = item.paint.unwrap_or(fitter.paint);
    }
    if place.slots.len() == 1
        && let Some(part) = bench.part(ware)
    {
        fitter.keep = choices(catalogue, bench.worn, path, &part, bench.shop.kind);
    }
}

/// Names of parts in a line: "the A, 2 × B and the C".
fn listing(catalogue: &Catalogue, items: &[Item]) -> String {
    let mut named: Vec<(String, usize)> = Vec::new();
    for item in items {
        let n = name(catalogue, item);
        match named.iter_mut().find(|(m, _)| *m == n) {
            Some((_, count)) => *count += 1,
            None => named.push((n, 1)),
        }
    }
    let parts: Vec<String> = (named.into_iter())
        .map(|(n, count)| match count {
            1 => n,
            c => format!("{c} × {n}"),
        })
        .collect();
    match parts.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Where a part coming off goes (as `fitting::Bench` puts it).
fn goes(bench: &Bench, item: &Item) -> &'static str {
    let car = &bench.car.setup;
    if crate::cargo::fits(bench.catalogue, &car.car, &car.cargo, item) {
        "It goes into the trunk."
    } else if bench.held.len() < crate::owned::SHOP_HOLD {
        "It doesn't fit in the trunk: it's held here for you."
    } else {
        "There's no room for it in the trunk or here: it's thrown away."
    }
}

/// What happens to the part fitted at `place` and what's on it, `part` going in: what's on
/// it moves over (greyed where nothing can) or comes off with it (always, but where the
/// engine moves with a rear subframe), saying what moves and what stays behind; then which
/// of the old and new part's stays where both have one (`keep_rows`). Returns whether
/// it all comes off, and the places kept (`Work::Fit`'s `keep`).
fn old_rows(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    place: &Place,
    part: &Item,
) -> (bool, Vec<u8>) {
    let catalogue = bench.catalogue;
    let real = |item: &&Item| !item.def(catalogue).absent;
    let olds: Vec<&Item> = place
        .slots
        .iter()
        .filter_map(|p| bench.at(p))
        .filter(real)
        .collect();
    let Some(&old) = olds.first() else {
        return (false, Vec::new());
    };
    let on_it: Vec<Item> = (olds.iter())
        .flat_map(|old| old.slots.iter().flatten())
        .filter(real)
        .cloned()
        .collect();
    let path = &place.slots[0];
    let single = place.slots.len() == 1;
    let off = |ui: &mut egui::Ui, more: &str| {
        let what = match olds.len() {
            1 => format!("the {}", name(catalogue, old)),
            n => format!("the {n} fitted"),
        };
        kit::note(
            ui,
            &format!("Coming off: {what}{more}. {}", goes(bench, old)),
        );
    };
    if on_it.is_empty() {
        off(ui, "");
        return (false, Vec::new());
    }
    let kept: Vec<u8> = match single {
        true => (fitter.keep.iter())
            .filter(|(_, k)| *k)
            .map(|(p, _)| *p)
            .collect(),
        false => Vec::new(),
    };
    let (moved, left) =
        crate::fitting::moves_over(catalogue, bench.worn, path, part, bench.shop.kind, &kept)
            .unwrap_or_default();
    let can_move = !moved.is_empty();
    let take_off = fitter.take_off || !can_move;
    kit::section(ui, "What's on it");
    ui.add_enabled_ui(can_move, |ui| {
        if kit::option(ui, "Move what's on it over", !take_off).clicked() {
            fitter.take_off = false;
        }
    });
    if kit::option(ui, "Take everything off it", take_off).clicked() {
        fitter.take_off = true;
    }
    if take_off {
        off(
            ui,
            &format!(", with everything on it ({})", listing(catalogue, &on_it)),
        );
        kit::note(ui, "The new one goes in as it comes.");
        return (true, Vec::new());
    }
    kit::note(ui, &format!("Moves over: {}.", listing(catalogue, &moved)));
    if left.is_empty() {
        off(ui, "");
    } else {
        off(
            ui,
            &format!(
                ", and with it what can't go onto the new one: {}",
                listing(catalogue, &left)
            ),
        );
    }
    let keep = match single {
        true => keep_rows(ui, fitter, bench, path, part),
        false => Vec::new(),
    };
    (false, keep)
}

/// Where parts of each kind are listed in the parts list.
fn group(kind: Kind) -> &'static str {
    match kind {
        Kind::Body(_) | Kind::Flares => "Body",
        Kind::Seat(_) | Kind::Deadening => "Interior",
        Kind::Gadget(_) | Kind::Ecu | Kind::Horn | Kind::Cluster => "Electronics",
        Kind::Wheel | Kind::Rim | Kind::Tire => "Wheels",
        Kind::Caliper
        | Kind::Disc
        | Kind::Pads
        | Kind::MasterCylinder
        | Kind::Booster
        | Kind::BrakeValve
        | Kind::BrakeDucts => "Brakes",
        Kind::Spring
        | Kind::Damper
        | Kind::AntiRollBar
        | Kind::FrontSubframe
        | Kind::Knuckle
        | Kind::Hub
        | Kind::Bushings
        | Kind::TopMounts => "Suspension",
        Kind::Gearbox
        | Kind::Clutch
        | Kind::AxleDrive
        | Kind::Differential
        | Kind::RearSubframe
        | Kind::PropShaft
        | Kind::DriveShafts
        | Kind::Centre
        | Kind::Tunnel => "Drivetrain",
        _ => "Engine",
    }
}

/// The parts list's groups, in order.
const GROUPS: [&str; 8] = [
    "Engine",
    "Drivetrain",
    "Suspension",
    "Brakes",
    "Wheels",
    "Body",
    "Interior",
    "Electronics",
];

/// A part in the parts list.
#[derive(Debug)]
struct Entry {
    ware: Supply,
    kind: Kind,
    /// The slots it goes into now.
    fits: Vec<Path>,
    /// What it needs in first, if it doesn't go in now ("Needs K-series engine mounts"),
    /// and that part if the shop sells it and fits it now.
    needs: Option<(String, Option<Supply>)>,
}

/// What `shop` sells (single parts and assemblies, wheels aside), as wares.
fn sold(catalogue: &Catalogue, shop: &Shop) -> Vec<Supply> {
    let parts = (catalogue.defs.iter().enumerate())
        .filter(|(_, def)| {
            !def.absent
                && def.kind != Kind::Chassis
                && def.does != Does::Wheel
                && shop.sells(&def.id)
        })
        .map(|(def, _)| Supply::Part {
            def: def as u16,
            variant: 0,
            paint: 0,
        });
    let assemblies = (catalogue.assemblies.iter().enumerate())
        .filter(|(_, a)| shop.sells(&a.id))
        .map(|(a, _)| Supply::Assembly(a as u16));
    parts.chain(assemblies).collect()
}

/// What `shop` sells that goes on `car` (its tree): what a slot takes now, and what would
/// go into a slot of a part the car hasn't got that goes in now (the K20 into the Linnet
/// once K-series engine mounts are on), with what that is. Nothing that would go nowhere,
/// nor a transverse gearbox where the engine lies along the car.
fn parts_list(catalogue: &Catalogue, shop: &Shop, car: &Item) -> Vec<Entry> {
    let kind_of = |ware: &Supply| ware_def(catalogue, ware).map_or(Kind::Chassis, |d| d.kind);
    let mut entries: Vec<Entry> = (fits_now(catalogue, shop, car).into_iter())
        .map(|(ware, fits)| Entry {
            kind: kind_of(&ware),
            ware,
            fits,
            needs: None,
        })
        .collect();
    let slots = all_slots(catalogue, car);
    let mut fitted = std::collections::HashSet::new();
    for (_, _, item) in &slots {
        if let Some(item) = item {
            fitted.insert(item.def);
        }
    }
    // Parts the car hasn't got that go into one of its slots, with slots of their own;
    // whether this shop sells and fits them.
    let holders: Vec<(usize, bool)> = (catalogue.defs.iter().enumerate())
        .filter(|(i, def)| {
            !def.absent
                && !def.slots.is_empty()
                && def.kind != Kind::Chassis
                && !fitted.contains(i)
                && !drives_nothing(catalogue, car, def)
        })
        .filter_map(|(i, def)| {
            let into: Vec<_> = (slots.iter()).filter(|(_, s, _)| s.takes(def)).collect();
            if into.is_empty() {
                return None;
            }
            let here = shop.sells(&def.id) && into.iter().any(|(_, s, _)| lists_into(shop.kind, s));
            Some((i, here))
        })
        .collect();
    let wheels = &crate::items::SlotDef {
        name: String::new(),
        kind: Kind::Rim,
        required: false,
        mount: None,
        trades: crate::items::Trades::TIRE,
        stock: None,
    };
    for ware in sold(catalogue, shop) {
        if entries.iter().any(|e| same_ware(&e.ware, &ware)) {
            continue;
        }
        let Some(def) = ware_def(catalogue, &ware) else {
            continue;
        };
        if drives_nothing(catalogue, car, def) {
            continue;
        }
        let holds = |&&(h, _): &&(usize, bool)| match catalogue.defs[h].does {
            // Rims for other hubs than the car's.
            Does::Hub(hub) => {
                def.kind == Kind::Rim && lists_into(shop.kind, wheels) && bolts_on(def, hub)
            }
            _ => (catalogue.defs[h].slots.iter()).any(|s| s.takes(def) && lists_into(shop.kind, s)),
        };
        let candidates: Vec<&(usize, bool)> = holders.iter().filter(holds).collect();
        let Some(&&(h, here)) = (candidates.iter().find(|(_, here)| *here)).or(candidates.first())
        else {
            continue;
        };
        let holder = &catalogue.defs[h];
        let supply = here.then_some(Supply::Part {
            def: h as u16,
            variant: 0,
            paint: 0,
        });
        entries.push(Entry {
            kind: def.kind,
            ware,
            fits: Vec::new(),
            needs: Some((format!("Needs {}", holder.name), supply)),
        });
    }
    entries
}

/// A short line on what a part is, where there's more to say than its name.
fn about(catalogue: &Catalogue, ware: &Supply) -> Option<String> {
    if let Supply::Assembly(a) = *ware {
        let assembly = catalogue.assemblies.get(usize::from(a))?;
        let gearbox = assembly.item.find(catalogue, Kind::Gearbox);
        return Some(match gearbox {
            Some(g) => format!("A whole engine, with its {}", name(catalogue, g)),
            None => "A whole engine".into(),
        });
    }
    let def = ware_def(catalogue, ware)?;
    Some(match def.does {
        Does::Gearbox(g) => {
            let gearbox = &catalogue.gearboxes[g];
            format!(
                "{} gears, {} bellhousing, takes {:.0} N·m",
                gearbox.gears.len(),
                gearbox.bellhousing,
                gearbox.torque
            )
        }
        Does::DriveShafts(ref shafts) => format!("Take {:.0} N·m each", shafts.torque),
        Does::PropShaft(ref shaft) => format!("Takes {:.0} N·m", shaft.torque),
        Does::Clutch(k) => {
            let clutch = catalogue.clutches.get(k)?;
            match clutch.does {
                Coupler::Plates { torque, facing, .. } => {
                    format!("Passes {torque:.0} N·m, {}", facing.name())
                }
                Coupler::Converter { lockup, .. } if lockup > 0.0 => {
                    format!("Its lock-up clutch holds {lockup:.0} N·m")
                }
                Coupler::Converter { .. } => "No lock-up clutch".into(),
                Coupler::Packs { torque, .. } => format!("Passes {torque:.0} N·m"),
            }
        }
        Does::Knuckle(Some(steers)) => format!(
            "{:.0}° of steering lock, {:.0} % Ackermann",
            steers.lock.to_degrees(),
            steers.ackermann
        ),
        Does::Hub(hub) => format!(
            "{}, {:.1} mm centre",
            hub.bolts.label(),
            f32::from(hub.bore) / 10.0
        ),
        Does::Caliper(caliper) => {
            let what = if caliper.drum() { "drums" } else { "discs" };
            let size = crate::physics::brakes::size_label(caliper.takes);
            format!("Takes {size} {what}")
        }
        Does::Disc(disc) => format!("{}, {}", disc.label(), disc.make()),
        Does::BrakeValve => "The brakes' balance is set with it, at an alignment shop".into(),
        Does::Pads(pads) => format!(
            "Friction {:.2}, fading from {:.0} °C",
            pads.friction,
            pads.fade - 273.15
        ),
        Does::Rim(design) => catalogue.designs.get(design)?.material.name().into(),
        Does::Tire(compound) => {
            let made = catalogue.compounds.get(compound)?;
            format!("{}: {}", made.category.name(), made.about)
        }
        Does::EngineMounts { family } => {
            format!("Carry the {}", catalogue.families.get(family)?.name)
        }
        Does::Manifold { family, manifold } => {
            let made = catalogue.families.get(family)?.manifolds.get(manifold)?;
            match made.mounts() {
                0 => "No turbo mount".into(),
                1 => "A turbo mount".into(),
                n => format!("{n} turbo mounts"),
            }
        }
        Does::EngineSubframe(_) => "Carries an engine behind the seats".into(),
        Does::Horn(horn) => horn.about().into(),
        Does::Cluster(ref cluster) => cluster.about(),
        Does::Deadening(share) if share < 1.0 => {
            "Keeps some of the engine and the road out of the cabin, for less weight".into()
        }
        Does::Deadening(_) => "Keeps the engine and the road out of the cabin".into(),
        Does::Bushings(give) if give < 1.0 => "Less give: sharper, less understeer".into(),
        Does::TopMounts(Some(_)) => "More front camber, and caster set at an alignment shop".into(),
        Does::Damper(damper) if damper.thread.is_some() => {
            "A threaded body: its perch sets the ride height, on any spring of its width".into()
        }
        Does::Spring {
            made,
            coilover: true,
        } => match made {
            Spring::Coil { inner, .. } => {
                format!("For any coilover that takes springs {inner:.0} mm wide inside")
            }
            Spring::Leaf { .. } => return None,
        },
        _ => return None,
    })
}

/// The parts list: what the shop sells that goes on the car, by group; each goes on to its
/// fitting dialog. What would go on once something else is in is greyed, saying what
/// (choosing it goes to that part's dialog, if it's sold here).
fn parts_screen(ui: &mut egui::Ui, fitter: &mut Fitter, bench: &Bench, go: &mut Option<Screen>) {
    let catalogue = bench.catalogue;
    let entries = parts_list(catalogue, bench.shop, bench.worn);
    kit::section(ui, &format!("Sold at {}", bench.shop.name));
    kit::toggle(ui, "Only what fits now", &mut fitter.only_now);
    if entries.is_empty() {
        kit::note(ui, "Nothing sold here goes on this car.");
    }
    let slot_name = |p: &[u8]| slot_title(catalogue, bench.tree(), p);
    for heading in GROUPS {
        let rows: Vec<&Entry> = (entries.iter())
            .filter(|e| group(e.kind) == heading && (!fitter.only_now || e.needs.is_none()))
            .collect();
        if rows.is_empty() {
            continue;
        }
        kit::section(ui, heading);
        // What fits now first.
        let (now, later): (Vec<&Entry>, Vec<&Entry>) =
            rows.into_iter().partition(|e| e.needs.is_none());
        for entry in now.into_iter().chain(later) {
            let id = ware_def(catalogue, &entry.ware).map(|d| &d.id);
            let on = (entry.fits.iter())
                .filter_map(|p| bench.at(p))
                .any(|item| Some(&item.def(catalogue).id) == id);
            let value = match entry.fits.as_slice() {
                _ if on => "fitted".to_string(),
                [] => String::new(),
                [one] => slot_name(one),
                more => format!("{} places", more.len()),
            };
            let about = about(catalogue, &entry.ware);
            let why = match (&entry.needs, &about) {
                (Some((needs, _)), _) => Some((needs.as_str(), kit::Tone::Caution)),
                (None, Some(about)) => Some((about.as_str(), kit::Tone::Quiet)),
                _ => None,
            };
            let key = match entry.ware {
                Supply::Part { def, .. } => (0, def),
                Supply::Assembly(a) => (1, a),
                _ => (2, 0),
            };
            let pressed = kit::branch(
                ui,
                egui::Id::new(("parts list", key)).with("on"),
                kit::Branch {
                    depth: 0,
                    label: &ware_name(catalogue, &entry.ware),
                    value: &value,
                    open: None,
                    live: entry.needs.is_none(),
                    why,
                },
            );
            if pressed.response.clicked() {
                match &entry.needs {
                    None => *go = Some(Screen::Ware(entry.ware.clone(), None)),
                    Some((_, Some(first))) => *go = Some(Screen::Ware(first.clone(), None)),
                    Some((_, None)) => {}
                }
            }
        }
    }
    brought_rows(ui, bench, go);
}

/// The parts list's "Brought": parts in the trunk or held here that this shop fits into
/// the car now (`brought_into`), each going on to the fitting dialog. Not at a tuning
/// shop (it fits nothing).
fn brought_rows(ui: &mut egui::Ui, bench: &Bench, go: &mut Option<Screen>) {
    let catalogue = bench.catalogue;
    if bench.sells_only() {
        return;
    }
    let trunk = (bench.car.setup.cargo.iter().enumerate())
        .map(|(i, item)| ("in the trunk", Supply::Trunk(i as u16), item));
    let held = (bench.held.iter().enumerate())
        .map(|(i, item)| ("held here", Supply::Held(i as u16), item));
    let rows: Vec<_> = (trunk.chain(held))
        .map(|(place, supply, item)| (place, supply, item, brought_into(bench, item)))
        .filter(|(.., into)| !into.is_empty())
        .collect();
    if rows.is_empty() {
        return;
    }
    kit::section(ui, "Brought");
    let slot_name = |p: &[u8]| slot_title(catalogue, bench.tree(), p);
    for (place, supply, item, into) in rows {
        let value = match into.as_slice() {
            [one] => slot_name(one),
            more => format!("{} places", more.len()),
        };
        let key = match supply {
            Supply::Trunk(i) => (0, i),
            Supply::Held(i) => (1, i),
            _ => (2, 0),
        };
        let why = format!("{}{}", place[..1].to_uppercase(), &place[1..]);
        let pressed = kit::branch(
            ui,
            egui::Id::new(("parts brought", key)).with("on"),
            kit::Branch {
                depth: 0,
                label: &worn_name(catalogue, item),
                value: &value,
                open: None,
                live: true,
                why: Some((&why, kit::Tone::Quiet)),
            },
        );
        if pressed.response.clicked() {
            *go = Some(Screen::Ware(supply, None));
        }
    }
}

/// The new part `supply` says (one of the shop's), as it comes.
fn ware_item(catalogue: &Catalogue, supply: &Supply) -> Option<Item> {
    match *supply {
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

/// Where the new part `part` and the one fitted at `path` both have something, which
/// stays (`fitter.keep`, picked here; the gearbox of a whole engine: "Keep the car's" or
/// "Take the engine's own"), and what the other does. The gearbox's choice and those
/// where the two are different parts are shown; those alike (a K for a K: the same
/// manifold, intake…) only after "More…". Returns the places where the old one's stays
/// (`Work::Fit`'s `keep`).
fn keep_rows(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    path: &Path,
    part: &Item,
) -> Vec<u8> {
    let catalogue = bench.catalogue;
    let Some(old) = bench.at(path) else {
        return Vec::new();
    };
    if fitter.keep.is_empty() {
        return Vec::new();
    }
    let engine = part.def(catalogue).kind == Kind::LongBlock;
    // The new part's and the old one's in the slot at `at`.
    let both = |at: usize| {
        let slot = &part.def(catalogue).slots[at];
        let new = part.slots[at].as_ref();
        let fitted = (old.slots.iter().flatten()).find(|item| slot.takes(item.def(catalogue)));
        (slot, new, fitted)
    };
    let shown = |at: usize| {
        let (slot, new, fitted) = both(at);
        slot.kind == Kind::Gearbox || new.map(|i| i.def) != fitted.map(|i| i.def)
    };
    let alike = (fitter.keep.iter())
        .filter(|(p, _)| !shown(usize::from(*p)))
        .count();
    kit::section(ui, "What stays");
    let rows = |ui: &mut egui::Ui, fitter: &mut Fitter, alike: bool| {
        for (place, kept) in &mut fitter.keep {
            let at = usize::from(*place);
            if shown(at) == alike {
                continue;
            }
            let (slot, new, fitted) = both(at);
            let (theirs, ours) = match (slot.kind, engine) {
                (Kind::Gearbox, true) => ("Keep the car's", "Take the engine's own"),
                _ => ("Keep the one fitted", "Take the new one's"),
            };
            kit::pick(ui, &slot.name, kept, &[true, false], |kept| {
                (if kept { theirs } else { ours }).to_string()
            });
            let new = new.map(|item| name(catalogue, item));
            let fitted = fitted.map(|item| name(catalogue, item));
            if let (Some(new), Some(fitted)) = (new, fitted)
                && !alike
            {
                kit::note(
                    ui,
                    &if *kept {
                        format!(
                            "The {fitted} stays; the {new} goes into the trunk or is held here."
                        )
                    } else {
                        format!("The {new} goes in; the {fitted} comes off with the old one.")
                    },
                );
            }
        }
    };
    rows(ui, fitter, false);
    if alike > 0 {
        let label = format!("More… ({alike} alike on both)");
        let mut more = fitter.more;
        kit::toggle(ui, &label, &mut more);
        fitter.more = more;
        if fitter.more {
            rows(ui, fitter, true);
        }
    }
    (fitter.keep.iter())
        .filter(|(_, kept)| *kept)
        .map(|(place, _)| *place)
        .collect()
}

/// Whether the car still makes one with a new rear subframe `supply` at `path` (an engine
/// subframe's bay, `items::bay_problem`): if not, says why. Other parts say nothing here.
fn made_whole(ui: &mut egui::Ui, bench: &Bench, path: &Path, supply: &Supply) -> bool {
    let catalogue = bench.catalogue;
    let Some(part) = bench.part(supply) else {
        return true;
    };
    let subframe = bench
        .kinds(path)
        .is_some_and(|(kind, _)| kind == Kind::RearSubframe);
    if !subframe || loose(path) {
        return true;
    }
    let Some(after) = with_fitted(catalogue, bench.worn, path, part, bench.shop.kind, &[]) else {
        return true;
    };
    let why = crate::items::bay_problem(catalogue, &after)
        .or_else(|| (after.resolve(&bench.car.setup.build.catalogue).err()).map(|unfit| unfit.0));
    match why {
        Some(why) => {
            kit::warning(ui, &why);
            false
        }
        None => true,
    }
}

/// Whether the gearbox still bolts to the engine with the new part at `path` fitted
/// (`after`, keeping the old one's as asked; `items::drivetrain_misfit`), and the clutch and the
/// shafts go on it: if not, says why.
/// Fitting it stays possible: a gearbox that doesn't bolt only keeps the car from driving,
/// so a swap goes a part at a time.
fn bolting_rows(ui: &mut egui::Ui, bench: &Bench, path: &Path, after: Option<&Item>) {
    let Some(after) = after.filter(|_| !loose(path)) else {
        return;
    };
    // (What's new: what didn't go together before is marked in the tree.)
    let odd = |car: &Item| {
        let catalogue = bench.catalogue;
        let shafts = crate::items::shaft_misfits(catalogue, car);
        (drivetrain_misfit(catalogue, car).or_else(|| crate::items::clutch_misfit(catalogue, car)))
            .into_iter()
            .chain(shafts.into_iter().flatten())
            .collect::<Vec<_>>()
    };
    let before = odd(bench.worn);
    for why in odd(after).iter().filter(|why| !before.contains(why)) {
        kit::warning(ui, &format!("{why}. Fitted, it turns nothing."));
    }
}

/// Whether `steers` turn the wheels further than `chassis`' own knuckles do.
fn more_lock(chassis: &crate::chassis::Chassis, steers: &crate::items::Steers) -> bool {
    steers.lock > chassis.max_steer + 1e-3
}

/// How far the wheel at `path` would stand out (or in) of where it is now, for people.
fn moves_out(ui: &mut egui::Ui, bench: &Bench, path: &Path, out: f32) {
    let catalogue = bench.catalogue;
    let Some(corner) = crate::items::corner_of(catalogue, bench.worn, path) else {
        return;
    };
    let now = crate::items::corner_parts(catalogue, bench.worn)[corner].out(catalogue);
    let mm = now.map_or(0.0, |now| (out - now) * 1000.0).round();
    if mm != 0.0 {
        let way = if mm > 0.0 { "out" } else { "in" };
        let note = format!("{:.0} mm further {way} a side", mm.abs());
        kit::info(ui, "The wheel stands", &note);
    }
}

/// The figures of the part `def` new, in its size `variant` (`owned::facts`).
fn facts_of(ui: &mut egui::Ui, bench: &Bench, def: usize, variant: usize) {
    let mut item = Item::new(bench.catalogue, def, 0);
    item.variant = variant;
    for (what, value) in crate::owned::facts(bench.catalogue, &item) {
        kit::info(ui, what, &value);
    }
}

/// How high the car is over an axle, on its springs.
const STANDS: [&str; 2] = ["Front stands", "Rear stands"];

/// The figures of the spring or damper `(def, variant)`, how high the car stands with it at `place`,
/// and why it doesn't go with what's there, if it doesn't.
fn spring_rows(ui: &mut egui::Ui, bench: &Bench, (def, variant): (usize, usize), place: &Place) {
    let catalogue = &bench.car.setup.build.catalogue;
    facts_of(ui, bench, def, variant);
    let mut part = Item::new(catalogue, def, 0);
    part.variant = variant;
    let mut after = bench.worn.clone();
    for path in &place.slots {
        let Some((&last, holder)) = path.split_last() else {
            return;
        };
        let holder = crate::fitting::item_mut(&mut after, holder);
        if let Some(place) = holder.and_then(|on| on.slots.get_mut(usize::from(last))) {
            *place = Some(part.clone());
        }
    }
    let Some(corner) = crate::items::corner_of(catalogue, bench.worn, &place.slots[0]) else {
        return;
    };
    let axle = corner / 2;
    let stands = |car: &Item| {
        crate::car::CarSetup::looked_at(catalogue, car, &[])
            .map(|setup| crate::garage::ride_height(&setup, axle))
    };
    if let (Some(now), Some(then)) = (stands(bench.worn), stands(&after)) {
        let text = match now == then {
            true => format!("{then}, as now"),
            false => format!("{then}, now {now}"),
        };
        kit::info(ui, STANDS[axle], &text);
    }
    if let Some(why) =
        crate::items::corner_parts(catalogue, &after)[corner].spring_misfit(catalogue)
    {
        kit::warning(ui, &format!("With what's there now: {why}."));
    }
}

/// A hub's figures.
fn hub_rows(ui: &mut egui::Ui, bench: &Bench, def: usize, hub: &crate::items::Hub, path: &Path) {
    facts_of(ui, bench, def, 0);
    let corner = crate::items::corner_of(bench.catalogue, bench.worn, path);
    let on = corner.map(|n| crate::items::corner_parts(bench.catalogue, bench.worn)[n]);
    if let Some(rim) = on.and_then(|corner| corner.rim_and_tire(bench.catalogue).0) {
        match rim.misbolt(hub.bolts, hub.bore) {
            Some(why) => kit::warning(ui, &format!("The wheel comes off: {why}.")),
            None => moves_out(ui, bench, path, crate::wheels::out(hub.face, &rim)),
        }
    }
}

/// The figures of a caliper or a disc (`def`) for `place`, and what it doesn't go with there: a
/// caliper is made for one size of disc. A caliper can go on with the discs and pads for it, sold
/// here; gives those works when that's picked.
fn brake_rows(ui: &mut egui::Ui, bench: &Bench, def: usize, place: &Place) -> Option<Vec<Work>> {
    let catalogue = bench.catalogue;
    facts_of(ui, bench, def, 0);
    let corner = crate::items::corner_of(catalogue, bench.worn, &place.slots[0])?;
    let there = crate::items::corner_parts(catalogue, bench.worn)[corner];
    let does = |part: Option<&Item>| part.map(|part| &part.def(catalogue).does);
    let caliper = match catalogue.defs[def].does {
        Does::Disc(disc) => {
            if let Some(Does::Caliper(caliper)) = does(there.caliper)
                && !caliper.goes_over(&disc)
            {
                kit::warning(
                    ui,
                    &format!(
                        "What's on the knuckle takes {}: pick its caliper to change both.",
                        crate::physics::brakes::size_label(caliper.takes)
                    ),
                );
            }
            return None;
        }
        Does::Caliper(caliper) => caliper,
        _ => return None,
    };
    if let Some(Does::Disc(disc)) = does(there.disc)
        && !caliper.goes_over(disc)
    {
        let label = disc.label();
        kit::warning(
            ui,
            &format!("What's on the hub now is {label}: not its size."),
        );
    }
    let works = brake_set(bench, def, &place.slots).filter(|_| !bench.sells_only())?;
    let label = match caliper.drum() {
        true => "Fit it with a new drum and shoes",
        false => "Fit it with a new disc and pads",
    };
    (kit::button_with(ui, label, &place.label).clicked()).then_some(works)
}

/// The works that fit the caliper `def` into the slots `at` with a disc and pads for it, new ones
/// sold here (none: it's not sold whole, or there's no hub to put a disc on).
fn brake_set(bench: &Bench, def: usize, at: &[Path]) -> Option<Vec<Work>> {
    let catalogue = bench.catalogue;
    let made = &catalogue.defs[def];
    let Does::Caliper(caliper) = made.does else {
        return None;
    };
    let new = |def: usize| Supply::Part {
        def: def as u16,
        variant: 0,
        paint: 0,
    };
    let slot_of = |holder: &Item, kind: Kind| {
        let slots = &holder.def(catalogue).slots;
        slots.iter().position(|slot| slot.kind == kind)
    };
    let mut discs = Vec::new();
    let mut disc = None;
    for path in at {
        let knuckle = &path[..path.len().checked_sub(1)?];
        let hub = slot_of(bench.at(knuckle)?, Kind::Hub)?;
        let hub = [knuckle, &[hub as u8]].concat();
        let slot = slot_of(bench.at(&hub)?, Kind::Disc)?;
        let slot = [hub.as_slice(), &[slot as u8]].concat();
        disc = (bench.wares_for(&slot).into_iter()).find(|ware| {
            matches!(ware_def(catalogue, ware).map(|def| &def.does),
                Some(Does::Disc(disc)) if caliper.goes_over(disc))
        });
        discs.push(slot);
    }
    let inside = made.slots.iter().position(|slot| slot.kind == Kind::Pads)?;
    let pads = wares(catalogue, bench.shop, &made.slots[inside]);
    let pads_at = (at.iter()).map(|path| [path.as_slice(), &[inside as u8]].concat());
    let fit = |slots: Vec<Path>, supply: Supply| Work::Fit {
        slots,
        supply,
        keep: Vec::new(),
    };
    Some(vec![
        fit(at.to_vec(), new(def)),
        fit(discs, disc?),
        fit(pads_at.collect(), pads.into_iter().next()?),
    ])
}

/// What the brake at the slot at `path` holds the wheel with, whole.
fn brake_holds(ui: &mut egui::Ui, bench: &Bench, path: &Path) {
    let catalogue = bench.catalogue;
    let Some(corner) = crate::items::corner_of(catalogue, bench.worn, path) else {
        return;
    };
    let whole = crate::items::corner_parts(catalogue, bench.worn)[corner].brake(catalogue);
    let holds = whole.map(|(caliper, disc, pads)| {
        let pressure = crate::items::brake_pressures(catalogue, bench.worn)[corner / 2];
        crate::physics::brakes::Brake::of(&caliper, &disc, &pads, pressure, 0.0).torque
    });
    let text = match holds {
        Some(torque) if torque > 0.0 => format!("{torque:.0} N·m, the pedal floored"),
        _ => "nothing: a part is missing".into(),
    };
    kit::info(ui, "The brake holds", &text);
}

/// A rim's figures in its fitment `variant`, and how far the wheel moves on it.
fn rim_rows(ui: &mut egui::Ui, bench: &Bench, def: usize, variant: usize, path: &Path) {
    facts_of(ui, bench, def, variant);
    let made = bench.catalogue.defs[def].variants.get(variant);
    if let (Some(Size::Rim(rim)), Some(hub)) = (
        made.map(|made| made.size),
        hub_at(bench.catalogue, bench.tree(), path),
    ) {
        moves_out(ui, bench, path, crate::wheels::out(hub.face, &rim));
    }
}

/// A tire's figures in its size `variant`, with a warning where the car's corner at `path` stands
/// on it with more than it carries.
fn tire_rows(ui: &mut egui::Ui, bench: &Bench, def: usize, variant: usize, path: &Path) {
    let catalogue = bench.catalogue;
    let made = &catalogue.defs[def];
    let Does::Tire(compound) = made.does else {
        return;
    };
    facts_of(ui, bench, def, variant);
    let rating = made.variants.get(variant).and_then(|made| made.rating);
    let corner = crate::items::corner_of(catalogue, bench.worn, path);
    if let (Some(rating), Some(corner)) = (rating, corner) {
        let setup = &bench.car.setup;
        let load = setup.corner_loads(setup.tank.litres)[corner.min(3)] / crate::physics::G;
        if load > rating.carries() {
            let why = format!("The car stands on it with {load:.0} kg: it would run hot.");
            kit::warning(ui, &why);
        }
    }
    kit::note(ui, &catalogue.compounds[compound].about);
}

/// A new wheel for the slot at `path`: a rim in a fitment that bolts to the hub there, and a
/// tire in a size that goes on the rim and in the wheel well.
fn new_wheel_screen(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    path: &Path,
    ask: &mut Option<Work>,
) {
    let catalogue = bench.catalogue;
    let defs = |kind| -> Vec<usize> {
        (wares_of(catalogue, bench.shop, kind).iter())
            .filter_map(|ware| match ware {
                Supply::Part { def, .. } => Some(usize::from(*def)),
                _ => None,
            })
            .collect()
    };
    let hub = hub_at(catalogue, bench.tree(), path);
    let mut rims = defs(Kind::Rim);
    rims.retain(|&d| hub.is_none_or(|hub| bolts_on(&catalogue.defs[d], hub)));
    let tires = defs(Kind::Tire);
    if rims.is_empty() || tires.is_empty() {
        kit::note(ui, "This shop hasn't got rims for this hub, or no tires.");
        return;
    }
    let axle = axle_of(catalogue, &bench.car.setup.car, path);
    let room = &crate::items::wheel_room(bench.catalogue, bench.worn, axle);
    kit::section(ui, "Rim");
    let name = |d: usize| catalogue.defs[d].name.clone();
    if !rims.contains(&fitter.rim.0) {
        fitter.rim = (rims[0], 0);
    }
    kit::pick(ui, "Rim", &mut fitter.rim.0, &rims, name);
    // The fitments it's made in that go on the hub; not made in the one
    // there: the first.
    let made = &catalogue.defs[fitter.rim.0];
    let fitments: Vec<usize> = (made.rims())
        .filter(|(_, rim)| hub.is_none_or(|hub| rim.misbolt(hub.bolts, hub.bore).is_none()))
        .map(|(at, _)| at)
        .collect();
    let Some(&first) = fitments.first() else {
        kit::warning(ui, "That rim isn't made in a size that goes on the hub.");
        return;
    };
    if !fitments.contains(&fitter.rim.1) {
        fitter.rim.1 = first;
    }
    let rim_at = |at: usize| (made.rims()).find(|(n, _)| *n == at).map(|(_, rim)| rim);
    let Some(mut rim) = rim_at(fitter.rim.1) else {
        return;
    };
    if kit::pick(ui, "Size", &mut fitter.rim.1, &fitments, |at| {
        rim_at(at).map_or_else(String::new, |rim| rim.label())
    }) {
        rim = rim_at(fitter.rim.1).unwrap_or(rim);
        // The tire as near its outside diameter as it goes.
        let tire = fitter.tire.1;
        fitter.tire.1 = TireSize::nearest(tire.width, rim.diameter, 2.0 * tire.radius());
    }
    let Does::Rim(design) = made.does else {
        return;
    };
    rim_rows(ui, bench, fitter.rim.0, fitter.rim.1, path);
    kit::section(ui, "Tire");
    kit::pick(ui, "Tire", &mut fitter.tire.0, &tires, name);
    let Does::Tire(compound) = catalogue.defs[fitter.tire.0].does else {
        return;
    };
    let made = &catalogue.defs[fitter.tire.0];
    let fitting: Vec<TireSize> = (made.tires())
        .map(|(_, tire)| tire)
        .filter(|&tire| {
            room.misfit(&Wheel {
                rim,
                design,
                tire,
                compound,
            })
            .is_none()
        })
        .collect();
    if fitting.is_empty() {
        kit::warning(ui, "No tire goes on that rim in this wheel well.");
        return;
    }
    // Not made in the size picked, or it doesn't go on: the one rolling the nearest size.
    if !fitting.contains(&fitter.tire.1) {
        let off = |tire: &TireSize| (tire.radius() - fitter.tire.1.radius()).abs();
        fitter.tire.1 = (fitting.iter().copied())
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .unwrap_or(fitting[0]);
    }
    kit::pick(ui, "Size", &mut fitter.tire.1, &fitting, |t| t.label());
    let Some(t) = made.variant_of(Size::Tire(fitter.tire.1)) else {
        return;
    };
    tire_rows(ui, bench, fitter.tire.0, t, path);
    let supply = Supply::Wheel(
        Box::new(Supply::Part {
            def: fitter.rim.0 as u16,
            variant: fitter.rim.1 as u16,
            paint: 0,
        }),
        Box::new(Supply::Part {
            def: fitter.tire.0 as u16,
            variant: t as u16,
            paint: 0,
        }),
    );
    fit_buttons(ui, bench, path, supply, &[], ask);
}

/// A loose wheel, of a rim brought and a tire brought or new, into the trunk.
fn make_wheel_screen(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    ask: &mut Option<Work>,
) {
    let catalogue = bench.catalogue;
    let trunk = &bench.car.setup.cargo;
    let of = |kind: Kind| -> Vec<(Supply, &Item)> {
        let trunk = (trunk.iter().enumerate())
            .filter(|(_, item)| item.def(catalogue).kind == kind)
            .map(|(i, item)| (Supply::Trunk(i as u16), item));
        let held = (bench.held.iter().enumerate())
            .filter(|(_, item)| item.def(catalogue).kind == kind)
            .map(|(i, item)| (Supply::Held(i as u16), item));
        trunk.chain(held).collect()
    };
    let rims = of(Kind::Rim);
    if rims.is_empty() {
        kit::note(ui, "No rim in the trunk or held here.");
        return;
    }
    fitter.brought_rim = fitter.brought_rim.min(rims.len() - 1);
    let choices: Vec<usize> = (0..rims.len()).collect();
    kit::pick(ui, "Rim", &mut fitter.brought_rim, &choices, |i| {
        name(catalogue, rims[i].1)
    });
    let (rim_supply, rim_item) = &rims[fitter.brought_rim];
    let Some(rim) = rim_item.rim(catalogue) else {
        return;
    };
    kit::section(ui, "Tire");
    for (supply, tire) in of(Kind::Tire) {
        let fits = tire.tire(catalogue).is_some_and(|t| t.fits(&rim));
        if fits && kit::button_with(ui, "With this tire", &name(catalogue, tire)).clicked() {
            *ask = Some(Work::MakeWheel(Supply::Wheel(
                Box::new(rim_supply.clone()),
                Box::new(supply),
            )));
        }
    }
    let tires: Vec<usize> = (wares_of(catalogue, bench.shop, Kind::Tire).iter())
        .filter_map(|ware| match ware {
            Supply::Part { def, .. } => Some(usize::from(*def)),
            _ => None,
        })
        .collect();
    if tires.is_empty() {
        return;
    }
    if !tires.contains(&fitter.tire.0) {
        fitter.tire.0 = tires[0];
    }
    kit::pick(ui, "New tire", &mut fitter.tire.0, &tires, |d| {
        catalogue.defs[d].name.clone()
    });
    let made = &catalogue.defs[fitter.tire.0];
    let fitting: Vec<usize> = (made.tires())
        .filter(|(_, t)| t.fits(&rim))
        .map(|(i, _)| i)
        .collect();
    if fitting.is_empty() {
        return;
    }
    if !fitting.contains(&fitter.variant) {
        fitter.variant = fitting[0];
    }
    kit::pick(ui, "Size", &mut fitter.variant, &fitting, |v| {
        (made.variants.get(v)).map_or_else(String::new, |variant| variant.name.clone())
    });
    if kit::button(ui, "Make it, with a new tire").clicked() {
        *ask = Some(Work::MakeWheel(Supply::Wheel(
            Box::new(rim_supply.clone()),
            Box::new(Supply::Part {
                def: fitter.tire.0 as u16,
                variant: fitter.variant as u16,
                paint: 0,
            }),
        )));
    }
    kit::note(ui, "The wheel goes into the trunk.");
}

/// A part brought (an engine or long block at an engine shop): its slots the shop works
/// on, and a rebore if it's a block.
fn loose_screen(ui: &mut egui::Ui, bench: &Bench, path: &Path, go: &mut Option<Screen>) {
    let catalogue = bench.catalogue;
    let Some(item) = bench.at(path) else {
        kit::note(ui, "That's gone.");
        return;
    };
    kit::section(ui, &worn_name(catalogue, item));
    kit::info(
        ui,
        "Where",
        if path.first() == Some(&IN_TRUNK) {
            "In the trunk"
        } else {
            "Kept here"
        },
    );
    rebore_row(ui, bench, path, item, go);
    for (deeper, sub, on) in worked_on(catalogue, bench.shop.kind, item, path) {
        let on = fitted_name(catalogue, on);
        if kit::submenu_with(ui, &sub.name, &on).clicked() {
            *go = Some(Screen::Slot(deeper));
        }
    }
    kit::note(
        ui,
        "A loose engine may lack what it needs to run: fit it all before it goes in.",
    );
}

/// For a block at an engine shop: its bore, and a rebore.
fn rebore_row(ui: &mut egui::Ui, bench: &Bench, path: &Path, item: &Item, go: &mut Option<Screen>) {
    let def = item.def(bench.catalogue);
    if def.kind != Kind::LongBlock || !def.bores || bench.shop.kind != ShopKind::Engine {
        return;
    }
    let bore = bore_name(item.variant);
    if item.variant + 1 < OVERSIZES.len() {
        if kit::submenu_with(ui, "Rebore", &bore).clicked() {
            *go = Some(Screen::Rebore(path.clone()));
        }
    } else {
        kit::info(ui, "Bore", &format!("{bore} (as far as it goes)"));
    }
}

/// The slot of a block's pistons (the parts that come in its bore sizes).
/// The path of the pistons' slot in `block`'s tree (on the rods on the crank), and their
/// kind.
fn pistons_slot(catalogue: &Catalogue, block: &Item) -> Option<(Path, Kind)> {
    let kind = (catalogue.defs.iter())
        .find(|def| def.bores && def.kind != Kind::LongBlock)?
        .kind;
    Some((crate::fitting::path_of(catalogue, block, kind)?, kind))
}

/// A block bored over: the oversize, then pistons of it (new from the shop, or brought).
fn rebore_screen(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    path: &Path,
    asks: &mut Option<Vec<Work>>,
) {
    let catalogue = bench.catalogue;
    let Some(block) = bench.at(path) else {
        kit::note(ui, "That's gone.");
        return;
    };
    let Some((slot, pistons)) = pistons_slot(catalogue, block) else {
        return;
    };
    kit::section(ui, "Rebore");
    kit::info(ui, "Now", &bore_name(block.variant));
    let sizes: Vec<usize> = (block.variant + 1..OVERSIZES.len()).collect();
    if sizes.is_empty() {
        kit::note(ui, "It's bored as far as it goes.");
        return;
    }
    if !sizes.contains(&fitter.bore) {
        fitter.bore = sizes[0];
    }
    kit::pick(ui, "Bored to", &mut fitter.bore, &sizes, bore_name);
    let size = fitter.bore;
    let pistons_path = [path.as_slice(), &slot].concat();
    let rebore = Work::Rebore {
        at: path.clone(),
        size: size as u8,
    };
    let fit = |supply: Supply| Work::Fit {
        slots: vec![pistons_path.clone()],
        supply,
        keep: Vec::new(),
    };
    kit::section(ui, "With pistons of that size");
    for ware in bench.wares_for(&pistons_path) {
        let Supply::Part { def, .. } = ware else {
            continue;
        };
        let label = format!("Rebore, new {}", catalogue.defs[usize::from(def)].name);
        if kit::button(ui, &label).clicked() {
            let supply = Supply::Part {
                def,
                variant: size as u16,
                paint: 0,
            };
            *asks = Some(vec![rebore.clone(), fit(supply)]);
        }
    }
    let brought = (bench.car.setup.cargo.iter().enumerate())
        .map(|(i, item)| (Supply::Trunk(i as u16), item))
        .chain((bench.held.iter().enumerate()).map(|(i, item)| (Supply::Held(i as u16), item)));
    for (supply, item) in brought {
        let def = item.def(catalogue);
        let made_for = crate::items::made_for_block(catalogue, def, block.def(catalogue));
        if def.kind == pistons && def.bores && made_for && item.variant == size {
            let label = format!("Rebore, fit {}", worn_name(catalogue, item));
            if kit::button(ui, &label).clicked() {
                *asks = Some(vec![rebore.clone(), fit(supply)]);
            }
        }
    }
    kit::note(
        ui,
        "A bigger bore makes a bigger engine; the block takes only pistons of its size from \
         then on, and is never bored smaller again. The old pistons come out.",
    );
}

/// What an exhaust manifold is, from its definition: its primaries, how it gathers the
/// cylinders, what they end in and its turbo mounts.
fn manifold_readouts(ui: &mut egui::Ui, catalogue: &Catalogue, def: &crate::items::PartDef) {
    let Does::Manifold { family, manifold } = def.does else {
        return;
    };
    let Some(family) = catalogue.families.get(family) else {
        return;
    };
    let Some(made) = family.manifolds.get(manifold) else {
        return;
    };
    let vee = family.layout.is_vee();
    let cylinders = family.versions.first().map_or(0, |v| v.block.cylinders);
    let m = &made.manifold;
    kit::info(
        ui,
        "Primaries",
        &format!(
            "{:.0} mm{}",
            m.primary_length * 1000.0,
            match m.made {
                Made::Tubes => ", tubes",
                Made::Cast => ", cast",
                Made::CastPaired => ", cast in pairs",
            }
        ),
    );
    let per = cylinders / m.branches.max(1);
    let branches = match m.branches {
        1 => format!("all {cylinders} cylinders into one"),
        2 if vee => format!("each bank's {per} into its own"),
        n => format!("{n} of {per} cylinders"),
    };
    kit::info(ui, "Branches", &branches);
    let collector = match (m.collector, m.branches) {
        (Collector::Tuned, 1) => "a tuned collector".to_string(),
        (Collector::Tuned, n) => format!("{n} tuned collectors"),
        (Collector::Turbine, 1) => "a turbine inlet".to_string(),
        (Collector::Turbine, n) => format!("{n} turbine inlets"),
    };
    kit::info(ui, "Into", &collector);
    let mounts = match made.mounts() {
        0 => "none (no turbo goes on it)".to_string(),
        2 if vee => "2, one on each bank".to_string(),
        n => n.to_string(),
    };
    kit::info(ui, "Turbo mounts", &mounts);
}

/// How much engine a turbo on a mount of the manifold at `manifold` (a path) is sized for:
/// the displacement behind the mount, "4.0 l".
fn behind_mount(bench: &Bench, manifold: &[u8]) -> Option<String> {
    let catalogue = bench.catalogue;
    let (family, version) = engine_on(catalogue, bench.tree(), manifold)?;
    let item = bench.at(manifold)?;
    let Does::Manifold { manifold, .. } = item.def(catalogue).does else {
        return None;
    };
    let family = catalogue.families.get(family)?;
    let branches = family.manifolds.get(manifold)?.manifold.branches.max(1);
    let litres = family.versions.get(version)?.block.displacement() * 1000.0 / branches as f32;
    Some(format!("{litres:.1} l"))
}

/// The turbos on a manifold: "2 × Medium (turbo)", or none.
fn turbos_on(catalogue: &Catalogue, manifold: &Item) -> Option<String> {
    let turbos: Vec<&Item> = manifold.fitted(catalogue, Kind::Turbo).collect();
    let first = turbos.first()?;
    let name = worn_name(catalogue, first);
    Some(match turbos.len() {
        1 => name,
        n => format!("{n} × {name}"),
    })
}

/// Works putting turbos brought (alike, `picks` in the trunk and held here) on `mounts`:
/// the highest places taken first, so the others stay where they are.
fn fit_brought(mounts: &[Path], picks: &[(u8, usize)]) -> Vec<Work> {
    let mut picks = picks.to_vec();
    picks.sort_by_key(|&(list, i)| std::cmp::Reverse((list, i)));
    (mounts.iter().zip(picks))
        .map(|(mount, (list, i))| Work::Fit {
            slots: vec![mount.clone()],
            supply: if list == IN_TRUNK {
                Supply::Trunk(i as u16)
            } else {
                Supply::Held(i as u16)
            },
            keep: Vec::new(),
        })
        .collect()
}

/// The paths of the turbo mounts of `manifold`, at `path`.
fn mounts_of(catalogue: &Catalogue, manifold: &Item, path: &[u8]) -> Vec<Path> {
    (manifold.def(catalogue).slots.iter().enumerate())
        .filter(|(_, slot)| slot.kind == Kind::Turbo)
        .map(|(i, _)| {
            let mut mount = path.to_vec();
            mount.push(i as u8);
            mount
        })
        .collect()
}

/// Works taking off what's in each of `slots`.
fn removes(slots: &[Path]) -> Vec<Work> {
    (slots.iter())
        .map(|slot| Work::Remove { slot: slot.clone() })
        .collect()
}

/// Whether the tree still makes a car with the part at `path` taken off (one lacking a
/// part it needs to run or drive does, as does one lacking a wheel, a spring or anything else).
fn still_a_car(bench: &Bench, path: &[u8]) -> bool {
    let mut after = bench.worn.clone();
    let Some((&last, holder)) = path.split_last() else {
        return false;
    };
    let Some(holder) = crate::fitting::item_mut(&mut after, holder) else {
        return false;
    };
    if let Some(place) = holder.slots.get_mut(usize::from(last)) {
        *place = None;
    }
    after.resolve(&bench.car.setup.build.catalogue).is_ok()
}
/// How much wider (or narrower) than the chassis' a subframe makes the track, if it does.
fn track_readout(ui: &mut egui::Ui, wider: f32) {
    if wider != 0.0 {
        let note = format!("{:+.0} mm, the wheels stand further out", wider * 1000.0);
        kit::info(ui, "Track", &note);
    }
}

/// What a subframe's linkage does, on a wheel of `radius`: its kind, roll centre and camber
/// gain (see `ArmGeometry::character`).
fn linkage_readout(ui: &mut egui::Ui, linkage: crate::physics::suspension::Linkage, radius: f32) {
    let geometry = crate::physics::suspension::ArmGeometry::of(linkage);
    let character = geometry.character(radius);
    kit::info(ui, "Suspension", linkage.name());
    kit::info(
        ui,
        "Roll centre",
        &format!("{:.0} mm over the road", character.roll_centre * 1000.0),
    );
    kit::info(
        ui,
        "Camber gain",
        &format!("{:.2}° per 10 mm of bump", character.camber_gain),
    );
}
#[cfg(test)]
mod tests {
    use super::*;

    /// The repo's shop `name` (`assets/shops.cfg`).
    fn named(name: &str) -> Shop {
        let shops = crate::shops::parse(crate::shops::LIST).unwrap();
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
            if def.absent || !fits_into(shop.kind, slot) || !shop.sells(&def.id) {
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
        let shops = crate::shops::parse(crate::shops::LIST).unwrap();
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
        let rows = tree_rows(&catalogue, &car, &open, &|_| false);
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
        let rows = tree_rows(&catalogue, &bare, &open, &|_| false);
        let row = rows.iter().find(|row| row.path == engine).unwrap();
        assert!(row.item.is_none());
        assert!(
            row.why
                .as_ref()
                .is_some_and(|(why, _)| why.contains("No engine"))
        );
    }
}
