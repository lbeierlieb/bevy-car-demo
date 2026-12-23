//! The car as it is, a row a slot: what's in it, what it lacks, and what the shop works on.

use super::*;
use crate::geometry::exhaust;
use crate::physics::engine::parts::Parts;

/// The id of the tree's row for the slot at `path` (kept as rows open and close above it).
pub(super) fn row_id(path: &[u8]) -> egui::Id {
    egui::Id::new(("fitting tree", path)).with("on")
}

/// Whether the part at `path` is open in the tree before the player opens or closes it:
/// the car itself, and the parts the slots at `shown` hang on (the engine's, what's
/// marked: so their rows are in view).
pub(super) fn open_at_first(shown: &[Path], path: &[u8]) -> bool {
    path.is_empty() || (shown.iter()).any(|to| to.len() > path.len() && to.starts_with(path))
}

/// The path of `target` (an item in `item`'s tree, by address), if it's there.
pub(super) fn path_to(item: &Item, target: &Item, path: &mut Path) -> bool {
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
pub(super) struct Lacks<'a> {
    /// The engine, if there's one (marks what it needs inside it).
    pub(super) block: Option<&'a Item>,
    /// The gearbox that doesn't bolt to the engine, the clutch and the shafts that don't go on it,
    /// and why.
    pub(super) misbolts: Vec<(&'a Item, String)>,
    /// Whether the engine turns any wheels.
    pub(super) driven: bool,
    /// The slots where the exhaust or the intake is open, and why.
    pub(super) open: Vec<(&'a crate::items::SlotDef, String)>,
    catalogue: &'a Catalogue,
}

/// What's said of a charge pipe off its joints.
pub(super) const CAME_OFF: &str = "It has come off its joints: no boost gets to the engine";

impl<'a> Lacks<'a> {
    /// Of `car`, which comes to `parts`.
    pub(super) fn of(catalogue: &'a Catalogue, car: &'a Item, parts: &Parts) -> Self {
        let holder = crate::items::powertrain(catalogue, car);
        let gearbox = drivetrain_misfit(catalogue, car).map(|why| (Kind::Gearbox, why));
        let clutch = crate::items::clutch_misfit(catalogue, car).map(|why| (Kind::Clutch, why));
        let shafts = crate::items::shafts(catalogue, car).into_iter();
        let shafts = shafts.zip(crate::items::shaft_misfits(catalogue, car));
        let misbolts = (gearbox.or(clutch).into_iter())
            .filter_map(|(kind, why)| Some((holder.find(catalogue, kind)?, why)))
            .chain(shafts.filter_map(|(shaft, why)| shaft.zip(why)))
            .collect();
        let slots = &car.def(catalogue).slots;
        let open = (crate::geometry::open_places(catalogue, car, parts).into_iter())
            .filter_map(|(slot, why)| Some((&slots[slot?], why)))
            .collect();
        Self {
            catalogue,
            open,
            block: car.find(catalogue, Kind::LongBlock),
            misbolts,
            driven: crate::items::driveline(catalogue, car).driven,
        }
    }

    /// Why the slot `slot` (holding `item`) matters to the car running or driving, if it
    /// does: something it lacks there, a gearbox that doesn't bolt. `inside` is what it's
    /// in: the engine, a wheel.
    pub(super) fn at(
        &self,
        slot: &crate::items::SlotDef,
        item: Option<&Item>,
        (in_engine, in_wheel, top): (bool, bool, bool),
    ) -> Option<(String, kit::Tone)> {
        use kit::Tone::{Alarm, Caution};
        if let Some((_, why)) = (self.open.iter()).find(|(open, _)| std::ptr::eq(*open, slot)) {
            return Some((why.clone(), Caution));
        }
        if let Some(item) = item {
            if crate::fitting::came_off(self.catalogue, item) {
                return Some((CAME_OFF.into(), Alarm));
            }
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
            Kind::Manifold => says(exhaust::OPEN_PORTS, Caution),
            _ if slot.required && in_engine => says("The engine can't run without it", Alarm),
            Kind::EnginePart(_) | Kind::Ecu if slot.required && top && self.block.is_some() => {
                says("The engine can't run without it", Alarm)
            }
            _ => None,
        }
    }
}

/// A row of the tree: a slot and what's in it.
pub(super) struct TreeRow<'a> {
    pub(super) path: Path,
    pub(super) depth: usize,
    pub(super) slot: &'a crate::items::SlotDef,
    pub(super) item: Option<&'a Item>,
    /// Whether there are slots below it (it opens and closes).
    pub(super) branches: bool,
    pub(super) why: Option<(String, kit::Tone)>,
    /// Whether something below it is marked (said on it while it's closed).
    pub(super) marked_below: bool,
}

/// The car's tree as it is, every slot a row (those of parts opened), with what's in it and
/// why it matters where it lacks something (`parts`: what it comes to).
pub(super) fn tree_rows<'a>(
    catalogue: &'a Catalogue,
    (car, parts): (&'a Item, &Parts),
    open: &dyn Fn(&[u8]) -> bool,
    hidden: &dyn Fn(&[u8]) -> bool,
) -> Vec<TreeRow<'a>> {
    let lacks = Lacks::of(catalogue, car, parts);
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
pub(super) fn hidden(catalogue: &Catalogue, car: &Item, path: &[u8]) -> bool {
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
pub(super) fn tree_screen(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    go: &mut Option<Screen>,
) {
    let catalogue = bench.catalogue;
    let car = bench.worn;
    let parts = &bench.car.setup.engine.parts;
    // With an engine subframe there's no rear bench (its place is the bay's); with the
    // engine in it, the car's empty front drive shafts go.
    let hidden = |path: &[u8]| hidden(catalogue, car, path);
    let engine = car.find(catalogue, Kind::LongBlock).and_then(|block| {
        let mut path = Vec::new();
        path_to(car, block, &mut path).then_some(path)
    });
    let opens_at = (bench.shop.kind.parts()).map_or(&[][..], |shop| &shop.opens_at);
    // The way to the engine and to what's marked open at first.
    let marked = tree_rows(catalogue, (car, parts), &|_| true, &hidden);
    let shown: Vec<Path> = (marked.into_iter())
        .filter(|row| (row.why.as_ref()).is_some_and(|(_, tone)| *tone != kit::Tone::Quiet))
        .map(|row| row.path)
        .chain(engine.clone())
        // What the shop's file says (a tire shop's work is the wheels, deep in the corners).
        .chain(
            (worked_on(catalogue, &bench.shop.kind, car, &[]).into_iter())
                .filter(|(_, slot, _)| opens_at.contains(&slot.craft))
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
    let rows = tree_rows(catalogue, (car, parts), &open, &hidden);
    kit::scoped(ui, "tree", |ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        tree_list(ui, fitter, bench, rows, &open, go);
    });
}

/// The tree's rows, and what pressing them does.
pub(super) fn tree_list(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    rows: Vec<TreeRow>,
    open: &dyn Fn(&[u8]) -> bool,
    go: &mut Option<Screen>,
) {
    let catalogue = bench.catalogue;
    let shop = &bench.shop.kind;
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
        let welded = row.slot.welded() && row.item.is_some() && !fits_into(shop, row.slot);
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
pub(super) fn car_screen(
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
    // What's made here, from the engine back.
    if bench.shop.kind.does(Job::Tubes) {
        kit::section(ui, "Made of tube, for this car");
        kit::scoped(ui, "tube", |ui| {
            let mut places = all_slots(catalogue, bench.worn);
            places.retain(|(_, slot, _)| of_tube(slot.kind) && fits_into(&bench.shop.kind, slot));
            places.sort_by_key(|(_, slot, _)| slot.kind != Kind::Manifold);
            for (path, slot, fitted) in places {
                let fitted = fitted_name(catalogue, fitted);
                if kit::submenu_with(ui, &slot.name, &fitted).clicked() {
                    *go = Some(Screen::Tubes(path));
                }
            }
        });
    }
    tree_screen(ui, fitter, bench, go);
    // Parts brought with slots this shop works on (an engine or long block at an engine
    // shop).
    if bench.shop.kind.does(Job::Engines) {
        let works_on = |item: &Item| !worked_on(catalogue, &bench.shop.kind, item, &[]).is_empty();
        let trunk = (bench.car.setup.cargo.iter().enumerate()).map(|(i, item)| (IN_TRUNK, i, item));
        let held = (bench.held.iter().enumerate()).map(|(i, item)| (HELD, i, item));
        let brought: Vec<_> = (trunk.chain(held))
            .filter(|(_, _, item)| works_on(item))
            .collect();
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
    if bench.shop.kind.does(Job::Wheels) {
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
    if let Some(shop) = bench.shop.kind.parts() {
        kit::note(ui, &shop.about);
    }
}
