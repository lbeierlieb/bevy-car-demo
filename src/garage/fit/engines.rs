//! An engine shop's jobs: engines brought, and blocks bored over.

use super::*;

/// A part brought (an engine or long block at an engine shop): its slots the shop works
/// on, and a rebore if it's a block.
pub(super) fn loose_screen(ui: &mut egui::Ui, bench: &Bench, path: &Path, go: &mut Option<Screen>) {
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
    for (deeper, sub, on) in worked_on(catalogue, &bench.shop.kind, item, path) {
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
pub(super) fn rebore_row(
    ui: &mut egui::Ui,
    bench: &Bench,
    path: &Path,
    item: &Item,
    go: &mut Option<Screen>,
) {
    let def = item.def(bench.catalogue);
    if def.kind != Kind::LongBlock || !def.bores || !bench.shop.kind.does(Job::Rebores) {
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
pub(super) fn pistons_slot(catalogue: &Catalogue, block: &Item) -> Option<(Path, Kind)> {
    let kind = (catalogue.defs.iter())
        .find(|def| def.bores && def.kind != Kind::LongBlock)?
        .kind;
    Some((crate::fitting::path_of(catalogue, block, kind)?, kind))
}

/// A block bored over: the oversize, then pistons of it (new from the shop, or brought).
pub(super) fn rebore_screen(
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
