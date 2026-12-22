//! What parts do, in rows, and what goes on together with them (a caliper's disc, a damper's
//! spring).

use super::*;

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
