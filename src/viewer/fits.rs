//! What fits where, as the shops have it today: every part tried in every place for its
//! kind on every factory car, every engine part on every factory engine, and every factory
//! engine swapped into every car. All of it is done on a shop's bench (`fitting::Bench`,
//! what the server fits parts with) by a shop that sells everything, then checked for what hits
//! what (`geometry::fit`, as the server does), and what those say is what's shown: there are no
//! rules here.
//!
//! It takes seconds, so it's worked out once for each catalogue read, on threads (`all`).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::car::CarSetup;
use crate::catalogue::{Catalogue, Shared};
use crate::fitting::{self, Bench, Path, Supply, Work};
use crate::geometry::fit::{self, Hit};
use crate::items::{self, Item, Kind, Size};
use crate::shops::{Shop, ShopKind};
use crate::spec::CarSpec;
use crate::swaps;

/// What came of trying a part in a place.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    /// It goes on, and the car runs and drives.
    Goes,
    /// It goes on, but the car doesn't run or drive as it is then (what else it needs).
    But(String),
    /// It's made to go there, but it hits something in this car: the shop refuses it.
    Hits(String),
    /// The shop refuses it, and says why.
    No(String),
}

/// What's tried: a part of the catalogue's (`defs`) or a whole engine (`assemblies`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ware {
    Part(usize),
    Engine(usize),
}

impl Ware {
    pub fn id(self, catalogue: &Catalogue) -> &str {
        match self {
            Ware::Part(def) => &catalogue.defs[def].id,
            Ware::Engine(a) => &catalogue.assemblies[a].id,
        }
    }

    pub fn name(self, catalogue: &Catalogue) -> &str {
        match self {
            Ware::Part(def) => &catalogue.defs[def].name,
            Ware::Engine(a) => &catalogue.assemblies[a].name,
        }
    }
}

/// A place on a car or an engine, and what goes there.
#[derive(Clone, Debug)]
pub struct Place {
    /// The slots to it, a pair's or every corner's of an axle together (they're fitted at
    /// once).
    pub paths: Vec<Path>,
    /// What it's called: the slot's name, with `each side` for a pair.
    pub name: String,
    pub kind: Kind,
    pub mount: Option<String>,
    pub required: bool,
    /// What's there is welded in for good.
    pub welded: bool,
    /// What the factory has there, and its size (its place among the part's variants).
    pub fitted: Option<(usize, usize)>,
    /// Whether anything's made for it: of its kind, on its mount.
    pub made: bool,
    /// Everything of its kind there is (but the parts standing for nothing), each with what
    /// came of it for each of its sizes, in the catalogue's order.
    pub tries: Vec<(Ware, Vec<Outcome>)>,
}

/// A factory engine swapped into a car (its base trim).
#[derive(Clone, Debug, PartialEq)]
pub enum Swap {
    /// The factory builds it so.
    Factory,
    /// It drives with these new parts (ids), and this gearbox.
    Drives { needs: Vec<String>, gearbox: String },
    /// It's mounted, but hits something: the shop refuses it.
    Hits(String),
    /// The engine or its mounts don't go in (`mounted` false), or it's in and nothing drives
    /// it.
    No { mounted: bool, why: String },
}

/// Where one of `Place::tries` is: on a trim or on an engine, which, the place among its
/// places, the try among the place's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct At {
    pub on_car: bool,
    pub whole: usize,
    pub place: usize,
    pub tried: usize,
}

/// All of it.
#[derive(Clone, Debug, Default)]
pub struct Fits {
    /// Each trim's places, the engine's own left out (they're `engines`').
    pub cars: Vec<Vec<Place>>,
    /// Each factory engine's (the catalogue's `assemblies`).
    pub engines: Vec<Vec<Place>>,
    /// Each factory engine in each chassis: `swaps[engine][chassis]`.
    pub swaps: Vec<Vec<Swap>>,
    /// Each car with each engine in it, as far as the swap got (none that isn't mounted).
    pub swapped: Vec<Vec<Option<Item>>>,
    /// Where each part was tried.
    pub tried: BTreeMap<Ware, Vec<At>>,
}

impl Fits {
    /// The place `at` says, and what came of each size there.
    pub fn at(&self, at: At) -> (&Place, &[Outcome]) {
        let wholes = if at.on_car { &self.cars } else { &self.engines };
        let place = &wholes[at.whole][at.place];
        (place, &place.tries[at.tried].1)
    }

    fn index(&mut self) {
        for (on_car, wholes) in [(true, &self.cars), (false, &self.engines)] {
            for (whole, places) in wholes.iter().enumerate() {
                for (p, place) in places.iter().enumerate() {
                    for (tried, (ware, _)) in place.tries.iter().enumerate() {
                        let at = At {
                            on_car,
                            whole,
                            place: p,
                            tried,
                        };
                        self.tried.entry(*ware).or_default().push(at);
                    }
                }
            }
        }
    }
}

/// The shops whose work the bench does, one of each kind that fits parts.
struct Shops([Shop; 4]);

impl Shops {
    fn new() -> Self {
        Self(
            [
                ShopKind::Car,
                ShopKind::Tire,
                ShopKind::Engine,
                ShopKind::Chassis,
            ]
            .map(swaps::shop_of_everything),
        )
    }

    /// The one that fits parts into `slot`.
    fn of(&self, slot: &items::SlotDef) -> Option<&Shop> {
        (self.0.iter()).find(|shop| fitting::fits_into(shop.kind, slot))
    }
}

/// Everything for `catalogue`, on as many threads as there are (but one, for the picture);
/// `progress` is told how many of how many jobs are done.
pub fn all(catalogue: &Shared, progress: impl Fn(usize, usize) + Sync) -> Fits {
    enum Job {
        Car(usize),
        Engine(usize),
        Swap(usize, usize),
    }
    enum Done {
        Car(usize, Vec<Place>),
        Engine(usize, Vec<Place>),
        Swap(usize, usize, Box<(Swap, Option<Item>)>),
    }
    let (cars, engines) = (catalogue.trims.len(), catalogue.assemblies.len());
    let chassis = catalogue.chassis.len();
    let jobs: Vec<Job> = (0..cars)
        .map(Job::Car)
        .chain((0..engines).map(Job::Engine))
        .chain((0..engines).flat_map(|e| (0..chassis).map(move |c| Job::Swap(e, c))))
        .collect();
    let (next, finished) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let done = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .saturating_sub(1)
        .clamp(1, 8);
    let shops = Shops::new();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let made = match *job {
                        Job::Car(t) => Done::Car(t, car(catalogue, &shops, t)),
                        Job::Engine(e) => Done::Engine(e, engine(catalogue, &shops, e)),
                        Job::Swap(e, c) => Done::Swap(e, c, Box::new(swap(catalogue, e, c))),
                    };
                    done.lock().unwrap_or_else(|e| e.into_inner()).push(made);
                    progress(finished.fetch_add(1, Ordering::Relaxed) + 1, jobs.len());
                }
            });
        }
    });
    let mut fits = Fits {
        cars: vec![Vec::new(); cars],
        engines: vec![Vec::new(); engines],
        swaps: vec![vec![Swap::Factory; chassis]; engines],
        swapped: vec![vec![None; chassis]; engines],
        tried: BTreeMap::new(),
    };
    for made in done.into_inner().unwrap_or_else(|e| e.into_inner()) {
        match made {
            Done::Car(t, places) => fits.cars[t] = places,
            Done::Engine(e, places) => fits.engines[e] = places,
            Done::Swap(e, c, made) => (fits.swaps[e][c], fits.swapped[e][c]) = *made,
        }
    }
    fits.index();
    fits
}

/// The code of the factory engine `engine` (in `assemblies`).
pub fn code_of(catalogue: &Catalogue, engine: usize) -> Option<&str> {
    match catalogue.assemblies[engine].item.def(catalogue).does {
        items::Does::Block { family, version } => {
            Some(&catalogue.families[family].versions[version].code)
        }
        _ => None,
    }
}

/// A trim that has the factory engine `engine`, if one has.
pub fn trim_with(catalogue: &Catalogue, engine: usize) -> Option<usize> {
    let block = catalogue.assemblies[engine].item.def;
    let has = |car: &Item| {
        (car.find(catalogue, Kind::LongBlock)).is_some_and(|fitted| fitted.def == block)
    };
    catalogue.trims.iter().position(|trim| has(&trim.car))
}

/// What `after` has in the way of anything that `before` didn't, as a shop says it.
fn hits(catalogue: &Catalogue, before: &Item, after: &Item) -> Option<String> {
    let had = fit::check(catalogue, before);
    fit::line(&fit::new_hits(&had, &fit::check(catalogue, after)))
}

/// The factory engine `engine` in `chassis`' base trim, and the car with it in.
fn swap(catalogue: &Shared, engine: usize, chassis: usize) -> (Swap, Option<Item>) {
    let block = catalogue.assemblies[engine].item.def;
    let factory = (items::trims_of(catalogue, chassis).iter())
        .filter_map(|trim| trim.car.find(catalogue, Kind::LongBlock))
        .any(|fitted| fitted.def == block);
    if factory {
        return (Swap::Factory, None);
    }
    let no = |mounted: bool, why: String| (Swap::No { mounted, why }, None);
    let (Some(code), Some(base)) = (
        code_of(catalogue, engine),
        items::base_trim(catalogue, chassis),
    ) else {
        return no(false, "it's no engine, or there's no such car".into());
    };
    let Some((family, _)) = catalogue.find_engine(code) else {
        return no(false, format!("there's no engine {code}"));
    };
    if swaps::mounts_for(catalogue, &base.car, family).is_none() {
        // Nobody makes mounts for it: that the bay is too small says more, if it is.
        let made = &catalogue.chassis[chassis];
        return no(
            false,
            match made.fit(catalogue, family) {
                Err(misfit) => misfit.0,
                Ok(_) => format!(
                    "no engine mounts are made for the {} in it",
                    catalogue.families[family].name
                ),
            },
        );
    }
    let Some(setup) = CarSetup::of_trim(catalogue, &base.id) else {
        return no(false, "the car it goes into isn't one".into());
    };
    let before = CarSpec::of(&setup);
    let mut first = None;
    let check = |before: &Item, after: &Item| hits(catalogue, before, after);
    for route in 0.. {
        match swaps::swapped_if(catalogue, &before, code, route, check) {
            None => break,
            Some(Ok(swap)) => {
                let drives = Swap::Drives {
                    needs: swap.used,
                    gearbox: swap.gearbox,
                };
                return (drives, Some(swap.spec.car));
            }
            Some(Err(not)) => _ = first.get_or_insert(not),
        }
    }
    first.map_or_else(
        || no(true, String::new()),
        |swaps::Undone { why, hits, car }| {
            let swap = match hits {
                true => Swap::Hits(why),
                false => Swap::No { mounted: true, why },
            };
            (swap, Some(*car))
        },
    )
}

/// A slot in a tree: its path, and what's in it.
type Slot<'a> = (Path, &'a items::SlotDef, Option<&'a Item>);

/// Every slot in `item`'s tree below it (`at`: its path), but the insides of what `leave`
/// says.
fn slots<'a>(
    catalogue: &'a Catalogue,
    item: &'a Item,
    at: &[u8],
    leave: &dyn Fn(&items::SlotDef) -> bool,
    out: &mut Vec<Slot<'a>>,
) {
    let def = item.def(catalogue);
    for (i, (slot, fitted)) in def.slots.iter().zip(&item.slots).enumerate() {
        if leave(slot) {
            continue;
        }
        let path = [at, &[i as u8]].concat();
        // (A wheel is no part anyone makes: its rim and its tire are.)
        if slot.kind != Kind::Wheel {
            out.push((path.clone(), slot, fitted.as_ref()));
        }
        if let Some(fitted) = fitted {
            slots(catalogue, fitted, &path, leave, out);
        }
    }
}

/// `name` of one of a pair without its side ("Wheel, front left": "Wheel, front"), if it
/// has one.
pub fn sideless(name: &str) -> Option<String> {
    for side in ["left", "right"] {
        if let Some(name) = name.strip_suffix(&format!(" {side}")) {
            return Some(name.trim_end_matches(',').into());
        }
        let start = format!("{}{} ", side[..1].to_uppercase(), &side[1..]);
        if let Some(name) = name.strip_prefix(&start) {
            let mut letters = name.chars();
            let first = letters.next()?;
            return Some(first.to_uppercase().chain(letters).collect());
        }
    }
    None
}

/// `all` as places: a pair's together (alike but for the side, on the same part or on the
/// two of a pair), the same turbo's mounts too.
fn places(catalogue: &Catalogue, root: &Item, all: &[Slot]) -> Vec<Place> {
    // What a slot is called with everything it's on, sides left out: pairs are alike.
    let called = |path: &[u8]| -> (String, bool) {
        let mut sided = false;
        let names = (1..=path.len())
            .filter_map(|n| fitting::slot_at(catalogue, root, &path[..n]))
            .map(|slot| match sideless(&slot.name) {
                Some(name) => {
                    sided = true;
                    name
                }
                None => slot.name.clone(),
            })
            .collect::<Vec<_>>();
        (names.join(" / "), sided)
    };
    let mut out: Vec<(String, Place)> = Vec::new();
    for (path, slot, fitted) in all {
        let (called, sided) = called(path);
        let same = out.iter_mut().find(|(other, place)| {
            *other == called
                && place.kind == slot.kind
                && place.mount == slot.mount
                && (sided || slot.kind == Kind::Turbo)
        });
        if let Some((_, place)) = same {
            place.paths.push(path.clone());
            continue;
        }
        // A corner's hub, brake, rim and tire say which axle's they are, as the knuckle they're on does.
        let mut name = sideless(&slot.name).unwrap_or_else(|| slot.name.clone());
        if matches!(
            slot.kind,
            Kind::Hub | Kind::Rim | Kind::Tire | Kind::Caliper | Kind::Disc | Kind::Pads
        ) {
            let knuckle = called.split(" / ").next().unwrap_or_default();
            let axle = knuckle.rsplit(' ').next().unwrap_or_default();
            name = format!("{name}, {axle}");
        }
        let place = Place {
            paths: vec![path.clone()],
            name,
            kind: slot.kind,
            mount: slot.mount.clone(),
            required: slot.required,
            welded: slot.welded(),
            fitted: fitted
                .filter(|item| !item.def(catalogue).absent)
                .map(|item| (item.def, item.variant)),
            made: (catalogue.defs.iter()).any(|def| !def.absent && slot.takes(def)),
            tries: Vec::new(),
        };
        out.push((called, place));
    }
    (out.into_iter().map(|(_, place)| place))
        .map(|mut place| {
            if place.paths.len() > 1 {
                place.name += ", each";
            }
            place
        })
        .collect()
}

/// What goes where on the trim `trim`: every place but the engine's own. A gearbox bolted to
/// it is the car's to say (whether it drives the wheels); an engine whose gearbox hangs on
/// the shell has its own place for one left out.
fn car(catalogue: &Shared, shops: &Shops, trim: usize) -> Vec<Place> {
    let trim = &catalogue.trims[trim];
    let Some(setup) = CarSetup::of_trim(catalogue, &trim.id) else {
        return Vec::new();
    };
    let spec = CarSpec::of(&setup);
    let mut found = Vec::new();
    let engines = |slot: &items::SlotDef| {
        matches!(
            slot.kind,
            Kind::Head | Kind::Manifold | Kind::EnginePart(_) | Kind::Clutch
        )
    };
    // (The exhaust, the cooling and the intercooler are the shell's own.)
    let shell = |slot: &items::SlotDef| {
        engines(slot) && !(spec.car.def(catalogue).slots.iter()).any(|own| own == slot)
    };
    slots(catalogue, &spec.car, &[], &shell, &mut found);
    found.retain(|(path, slot, fitted)| {
        slot.kind != Kind::Gearbox || path.len() == 1 || fitted.is_some()
    });
    let mut places = places(catalogue, &spec.car, &found);
    for place in &mut places {
        place.tries = tries(catalogue, shops, &spec, place);
    }
    places
}

/// What goes where on the factory engine `engine`: tried in a car the factory puts it in.
fn engine(catalogue: &Shared, shops: &Shops, engine: usize) -> Vec<Place> {
    let setup = trim_with(catalogue, engine)
        .and_then(|trim| CarSetup::of_trim(catalogue, &catalogue.trims[trim].id));
    let Some(spec) = setup.as_ref().map(CarSpec::of) else {
        return Vec::new();
    };
    let Some(at) = fitting::path_of(catalogue, &spec.car, Kind::LongBlock) else {
        return Vec::new();
    };
    let Some(block) = fitting::item_at(&spec.car, &at) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let gearbox = |slot: &items::SlotDef| slot.kind == Kind::Gearbox;
    slots(catalogue, block, &at, &gearbox, &mut found);
    let mut places = places(catalogue, &spec.car, &found);
    for place in &mut places {
        place.tries = tries(catalogue, shops, &spec, place);
    }
    places
}

/// Everything of `place`'s kind tried there on `spec`.
fn tries(
    catalogue: &Shared,
    shops: &Shops,
    spec: &CarSpec,
    place: &Place,
) -> Vec<(Ware, Vec<Outcome>)> {
    let Some(slot) = fitting::slot_at(catalogue, &spec.car, &place.paths[0]) else {
        return Vec::new();
    };
    let Some(shop) = shops.of(slot) else {
        return Vec::new();
    };
    let part = |def: usize, variant: usize| Supply::Part {
        def: def as u16,
        variant: variant as u16,
        paint: fitting::new_paints(catalogue, &spec.car)
            .first()
            .map_or(0, |&paint| paint as u16),
    };
    let had = &fit::check(catalogue, &spec.car);
    let mut out = Vec::new();
    for (d, def) in catalogue.defs.iter().enumerate() {
        // (A bare block is no engine: whole ones are tried below.)
        if def.kind != place.kind || def.absent || def.kind == Kind::LongBlock {
            continue;
        }
        // (A block's variants are its bores, a new one's always the first; pistons' go with
        // the block's.)
        let sizes = def.variants.len().max(1);
        let outcomes = (0..sizes)
            .map(|variant| match place.kind {
                Kind::Rim | Kind::Tire => {
                    on_a_wheel(catalogue, shop, (spec, had), place, &part, (d, variant))
                }
                _ => fitted(catalogue, shop, (spec, had), &place.paths, part(d, variant)),
            })
            .collect();
        out.push((Ware::Part(d), outcomes));
    }
    for (a, assembly) in catalogue.assemblies.iter().enumerate() {
        if assembly.item.def(catalogue).kind == place.kind {
            let outcome = fitted(
                catalogue,
                shop,
                (spec, had),
                &place.paths,
                Supply::Assembly(a as u16),
            );
            out.push((Ware::Engine(a), vec![outcome]));
        }
    }
    out
}

/// `supply` fitted into every one of `paths` on `spec` at `shop`, as a player's game asks it
/// with nothing changed (`fitting::choices`' defaults for which gearbox stays); `had`: what hits
/// what in it before.
fn fitted(
    catalogue: &Shared,
    shop: &Shop,
    (spec, had): (&CarSpec, &[Hit]),
    paths: &[Path],
    supply: Supply,
) -> Outcome {
    let whole = match &supply {
        Supply::Assembly(a) => Some(&catalogue.assemblies[usize::from(*a)].item),
        _ => None,
    };
    let keep = whole.map_or(Vec::new(), |item| {
        (fitting::choices(catalogue, &spec.car, &paths[0], item, shop.kind).into_iter())
            .filter_map(|(place, kept)| kept.then_some(place))
            .collect()
    });
    let mut bench = Bench::new(catalogue, shop, spec, &[]);
    let work = Work::Fit {
        slots: paths.to_vec(),
        supply,
        keep,
    };
    let done = match bench.work(&work).and_then(|()| bench.finish()) {
        Ok(done) => done,
        Err(why) => return Outcome::No(why),
    };
    let car = &done.spec.car;
    if let Some(why) = fit::line(&fit::new_hits(had, &fit::check(catalogue, car))) {
        return Outcome::Hits(why);
    }
    if let Some(why) = items::engine_lacks(catalogue, car) {
        return Outcome::But(why);
    }
    let line = items::driveline(catalogue, car);
    match line.problem {
        Some(why) => Outcome::But(why),
        None if !line.driven => Outcome::But("Nothing drives the wheels".into()),
        None => Outcome::Goes,
    }
}

/// A rim or a tire (`part`, a definition and its size) on the wheel `place` is on: with the
/// tire or rim that's there, else the wheel made anew with any other there is that goes
/// with it (a rim of another size needs other tires).
fn on_a_wheel(
    catalogue: &Shared,
    shop: &Shop,
    car: (&CarSpec, &[Hit]),
    place: &Place,
    supply: &dyn Fn(usize, usize) -> Supply,
    (def, variant): (usize, usize),
) -> Outcome {
    let paths = &place.paths;
    let first = fitted(catalogue, shop, car, paths, supply(def, variant));
    if matches!(first, Outcome::Goes | Outcome::But(_)) {
        return first;
    }
    let size = |def: usize, variant: usize| {
        (catalogue.defs[def].variants.get(variant)).map(|variant| variant.size)
    };
    let Some(own) = size(def, variant) else {
        return first;
    };
    // The wheels these are on.
    let wheels: Vec<Path> = (paths.iter())
        .map(|path| path[..path.len().saturating_sub(1)].to_vec())
        .collect();
    // The other half in every size that goes with it: the shop's reason for the last one,
    // where none does.
    let mut last = None;
    for (d, other) in catalogue.defs.iter().enumerate() {
        for v in 0..other.variants.len() {
            let (rim, tire) = match (own, size(d, v)) {
                (Size::Rim(rim), Some(Size::Tire(tire))) => ((rim, (def, variant)), (tire, (d, v))),
                (Size::Tire(tire), Some(Size::Rim(rim))) => ((rim, (d, v)), (tire, (def, variant))),
                _ => continue,
            };
            if !tire.0.fits(&rim.0) {
                continue;
            }
            let wheel = Supply::Wheel(
                Box::new(supply(rim.1.0, rim.1.1)),
                Box::new(supply(tire.1.0, tire.1.1)),
            );
            match fitted(catalogue, shop, car, &wheels, wheel) {
                refused @ (Outcome::No(_) | Outcome::Hits(_)) => last = Some(refused),
                goes => return goes,
            }
        }
    }
    last.unwrap_or(first)
}

/// How each part is used by the factory: the trims (their places in `trims`) and the engines
/// (in `assemblies`) with it, and in which sizes.
#[derive(Clone, Debug, Default)]
pub struct Uses {
    pub trims: BTreeMap<usize, Vec<usize>>,
    pub engines: BTreeMap<usize, Vec<usize>>,
}

/// Every part's uses, by its place in `defs`.
pub fn uses(catalogue: &Catalogue) -> Vec<Uses> {
    let mut uses = vec![Uses::default(); catalogue.defs.len()];
    let add = |sizes: &mut Vec<usize>, variant: usize| {
        if !sizes.contains(&variant) {
            sizes.push(variant);
        }
    };
    for (t, trim) in catalogue.trims.iter().enumerate() {
        for item in trim.car.all() {
            add(uses[item.def].trims.entry(t).or_default(), item.variant);
        }
    }
    for (e, assembly) in catalogue.assemblies.iter().enumerate() {
        for item in assembly.item.all() {
            add(uses[item.def].engines.entry(e).or_default(), item.variant);
        }
    }
    uses
}
