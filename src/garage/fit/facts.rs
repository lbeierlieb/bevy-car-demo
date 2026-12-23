//! What parts do, in rows, and what goes on together with them (a caliper's disc, a damper's
//! spring).

use super::*;
use crate::physics::exhaust::Stage;

/// Whether `steers` turn the wheels further than `chassis`' own knuckles do.
pub(super) fn more_lock(chassis: &crate::chassis::Chassis, steers: &crate::items::Steers) -> bool {
    steers.lock > chassis.max_steer + 1e-3
}

/// How far the wheel at `path` would stand out (or in) of where it is now, for people.
pub(super) fn moves_out(ui: &mut egui::Ui, bench: &Bench, path: &Path, out: f32) {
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
pub(super) fn facts_of(ui: &mut egui::Ui, bench: &Bench, def: usize, variant: usize) {
    let mut item = Item::new(bench.catalogue, def, 0);
    item.variant = variant;
    for (what, value) in crate::owned::facts(bench.catalogue, &item) {
        kit::info(ui, what, &value);
    }
}

/// How high the car is over an axle, on its springs.
pub(super) const STANDS: [&str; 2] = ["Front stands", "Rear stands"];

/// The figures of the spring or damper `(def, variant)`, how high the car stands with it at `place`,
/// and why it doesn't go with what's there, if it doesn't.
pub(super) fn spring_rows(
    ui: &mut egui::Ui,
    bench: &Bench,
    (def, variant): (usize, usize),
    place: &Place,
) {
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

/// The works that put springs on with the damper `damper` in `slots` of `car` where it doesn't take
/// those there (a coilover's body and a car's own springs), and what they are, for people. Of the
/// springs `offered` for a place (whether it's the only one), those the car stands nearest to its
/// height now on.
pub(super) fn spring_set(
    setup: &crate::car::CarSetup,
    slots: &[Path],
    damper: &Item,
    offered: &dyn Fn(u8, bool) -> Vec<(Supply, Item)>,
) -> SpringSet {
    let (catalogue, car) = (&setup.build.catalogue, &setup.car);
    let Does::Damper(made) = damper.def(catalogue).does else {
        return None;
    };
    let goes = |spring: &Item| match &spring.def(catalogue).does {
        Does::Spring {
            made: spring,
            coilover,
        } => made.misfit(spring, *coilover).is_none(),
        _ => false,
    };
    let springs: Vec<u8> = (car.def(catalogue).slots.iter().zip(0..))
        .filter(|(slot, _)| slot.kind == Kind::Spring)
        .map(|(_, at)| at)
        .collect();
    let (mut works, mut names) = (Vec::new(), Vec::new());
    for axle in 0..2 {
        // The dampers' places of it, and the springs' beside them.
        let here: Vec<(&Path, u8)> = (slots.iter())
            .filter_map(|path| Some((path, crate::items::corner_of(catalogue, car, path)?)))
            .filter(|(_, corner)| corner / 2 == axle)
            .map(|(path, corner)| (path, springs[corner]))
            .collect();
        let there = |at: u8| car.slots[usize::from(at)].as_ref();
        if here.iter().all(|&(_, at)| there(at).is_some_and(goes)) {
            continue;
        }
        let off = |spring: &Item| {
            let mut car = car.clone();
            for &(path, at) in &here {
                let (&last, holder) = path.split_last()?;
                let holder = crate::fitting::item_mut(&mut car, holder)?;
                holder.slots[usize::from(last)] = Some(damper.clone());
                car.slots[usize::from(at)] = Some(spring.clone());
            }
            let then = crate::car::CarSetup::looked_at(catalogue, &car, &[])?;
            let front = axle == 0;
            Some((then.axle(front).stands - setup.axle(front).stands).abs())
        };
        let (supply, spring, _) = (offered(here[0].1, here.len() == 1).into_iter())
            .filter(|(_, spring)| goes(spring))
            .filter_map(|(supply, spring)| {
                let off = off(&spring)?;
                Some((supply, spring, off))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))?;
        names.push(match supply.is_new() {
            true => format!("new {}", name(catalogue, &spring)),
            false => format!("the {} brought", worn_name(catalogue, &spring)),
        });
        works.push(Work::Fit {
            slots: here.iter().map(|&(_, at)| vec![at]).collect(),
            supply,
            keep: Vec::new(),
        });
    }
    names.dedup();
    (!works.is_empty()).then(|| (works, names.join(" and ")))
}

/// The springs for the car's slot `at`: those sold here, in every size, and for a single one
/// (`one`) those brought.
pub(super) fn spring_offers(bench: &Bench, at: u8, one: bool) -> Vec<(Supply, Item)> {
    let catalogue = bench.catalogue;
    let new = (bench.wares_for(&[at]).into_iter()).flat_map(|ware| match ware {
        Supply::Part { def, paint, .. } => sizes(bench, &vec![at], usize::from(def))
            .into_iter()
            .map(|variant| Supply::Part {
                def,
                variant: variant as u16,
                paint,
            })
            .collect(),
        _ => Vec::new(),
    });
    let trunk = (0..bench.car.setup.cargo.len()).map(|i| Supply::Trunk(i as u16));
    let held = (0..bench.held.len()).map(|i| Supply::Held(i as u16));
    let slot = &bench.worn.def(catalogue).slots[usize::from(at)];
    (new.chain(trunk.chain(held).filter(|_| one)))
        .filter_map(|supply| Some((supply.clone(), bench.part(&supply)?)))
        .filter(|(_, spring)| slot.takes(spring.def(catalogue)))
        .collect()
}

/// Of `works` that take parts brought, those from the end of their lists first, so that the others
/// stay where they are.
pub(super) fn in_order(works: &mut [Work]) {
    works.sort_by_key(|work| match work {
        Work::Fit {
            supply: Supply::Trunk(i) | Supply::Held(i),
            ..
        } => std::cmp::Reverse(Some(*i)),
        _ => std::cmp::Reverse(None),
    });
}

/// A hub's figures.
pub(super) fn hub_rows(
    ui: &mut egui::Ui,
    bench: &Bench,
    def: usize,
    hub: &crate::items::Hub,
    path: &Path,
) {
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
pub(super) fn brake_rows(
    ui: &mut egui::Ui,
    bench: &Bench,
    def: usize,
    place: &Place,
) -> Option<Vec<Work>> {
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
pub(super) fn brake_set(bench: &Bench, def: usize, at: &[Path]) -> Option<Vec<Work>> {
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
pub(super) fn brake_holds(ui: &mut egui::Ui, bench: &Bench, path: &Path) {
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
pub(super) fn rim_rows(ui: &mut egui::Ui, bench: &Bench, def: usize, variant: usize, path: &Path) {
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
pub(super) fn tire_rows(ui: &mut egui::Ui, bench: &Bench, def: usize, variant: usize, path: &Path) {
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

/// What an exhaust manifold is, from its definition: its primaries, how it gathers the
/// cylinders, what they end in and its turbo mounts.
pub(super) fn manifold_readouts(
    ui: &mut egui::Ui,
    catalogue: &Catalogue,
    def: &crate::items::PartDef,
) {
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
            "{:.0} mm, {:.0} mm wide inside{}",
            m.primary_length * 1000.0,
            m.primary_bore,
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
        (Collector::Open, _) => "the open air".to_string(),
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
pub(super) fn behind_mount(bench: &Bench, manifold: &[u8]) -> Option<String> {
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

/// How much wider (or narrower) than the chassis' a subframe makes the track, if it does.
pub(super) fn track_readout(ui: &mut egui::Ui, wider: f32) {
    if wider != 0.0 {
        let note = format!("{:+.0} mm, the wheels stand further out", wider * 1000.0);
        kit::info(ui, "Track", &note);
    }
}

/// What a subframe's linkage does, on a wheel of `radius`: its kind, roll centre and camber
/// gain (see `ArmGeometry::character`).
pub(super) fn linkage_readout(
    ui: &mut egui::Ui,
    linkage: crate::physics::suspension::Linkage,
    radius: f32,
) {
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

/// Whether parts of `kind` are the car's cooling.
pub(super) fn cools(kind: Kind) -> bool {
    use crate::catalogue::{INTERCOOLER, RADIATOR};
    matches!(kind, Kind::EnginePart(RADIATOR | INTERCOOLER) | Kind::Fans)
}

/// The rows of a radiator, its fans or an intercooler on the car: the air its openings let in, and
/// what its cooling does of it as `after` has it (against now, if that's another).
pub(super) fn cooling_rows(ui: &mut egui::Ui, bench: &Bench, kind: Kind, after: &Item) {
    use crate::catalogue::INTERCOOLER;
    let catalogue = bench.catalogue;
    let [now, then] = [bench.worn, after].map(|car| crate::items::cooling(catalogue, car));
    let (openings, parts) = (
        crate::items::openings(catalogue, after),
        crate::items::cooling_parts(catalogue, after),
    );
    let mut row = |what: &str, does: &dyn Fn(&crate::physics::cooling::InCar) -> String| {
        let (now, then) = (does(&now), does(&then));
        let text = match now == then {
            true => then,
            false => format!("{then}, now {now}"),
        };
        kit::info(ui, what, &text);
    };
    if kind == Kind::EnginePart(INTERCOOLER) {
        let Some(cooler) = parts.2 else { return };
        row("In this car", &|does| match does.intercooler {
            Some(cooler) => format!("cools by {:.0} %", cooler.effectiveness * 100.0),
            None => "none".into(),
        });
        let air = openings.of(cooler.layout);
        kit::info(ui, "Its openings", &format!("{air:.2} m²"));
        if air <= 0.0 {
            kit::warning(ui, "No opening of the car lets air to it.");
        }
        return;
    }
    // (The engine it's enough for.)
    let enough = |does: &crate::physics::cooling::InCar, speed: f32| {
        let power = does.keeps_cool(speed) / crate::dyno::rollers::HORSEPOWER;
        format!("about {:.0} hp", (power / 5.0).round() * 5.0)
    };
    row("Flat out at 100 km/h", &|does| {
        format!("keeps {} cool", enough(does, 100.0 / 3.6))
    });
    row("Standing", &|does| {
        format!("keeps {} cool", enough(does, 0.0))
    });
    kit::info(ui, "Openings", &format!("{:.2} m²", openings.front));
    if parts.0.is_some() && parts.1.is_none() {
        kit::warning(ui, "Without fans the engine overheats standing.");
    }
}

/// `cooling_rows` with the part `def` new at `path`.
pub(super) fn cooling_with(ui: &mut egui::Ui, bench: &Bench, def: usize, path: &Path) {
    facts_of(ui, bench, def, 0);
    let catalogue = bench.catalogue;
    let mut after = bench.worn.clone();
    let mut part = Item::new(catalogue, def, 0);
    let Some((&last, holder)) = path.split_last().filter(|_| !loose(path)) else {
        return;
    };
    let holder = crate::fitting::item_mut(&mut after, holder);
    let Some(place) = holder.and_then(|on| on.slots.get_mut(usize::from(last))) else {
        return;
    };
    // (The fans stay with the car.)
    if let Some(old) = place.take() {
        for (slot, fans) in part.slots.iter_mut().zip(old.slots) {
            *slot = slot.take().or(fans);
        }
    }
    *place = Some(part);
    cooling_rows(ui, bench, catalogue.defs[def].kind, &after);
    if let Some(why) = crate::items::cooling_misfit(catalogue, &after) {
        kit::warning(ui, &format!("{why}."));
    }
}

/// What the whole intake comes to in this car, on the screen of a part of it in `stage`'s place: where
/// its air comes from and what it all flows, or what's between the compressor and the throttle.
pub(super) fn intake_rows(ui: &mut egui::Ui, bench: &Bench, stage: Stage) {
    let Some(breath) = bench.car.setup.engine.parts.intake.as_ref() else {
        return;
    };
    if !stage.takes_air() {
        return;
    }
    if !stage.charged() {
        let from = match breath.bay {
            0.0 => "outside".to_string(),
            1.0 => "the engine bay, which is warmer".to_string(),
            share => format!("outside, {:.0} % the engine bay", 100.0 * share),
        };
        kit::info(ui, "Its air is from", &from);
        let flows = format!("as an open hole of {:.1} cm²", breath.area * 1e4);
        kit::info(ui, "The whole intake flows", &flows);
        let holds = format!("{:.1} l", breath.duct * 1e3);
        kit::info(ui, "Between filter and engine", &holds);
        return;
    }
    if let Some(charge) = breath.charge.as_ref().filter(|charge| charge.whole) {
        let holds = format!("{:.1} l to fill with boost", charge.volume * 1e3);
        kit::info(ui, "Up to the throttle", &holds);
        let flows = format!("as an open hole of {:.1} cm²", charge.pipes * 1e4);
        kit::info(ui, "Both pipes flow", &flows);
    }
}
