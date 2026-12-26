//! The fitting dialog: a part, new or brought, where it goes, what moves over onto it and what comes
//! off, what goes on with it; at a shop that only sells, where it's sent.

use super::*;
use crate::physics::engine::parts::Parts;

/// The fitting dialog for a new part `ware` (from the parts list, or the slot `from`'s
/// screen): where it goes, its size and paint, what it is; what's on the part fitted
/// there moves over or comes off with it, which of the old and the new part's stays
/// where both have one; the gearbox's bolting; fitting it.
pub(super) fn ware_screen(
    ui: &mut egui::Ui,
    fitter: &mut Fitter,
    bench: &mut Bench,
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
    fitter.at = (!loose(path)).then(|| path.clone());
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
                | Does::FuelTank(_)
                | Does::FuelPump(_)
                | Does::PropShaft(_)
                | Does::Piping(_)
                | Does::EnginePart {
                    slot:
                        crate::catalogue::FLYWHEEL
                        | crate::catalogue::INJECTORS
                        | crate::catalogue::DIRECT_INJECTORS
                        | crate::catalogue::HIGH_PRESSURE_PUMP,
                    ..
                } => facts_of(ui, bench, d, 0),
                Does::Fans(_)
                | Does::EnginePart {
                    slot: crate::catalogue::RADIATOR | crate::catalogue::INTERCOOLER,
                    ..
                } => cooling_with(ui, bench, d, path),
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
        with_fitted(catalogue, &car, path, part.clone(), &bench.shop.kind, &keep)
    };
    kit::scoped(ui, "bolting", |ui| {
        bolting_rows(ui, bench, path, after.as_ref());
    });
    // What has to change with it for the car to drive.
    if let Some(after) = after.as_ref().filter(|_| !loose(path)) {
        let (more, names) = crate::fitting::drive_set(catalogue, bench.shop, after);
        if !more.is_empty() {
            let label = format!("Fit it with a new {}", names.join(" and "));
            let all = works.iter().cloned().chain(more).collect::<Vec<_>>();
            price_row(ui, bench, &all);
            if kit::button_with(ui, &label, &place.label).clicked() {
                *asks = Some(all);
            }
        }
    }
    // And the springs that go on a damper that doesn't take those there.
    if let Does::Damper(_) = part.def(catalogue).does {
        let setup = &bench.car.setup;
        let brought = (&setup.car, &setup.cargo[..], bench.held);
        let springs = fitter.springs_with(&works, brought, || {
            spring_set(setup, &place.slots, &part, &|at, one| {
                spring_offers(bench, at, one)
            })
        });
        if let Some((springs, names)) = springs {
            let mut all: Vec<Work> = works.iter().chain(springs).cloned().collect();
            in_order(&mut all);
            price_row(ui, bench, &all);
            if kit::button_with(ui, "Fit it with", names).clicked() {
                *asks = Some(all);
            }
        }
    }
    price_row(ui, bench, &works);
    // What the server says would be in what's way. (Why else it would refuse it, the dialog says.)
    if !loose(path)
        && let Some((Some(why), hits)) = bench.connection.try_out(&works)
        && !hits.is_empty()
    {
        kit::warning(ui, &format!("As the car is, it won't go on. {why}."));
        fitter.would.clone_from(hits);
    }
    if kit::button_with(ui, "Fit it", &place.label).clicked() {
        *asks = Some(works);
    }
}

/// What a whole engine `engine` fitted at `path` says of its gearbox where it stays out
/// (the car keeps one of its own elsewhere, or the engine lies along the car:
/// `fitting::with_fitted`). Not at a tuning shop (it fits nothing).
pub(super) fn stays_out_note(ui: &mut egui::Ui, bench: &Bench, path: &[u8], engine: &Item) {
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
        &bench.shop.kind,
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

/// What `works` cost here, if they cost anything.
pub(super) fn price_row(ui: &mut egui::Ui, bench: &Bench, works: &[Work]) {
    let price = crate::fitting::price(bench.catalogue, &bench.shop.kind, works);
    if price > 0 {
        kit::info(ui, "Price", &crate::trade::euros(price));
    }
}

/// Where a part bought at a tuning shop goes, and buying it (one for each slot of
/// `place`): into the trunk where they fit, held here while there's room, or shipped
/// (free) to a shop that keeps parts, nearest first; by default the trunk, else the
/// nearest car workshop (which fits it), else held here.
pub(super) fn buy_rows(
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
        .find(|(i, _)| {
            // One that fits whatever's sold here.
            let to = &bench.shops[*i].shop.kind;
            let sold = bench.shop.kind.parts().map_or(&[][..], |shop| shop.trades.all());
            (to.parts()).is_some_and(|to| {
                matches!(&to.trades, Trades::Fits(all) if sold.iter().all(|craft| all.contains(craft)))
            })
        })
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
    let works = vec![Work::Buy { supply, to: dest }; count];
    price_row(ui, bench, &works);
    if kit::button_with(ui, &button, &label(dest)).clicked() {
        *asks = Some(works);
    }
}

/// Where a new part can go in one fit: the slots it fills, and what that's called.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) label: String,
    pub(super) slots: Vec<Path>,
}

/// The car's slots this shop fits the part `part` brought into (not a turbo's mount of
/// several: turbos brought go on every mount at once, from the slot's screen; not a
/// gearbox that would drive nothing there).
pub(super) fn brought_into(bench: &Bench, part: &Item) -> Vec<Path> {
    let catalogue = bench.catalogue;
    let def = part.def(catalogue);
    if drives_nothing(catalogue, bench.worn, def) {
        return Vec::new();
    }
    (all_slots(catalogue, bench.worn).into_iter())
        .filter(|(path, slot, _)| {
            let holder = bench.at(&path[..path.len() - 1]);
            fits_into(&bench.shop.kind, slot)
                && holder.is_some_and(|on| goes_into(catalogue, on.def(catalogue), slot, part))
                && mounts(catalogue, bench.tree(), path).len() <= 1
        })
        .map(|(path, _, _)| path)
        .collect()
}

/// Where `ware` can go in one fit (from the slot `from`'s screen, if picked there): each
/// slot that takes it, then both on an axle and all four at the corners; a pair of front
/// knuckles only together, a turbo on every mount of its manifold at once.
pub(super) fn places(bench: &Bench, ware: &Supply, from: Option<&Path>) -> Vec<Place> {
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
pub(super) fn place_picks(fitter: &mut Fitter, bench: &Bench, ware: &Supply, place: &Place) {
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
        fitter.keep = choices(catalogue, bench.worn, path, &part, &bench.shop.kind);
    }
}

/// Names of parts in a line: "the A, 2 × B and the C".
pub(super) fn listing(catalogue: &Catalogue, items: &[Item]) -> String {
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

/// Where the parts coming off go, one after the other (as `fitting::Bench` puts them).
fn go(bench: &Bench, items: &[&Item]) -> String {
    let car = &bench.car.setup;
    let (mut cargo, mut held) = (car.cargo.clone(), bench.held.len());
    // Into the trunk, held here, thrown away.
    let mut counts = [0; 3];
    for &item in items {
        if crate::cargo::fits(bench.catalogue, &car.car, &cargo, item) {
            cargo.push(item.clone());
            counts[0] += 1;
        } else if held < crate::owned::SHOP_HOLD {
            held += 1;
            counts[1] += 1;
        } else {
            counts[2] += 1;
        }
    }
    where_to(counts)
}

/// What `go` says of so many parts going into the trunk, held here and thrown away.
pub(super) fn where_to(counts: [usize; 3]) -> String {
    match counts {
        [1, 0, 0] => "It goes into the trunk.".into(),
        [0, 1, 0] => "It doesn't fit in the trunk: it's held here for you.".into(),
        [0, 0, 1] => "There's no room for it in the trunk or here: it's thrown away.".into(),
        [_, 0, 0] => "They go into the trunk.".into(),
        [0, _, 0] => "They don't fit in the trunk: they're held here for you.".into(),
        [0, 0, _] => "There's no room for them in the trunk or here: they're thrown away.".into(),
        [trunk, held, away] => {
            let some = [
                (trunk, "in the trunk"),
                (held, "held here for you"),
                (away, "thrown away for want of room"),
            ];
            let some: Vec<String> = (some.iter())
                .filter(|(n, _)| *n > 0)
                .map(|(n, how)| format!("{n} {how}"))
                .collect();
            format!("Of them: {}.", some.join(", "))
        }
    }
}

/// What happens to the part fitted at `place` and what's on it, `part` going in: what's on
/// it moves over (greyed where nothing can) or comes off with it (always, but where the
/// engine moves with a rear subframe), saying what moves and what stays behind; then which
/// of the old and new part's stays where both have one (`keep_rows`). Returns whether
/// it all comes off, and the places kept (`Work::Fit`'s `keep`).
pub(super) fn old_rows(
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
            &format!("Coming off: {what}{more}. {}", go(bench, &olds)),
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
        crate::fitting::moves_over(catalogue, bench.worn, path, part, &bench.shop.kind, &kept)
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

/// Where the new part `part` and the one fitted at `path` both have something, which
/// stays (`fitter.keep`, picked here; the gearbox of a whole engine: "Keep the car's" or
/// "Take the engine's own"), and what the other does. The gearbox's choice and those
/// where the two are different parts are shown; those alike (a K for a K: the same
/// manifold, intake…) only after "More…". Returns the places where the old one's stays
/// (`Work::Fit`'s `keep`).
pub(super) fn keep_rows(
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
pub(super) fn made_whole(ui: &mut egui::Ui, bench: &Bench, path: &Path, supply: &Supply) -> bool {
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
    let Some(after) = with_fitted(catalogue, bench.worn, path, part, &bench.shop.kind, &[]) else {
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
/// shafts go on it, and whether the exhaust and the intake stay in one piece: if not, says why.
/// Fitting it stays possible: a gearbox that doesn't bolt only keeps the car from driving,
/// so a swap goes a part at a time.
pub(super) fn bolting_rows(ui: &mut egui::Ui, bench: &Bench, path: &Path, after: Option<&Item>) {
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
    // Where the exhaust would let its gas out before its tips, or the intake draw or lose its air.
    let kind = bench.kinds(path).map(|(kind, _)| kind);
    use crate::catalogue::{INTERCOOLER, SUPERCHARGER, THROTTLE_BODY};
    if !matches!(
        kind,
        Some(
            Kind::Piping(_)
                | Kind::Manifold
                | Kind::Turbo
                | Kind::LongBlock
                | Kind::EnginePart(INTERCOOLER | SUPERCHARGER | THROTTLE_BODY)
        )
    ) {
        return;
    }
    let open =
        |car: &Item, parts: &Parts| crate::geometry::open_places(bench.catalogue, car, parts);
    let before = open(bench.worn, &bench.car.setup.engine.parts);
    let Ok((_, parts)) = after.resolve(bench.catalogue) else {
        return;
    };
    for (_, why) in open(after, &parts) {
        if !before.iter().any(|(_, old)| *old == why) {
            kit::warning(ui, &format!("{why}."));
        }
    }
}
