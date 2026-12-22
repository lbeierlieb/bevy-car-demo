//! Swapping a factory engine into another car the way a player does at a car workshop, a
//! work after another on a `fitting::Bench`: the family's engine mounts, the engine whole,
//! a gearbox that bolts to it and the engine's own ECU. For the test that every swap drives
//! (`fitting::tests::every_swap_drives`) and the catalogue viewer's table (`viewer`).

use crate::catalogue::{Catalogue, Shared};
use crate::chassis::GearboxKind;
use crate::fitting::{Bench, Path, Supply, Work, choices, item_at, path_of};
use crate::items::{Craft, Does, Item, Kind};
use crate::shops::{Shop, ShopKind, Trades};
use crate::spec::CarSpec;

/// A swap made (`swapped`): the car, its gearbox's name, the new parts it took (ids, the
/// engine's its assembly's).
pub struct Swap {
    pub spec: CarSpec,
    pub gearbox: String,
    pub used: Vec<String>,
}

/// Why a swap isn't done, or doesn't drive.
pub struct Undone {
    pub why: String,
    /// Something's in something else's way.
    pub hits: bool,
    /// The car as far as it got, with the engine in it if that went in; with what hits, if that's
    /// why.
    pub car: Box<Item>,
}

/// A shop of `kind` that sells everything there is, standing for parts bought anywhere and
/// brought.
pub fn shop_of_everything(kind: ShopKind) -> Shop {
    Shop {
        kind,
        name: "The shop".into(),
        at: Default::default(),
        heading: 0.0,
        sells: vec!["*".into()],
    }
}

/// A car workshop that sells everything there is: the shop that brings swaps about, the one that
/// fits both whole engines and what goes with them.
fn workshop(catalogue: &Catalogue) -> Option<Shop> {
    let fits = |kind: &ShopKind| {
        let trades = kind.parts().map(|shop| &shop.trades);
        matches!(trades, Some(Trades::Fits(all))
            if [Craft::Engines, Craft::Drivetrain, Craft::Electronics].iter().all(|craft| all.contains(craft)))
    };
    ShopKind::all(catalogue).find(fits).map(shop_of_everything)
}

/// The engine mounts made for `car`'s own place for them and engines of `family` (their
/// place in the catalogue's `defs`), if there are any.
pub fn mounts_for(catalogue: &Catalogue, car: &Item, family: usize) -> Option<usize> {
    let path = path_of(catalogue, car, Kind::EngineMounts)?;
    let slot = crate::fitting::slot_at(catalogue, car, &path)?;
    (catalogue.defs.iter())
        .position(|def| def.does == Does::EngineMounts { family } && slot.takes(def))
}

/// The factory engine `code` sold whole (its place in the catalogue's `assemblies`).
pub fn whole_engine(catalogue: &Catalogue, code: &str) -> Option<usize> {
    let id = format!("engine.{}", code.to_lowercase());
    catalogue.assemblies.iter().position(|a| a.id == id)
}

/// `before` with the factory engine `code` swapped in at a car workshop selling everything
/// (standing for the parts bought and brought): the family's engine mounts unless the car
/// has them (then the car's gearbox stays where it bolts, `choices`' defaults), the engine,
/// the gearbox of `route`, and the engine's own stock ECU (the car's is locked to the old
/// engine). Route 0 is the gearbox the swap leaves, each further one another factory gearbox
/// of the kind the slot takes (the shell's, else the engine's bellhousing) that bolts, in
/// the catalogue's order. None past the last route; else the car, the gearbox's name and the
/// ids of the new parts it took, or why it doesn't drive.
pub fn swapped(
    catalogue: &Shared,
    before: &CarSpec,
    code: &str,
    route: usize,
) -> Option<Result<Swap, String>> {
    let done = swapped_if(catalogue, before, code, route, |_, _| None)?;
    Some(done.map_err(|undone| undone.why))
}

/// `swapped`, each work only done if `hits` finds nothing new in the way of anything, of the car
/// before it and after (else it says what is).
pub fn swapped_if(
    catalogue: &Shared,
    before: &CarSpec,
    code: &str,
    route: usize,
    hits: impl Fn(&Item, &Item) -> Option<String>,
) -> Option<Result<Swap, Undone>> {
    // What hit, and the car with it.
    let mut hit: Option<Item> = None;
    let workshop = workshop(catalogue)?;
    let mut spec = before.clone();
    let mut held = Vec::new();
    let mut used = Vec::new();
    let own = |kind: Kind| {
        (catalogue.defs[before.car.def].slots.iter())
            .position(|slot| slot.kind == kind)
            .map(|at| at as u8)
    };
    let fit = |slot: Path, part: &str, used: &mut Vec<String>| {
        used.push(part.to_string());
        let def = crate::items::by_id(catalogue, part).ok_or_else(|| format!("There's no {part}"));
        Ok::<_, String>(Work::Fit {
            slots: vec![slot],
            supply: Supply::Part {
                def: def? as u16,
                variant: 0,
                paint: 0,
            },
            keep: Vec::new(),
        })
    };
    let mut work = |spec: &mut CarSpec, work: Work| {
        let mut bench = Bench::new(catalogue, &workshop, spec, &held);
        bench.work(&work)?;
        let done = bench.finish()?;
        if !done.thrown.is_empty() {
            return Err(format!("thrown away: {:?}", done.thrown));
        }
        if let Some(why) = hits(&spec.car, &done.spec.car) {
            hit = Some(done.spec.car);
            return Err(why);
        }
        (*spec, held) = (done.spec, done.held);
        Ok::<_, String>(())
    };
    let made = (|| {
        let (family, _) = catalogue
            .find_engine(code)
            .ok_or_else(|| format!("There's no engine {code}"))?;
        let at = path_of(catalogue, &spec.car, Kind::EngineMounts)
            .ok_or("There's no place for engine mounts")?;
        let mounts = mounts_for(catalogue, &spec.car, family).ok_or_else(|| {
            let family = &catalogue.families[family].name;
            format!("No engine mounts are made for the {family} in it")
        })?;
        if item_at(&spec.car, &at).is_none_or(|item| item.def != mounts) {
            let mounts = fit(at.clone(), &catalogue.defs[mounts].id, &mut used)?;
            work(&mut spec, mounts)?;
        }
        let a = whole_engine(catalogue, code).ok_or("The engine isn't sold whole")?;
        let assembly = &catalogue.assemblies[a];
        let engine_at = [at.as_slice(), &[0]].concat();
        let keep = choices(
            catalogue,
            &spec.car,
            &engine_at,
            &assembly.item,
            &workshop.kind,
        );
        let swap = Work::Fit {
            slots: vec![engine_at.clone()],
            supply: Supply::Assembly(a as u16),
            keep: (keep.iter().filter(|(_, kept)| *kept))
                .map(|(slot, _)| *slot)
                .collect(),
        };
        used.push(assembly.id.clone());
        work(&mut spec, swap)?;
        Ok((engine_at, family))
    })();
    let (engine_at, family) = match made {
        Ok(at) => at,
        Err(why) => {
            return (route == 0).then(|| {
                Err(Undone {
                    why,
                    hits: hit.is_some(),
                    car: Box::new(hit.unwrap_or(spec.car)),
                })
            });
        }
    };
    // The gearbox's slot and the kind it takes, and what's in it.
    let (slot, kind) = match own(Kind::Gearbox) {
        Some(slot) => {
            let made = catalogue.chassis[before.build.chassis].gearbox;
            (vec![slot], catalogue.gearboxes[made].kind)
        }
        None => {
            let block = item_at(&spec.car, &engine_at)?;
            let bellhousing = path_of(catalogue, block, Kind::Gearbox)?;
            (
                [engine_at.as_slice(), &bellhousing].concat(),
                GearboxKind::Transverse,
            )
        }
    };
    let there = item_at(&spec.car, &slot).map(|item| item.def);
    let others: Vec<usize> = (0..catalogue.gearboxes.len())
        .filter(|&g| catalogue.gearboxes[g].kind == kind)
        .filter(|&g| catalogue.bolts(g, family))
        .filter(|&g| (catalogue.defs.iter()).any(|def| def.does == Does::Gearbox(g)))
        .filter(|&g| there.is_none_or(|def| catalogue.defs[def].does != Does::Gearbox(g)))
        .collect();
    let gearbox = match route {
        0 => None,
        n => Some(*others.get(n - 1)?),
    };
    let geared = (|| {
        if let Some(def) =
            gearbox.and_then(|g| (catalogue.defs.iter()).find(|def| def.does == Does::Gearbox(g)))
        {
            let gearbox_on = fit(slot.clone(), &def.id, &mut used)?;
            work(&mut spec, gearbox_on)?;
            // A new gearbox comes bare: its own differential where none moved over.
            let gearbox = item_at(&spec.car, &slot).ok_or("The gearbox isn't there")?;
            let empty = (def.slots.iter().zip(&gearbox.slots))
                .position(|(hole, item)| hole.kind == Kind::Differential && item.is_none());
            if let Some(at) = empty
                && let Some(part) = &def.slots[at].stock
            {
                let part = fit([slot.as_slice(), &[at as u8]].concat(), part, &mut used)?;
                work(&mut spec, part)?;
            }
        }
        // A clutch that goes on the gearbox, and shafts that go into it, where the car's don't.
        for set in crate::fitting::drive_set(catalogue, &workshop, &spec.car).0 {
            if let Work::Fit {
                supply: Supply::Part { def, .. },
                ..
            } = set
            {
                used.push(catalogue.defs[usize::from(def)].id.clone());
            }
            work(&mut spec, set)?;
        }
        let ecu = own(Kind::Ecu).ok_or("There's no place for an ECU")?;
        let own_ecu = fit(
            vec![ecu],
            &format!("ecu.{}", code.to_lowercase()),
            &mut used,
        )?;
        work(&mut spec, own_ecu)?;
        let line = crate::items::driveline(catalogue, &spec.car);
        if !line.driven {
            return Err(line.problem.unwrap_or_default());
        }
        if let Some(why) = crate::items::drivetrain_misfit(catalogue, &spec.car) {
            return Err(why);
        }
        if !spec.parts.runs() {
            return Err("the engine doesn't run".to_string());
        }
        Ok(())
    })();
    Some(match geared {
        Ok(()) => {
            let gearbox = spec.build.gearbox().name.clone();
            Ok(Swap {
                spec,
                gearbox,
                used,
            })
        }
        Err(why) => Err(Undone {
            why,
            hits: hit.is_some(),
            car: Box::new(hit.unwrap_or(spec.car)),
        }),
    })
}
