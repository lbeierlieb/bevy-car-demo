//! The parts list: what the shop sells that goes on the car, by group, then what's brought.

use super::*;

/// Whether two wares are the same part (sizes and paints aside).
pub(super) fn same_ware(a: &Supply, b: &Supply) -> bool {
    match (a, b) {
        (Supply::Made { def: a, .. }, Supply::Made { def: b, .. }) => a == b,
        (Supply::Part { def: a, .. }, Supply::Part { def: b, .. }) => a == b,
        (Supply::Assembly(a), Supply::Assembly(b)) => a == b,
        _ => false,
    }
}

/// The car's slots that `ware` goes into now at `shop` (one the shop sells for them and
/// works on, not a gearbox that would drive nothing there: `fitting::drives_nothing`).
pub(super) fn fits_now(catalogue: &Catalogue, shop: &Shop, car: &Item) -> Vec<(Supply, Vec<Path>)> {
    let mut out: Vec<(Supply, Vec<Path>)> = Vec::new();
    let tree = (car, &[][..], &[][..]);
    for (path, slot, _) in all_slots(catalogue, car) {
        if !lists_into(&shop.kind, slot) {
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

/// Where parts of each kind are listed in the parts list.
pub(super) fn group(kind: Kind) -> &'static str {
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
pub(super) const GROUPS: [&str; 8] = [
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
pub(super) struct Entry {
    pub(super) ware: Supply,
    pub(super) kind: Kind,
    /// The slots it goes into now.
    pub(super) fits: Vec<Path>,
    /// What it needs in first, if it doesn't go in now ("Needs K-series engine mounts"),
    /// and that part if the shop sells it and fits it now.
    pub(super) needs: Option<(String, Option<Supply>)>,
}

/// What `shop` sells (single parts and assemblies, wheels aside), as wares.
pub(super) fn sold(catalogue: &Catalogue, shop: &Shop) -> Vec<Supply> {
    let parts = (catalogue.defs.iter().enumerate())
        .filter(|(_, def)| {
            !def.absent
                && !def.made()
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
pub(super) fn parts_list(catalogue: &Catalogue, shop: &Shop, car: &Item) -> Vec<Entry> {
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
                && !def.made()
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
            let here =
                shop.sells(&def.id) && into.iter().any(|(_, s, _)| lists_into(&shop.kind, s));
            Some((i, here))
        })
        .collect();
    let wheels = &crate::items::SlotDef {
        name: String::new(),
        kind: Kind::Rim,
        required: false,
        mount: None,
        craft: crate::items::Craft::Wheels,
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
                def.kind == Kind::Rim && lists_into(&shop.kind, wheels) && bolts_on(def, hub)
            }
            _ => {
                (catalogue.defs[h].slots.iter()).any(|s| s.takes(def) && lists_into(&shop.kind, s))
            }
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
pub(super) fn about(catalogue: &Catalogue, ware: &Supply) -> Option<String> {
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
        Does::Piping(ref part) => {
            let [from, to] = part.bores();
            let bore = match from == to {
                true => format!("{from:.0} mm"),
                false => format!("{from:.0} to {to:.0} mm"),
            };
            let pair = if part.inlets() > 1 { ", a pair" } else { "" };
            format!("{bore}, {:.0} cm long{pair}", part.length() / 10.0)
        }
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
        Does::Ecu(e) => {
            let ecu = catalogue.ecus.get(e)?;
            match &ecu.factory {
                Some(engine) if ecu.model.carburettor => format!("The {engine}'s, set at a dyno"),
                Some(engine) => format!("The {engine}'s own; a dyno flashes it with other maps"),
                None => format!(
                    "For any engine of up to {} cylinders; tuned at a dyno or from a laptop",
                    ecu.model.cylinders
                ),
            }
        }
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
pub(super) fn parts_screen(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &Bench,
    go: &mut Option<Screen>,
) {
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
pub(super) fn brought_rows(ui: &mut egui::Ui, bench: &Bench, go: &mut Option<Screen>) {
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
