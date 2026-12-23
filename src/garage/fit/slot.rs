//! A slot's screen: what's fitted there, taking it off, the same new, what the shop sells for it
//! and what's brought.

use super::*;

/// A slot: what's fitted (and what's on it the shop works on), taking it off, new parts and
/// parts brought.
pub(super) fn slot_screen(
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
    if matches!(kind, Kind::Piping(_)) {
        let parts = &bench.car.setup.engine.parts;
        let gaps = crate::geometry::open_places(catalogue, bench.worn, parts);
        for (_, why) in gaps
            .iter()
            .filter(|(slot, _)| slot.map(|slot| slot as u8) == path.first().copied())
        {
            kit::warning(ui, why);
        }
    }
    if kind == Kind::Turbo
        && let Some(litres) = behind_mount(bench, holder_path)
    {
        kit::info(ui, "A turbo here is sized for", &litres);
    }
    // What the ECU makes of the sensors and the engine's controls, where they are.
    let electric = match kind {
        Kind::Ecu => true,
        Kind::EnginePart(s) => (catalogue.slots.get(s)).is_some_and(|slot| {
            [
                "map-sensor",
                "knock-sensor",
                "lambda-sensor",
                "egt-probe",
                "cam-phasers",
                "injectors",
                "direct-injectors",
                "high-pressure-pump",
            ]
            .contains(&slot.role.as_str())
        }),
        _ => false,
    };
    if electric && !loose(path) && bench.car.setup.engine.parts.runs() {
        crate::ecu_ui::mismatches(ui, bench.car);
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
        if let (Kind::Piping(stage), false) = (kind, loose(path)) {
            intake_rows(ui, bench, stage);
        }
        if let Some(route) = bench.route {
            let (long, across) = (route.length(), 2000.0 * route.radius);
            let what = match route.lines.len() {
                1 => format!("{long:.2} m, {across:.0} mm across"),
                n => format!("{n} runs, {long:.2} m in all, {across:.0} mm across"),
            };
            kit::info(ui, "Its line", &what);
        }
        if wears(catalogue, item) {
            kit::info(ui, "Condition", &crate::trade::condition(catalogue, item));
        }
        if crate::fitting::came_off(catalogue, item) {
            kit::warning(ui, &format!("{CAME_OFF}."));
            let work = Work::PutBack { at: path.clone() };
            price_row(ui, bench, std::slice::from_ref(&work));
            if kit::button(ui, "Put it back on").clicked() {
                *ask = Some(work);
            }
        }
        if matches!(kind, Kind::Caliper | Kind::Disc | Kind::Pads) && !loose(path) {
            brake_holds(ui, bench, path);
        }
        if cools(kind) && !loose(path) {
            cooling_rows(ui, bench, kind, bench.worn);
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
            let work = Work::Remove { slot: path.clone() };
            price_row(ui, bench, std::slice::from_ref(&work));
            if kit::button(ui, "Take it off").clicked() {
                *ask = Some(work);
            }
            if !item.def(catalogue).absent {
                kit::note(ui, &coming_off(bench, item));
            }
        }
        if mounts.len() <= 1
            && !slot.welded()
            && let Some((supply, keep)) = replacement(bench, path, item)
        {
            let label = ware_name(catalogue, &supply);
            let work = Work::Fit {
                slots: vec![path.clone()],
                supply,
                keep,
            };
            price_row(ui, bench, std::slice::from_ref(&work));
            if kit::button_with(ui, "Replace with new", &label).clicked() {
                *ask = Some(work);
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
        let on_it = worked_on(catalogue, &bench.shop.kind, item, path);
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
    if kind == Kind::Wheel && bench.shop.kind.does(Job::Wheels) {
        if kit::submenu(ui, "A new wheel: rim and tire").clicked() {
            *go = Some(Screen::NewWheel(path.clone()));
        }
    } else if bench.shop.kind.does(Job::Tubes) && of_tube(kind) && !loose(path) {
        if kit::submenu(ui, "Made of tube, for this car").clicked() {
            *go = Some(Screen::Tubes(path.clone()));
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
pub(super) fn coming_off(bench: &Bench, item: &Item) -> String {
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
pub(super) fn replacement(bench: &Bench, path: &Path, item: &Item) -> Option<(Supply, Vec<u8>)> {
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
    let keep = choices(catalogue, bench.worn, path, &part, &bench.shop.kind);
    let keep = keep.into_iter().filter(|(_, kept)| *kept).map(|(p, _)| p);
    Some((supply, keep.collect()))
}

/// The turbos on a manifold: "2 × Medium (turbo)", or none.
pub(super) fn turbos_on(catalogue: &Catalogue, manifold: &Item) -> Option<String> {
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
pub(super) fn fit_brought(mounts: &[Path], picks: &[(u8, usize)]) -> Vec<Work> {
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
pub(super) fn mounts_of(catalogue: &Catalogue, manifold: &Item, path: &[u8]) -> Vec<Path> {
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
pub(super) fn removes(slots: &[Path]) -> Vec<Work> {
    (slots.iter())
        .map(|slot| Work::Remove { slot: slot.clone() })
        .collect()
}

/// Whether the tree still makes a car with the part at `path` taken off (one lacking a
/// part it needs to run or drive does, as does one lacking a wheel, a spring or anything else).
pub(super) fn still_a_car(bench: &Bench, path: &[u8]) -> bool {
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
