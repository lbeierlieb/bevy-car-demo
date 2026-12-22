//! A tire shop's jobs: new wheels of a rim and a tire, and loose ones.

use super::*;

/// Fit buttons for `supply`: here, and at the axle's or every corner when it's a corner's.
pub(super) fn fit_buttons(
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

/// A new wheel for the slot at `path`: a rim in a fitment that bolts to the hub there, and a
/// tire in a size that goes on the rim and in the wheel well.
pub(super) fn new_wheel_screen(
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
pub(super) fn make_wheel_screen(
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
