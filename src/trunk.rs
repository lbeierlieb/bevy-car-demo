//! What a player owns, at shops: every shop's window has "Trunk and parts", screens of
//! what's in the car's trunk and what's here (the garage at the garage park, else what the
//! shop holds for them): load, unload, ship to the garage, and from the garage to a shop.
//! The garage park's window also lists the cars in the garage, to drive another (see
//! `garage::park` for the garage itself). All of it
//! is asked of the server (`owned::Stash`), which answers with what they own now (and the
//! car, when it changed).

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

use crate::car::Car;
use crate::catalogue::{Catalogue, Current};
use crate::items::{Does, Item};
use crate::menu::kit::{self, Panel, Place, Tone};
use crate::net::Connection;
use crate::net::protocol::ToServer;
use crate::owned::{Source, Stash, name};
use crate::shops::{AtShop, ShopKind, Shops};

/// The screens, in a stack (`AtShop::stash`; none open: the shop's own window).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Screen {
    /// The trunk and what's here.
    List,
    /// A part: in the trunk, or here.
    Item(Source, usize),
    /// Where to ship a part from the garage.
    ShipTo(usize),
    /// The cars in the garage, and one of them.
    Cars,
    Car(usize),
    /// A screen of a shop that trades (drawn by `dealers`).
    Deal(crate::dealers::Screen),
}

impl Screen {
    pub fn title(self) -> &'static str {
        match self {
            Screen::List => "Trunk and parts",
            Screen::Item(..) => "Part",
            Screen::ShipTo(_) => "Ship it to",
            Screen::Cars => "Your cars",
            Screen::Car(_) => "Car",
            Screen::Deal(screen) => screen.title(),
        }
    }
}

pub struct TrunkPlugin;

impl Plugin for TrunkPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(EguiPrimaryContextPass, window);
    }
}

/// What a car is called: its chassis and engine.
pub fn car_name(catalogue: &Catalogue, car: &Item) -> String {
    let chassis = match car.def(catalogue).does {
        Does::Chassis(c) => catalogue.chassis[c].name.clone(),
        _ => car.def(catalogue).name.clone(),
    };
    let block = car
        .all()
        .into_iter()
        .find_map(|item| match item.def(catalogue).does {
            Does::Block { family, version } => {
                Some(&catalogue.families[family].versions[version].code)
            }
            _ => None,
        });
    match block {
        Some(code) => format!("{chassis} {code}"),
        None => chassis,
    }
}

/// A part's row's right side: its mass with what's fitted to it, and how worn it is if it
/// is ("18 kg · worn 73 %", "18 kg · failed"), in red when something in it failed.
fn detail(catalogue: &Catalogue, item: &Item) -> (String, Tone) {
    let wear = crate::trade::wear_note(catalogue, item);
    let text = row_detail(crate::cargo::mass(catalogue, item), wear.as_deref());
    (text, tone(item))
}

/// A row's right side of a part of `mass` (kg) with its `wear_note`.
fn row_detail(mass: f32, wear: Option<&str>) -> String {
    match wear {
        Some(wear) => format!("{mass:.0} kg · {wear}"),
        None => format!("{mass:.0} kg"),
    }
}

/// How a part's condition is drawn: red when it, or something in it, failed.
fn tone(item: &Item) -> Tone {
    if crate::trade::failed(item) {
        Tone::Alarm
    } else {
        Tone::Quiet
    }
}

/// What's in the trunk (`cargo`), to look at anywhere (the central menu's): each part and
/// its mass, and where it's loaded and unloaded.
pub fn look_inside(ui: &mut egui::Ui, catalogue: &Catalogue, cargo: &[Item]) {
    let mass: f32 = (cargo.iter())
        .map(|item| crate::cargo::mass(catalogue, item))
        .sum();
    kit::section(ui, &format!("In the trunk ({:.0} kg)", mass.abs()));
    if cargo.is_empty() {
        kit::note(ui, "Nothing.");
    }
    for item in cargo {
        let (detail, tone) = detail(catalogue, item);
        kit::info_toned(ui, &name(catalogue, item), &detail, tone);
    }
    kit::note(
        ui,
        "Parts are loaded and unloaded at the garage park and at the shops that fit or buy \
         them (car workshops, tuning, tire and engine shops, used parts shops, the \
         marketplace): \"Trunk and parts\" in their windows.",
    );
}

/// The screens, while one is open at a shop.
fn window(
    mut contexts: EguiContexts,
    (shops, mut at): (Res<Shops>, ResMut<AtShop>),
    connection: Option<ResMut<Connection>>,
    catalogue: Option<Res<Current>>,
    cars: Query<&Car>,
    time: Res<Time<Real>>,
) -> Result {
    let Some(&screen) = at.stash.last().filter(|s| !matches!(s, Screen::Deal(_))) else {
        return Ok(());
    };
    let (Some(mut connection), Some(catalogue)) = (connection, catalogue) else {
        at.stash.clear();
        return Ok(());
    };
    let Some(shop) = at.shop.and_then(|i| Some((i, &shops.list.get(i)?.shop))) else {
        at.stash.clear();
        return Ok(());
    };
    let Ok(car) = cars.single() else {
        return Ok(());
    };
    let catalogue = &catalogue.0;
    let (here, shop) = shop;
    let garage = shop.kind == ShopKind::Garage;
    let trunk = &car.setup.cargo;
    let owned = connection.owned.clone();
    let held: &[Item] = if garage {
        &owned.parts
    } else {
        owned.held_at(here)
    };
    let refused = (connection.refusal(time.elapsed_secs_f64())).map(str::to_owned);
    let mut ask = None;
    let mut go = None;
    let mut up = false;
    let title = format!("{} ({})", screen.title(), shop.name);
    let ctx = contexts.ctx_mut()?;
    Panel::new("shop", &title)
        .place(Place::Right)
        .width(440.0)
        .back(Some("Back"))
        .show(ctx, |ui| {
            if let Some(why) = &refused {
                kit::warning(ui, why);
            }
            match screen {
                Screen::List => {
                    let mass: f32 = trunk
                        .iter()
                        .map(|item| crate::cargo::mass(catalogue, item))
                        .sum();
                    kit::section(ui, &format!("In the trunk ({:.0} kg)", mass.abs()));
                    if trunk.is_empty() {
                        kit::note(ui, "Nothing.");
                    }
                    for (i, item) in trunk.iter().enumerate() {
                        let (detail, tone) = detail(catalogue, item);
                        if kit::submenu_toned(ui, &name(catalogue, item), &detail, tone).clicked() {
                            go = Some(Screen::Item(Source::Trunk, i));
                        }
                    }
                    let here_title = if garage {
                        "In the garage".to_string()
                    } else {
                        format!("Held for you here (at most {})", crate::owned::SHOP_HOLD)
                    };
                    kit::section(ui, &here_title);
                    if held.is_empty() {
                        kit::note(ui, "Nothing.");
                    }
                    for (i, item) in held.iter().enumerate() {
                        let (detail, tone) = detail(catalogue, item);
                        if kit::submenu_toned(ui, &name(catalogue, item), &detail, tone).clicked() {
                            go = Some(Screen::Item(Source::Here, i));
                        }
                    }
                    kit::note(
                        ui,
                        "Parts a shop takes off your car go into the trunk while there's room. \
                         Shipping is free, for now.",
                    );
                    if kit::button(ui, "Back").clicked() {
                        up = true;
                    }
                }
                Screen::Item(from, i) => {
                    let list = match from {
                        Source::Trunk => trunk.as_slice(),
                        Source::Here => held,
                    };
                    let Some(item) = list.get(i) else {
                        up = true;
                        return;
                    };
                    let def = item.def(catalogue);
                    kit::info(ui, "Part", &name(catalogue, item));
                    for (what, value) in crate::owned::facts(catalogue, item) {
                        kit::info(ui, what, &value);
                    }
                    let mass = crate::cargo::mass(catalogue, item);
                    kit::info(ui, "Mass", &format!("{mass:.0} kg"));
                    let condition = crate::trade::condition(catalogue, item);
                    kit::info_toned(ui, "Condition", &condition, tone(item));
                    let [l, w, h] = def.size.map(|m| (m * 100.0).round());
                    kit::info(ui, "Size", &format!("{l} × {w} × {h} cm"));
                    let item = i as u16;
                    match (from, garage) {
                        (Source::Trunk, true) => {
                            if kit::button(ui, "Put it in the garage").clicked() {
                                ask = Some(Stash::Unload { item });
                            }
                        }
                        (Source::Trunk, false) => {
                            if kit::button(ui, "Leave it here").clicked() {
                                ask = Some(Stash::Unload { item });
                            }
                            if kit::button(ui, "Ship it to the garage").clicked() {
                                ask = Some(Stash::ShipHome { from, item });
                            }
                        }
                        (Source::Here, _) => {
                            let fits =
                                crate::cargo::fits(catalogue, &car.setup.car, trunk, &list[i]);
                            let load = ui
                                .add_enabled_ui(fits, |ui| {
                                    kit::button(ui, "Load it into the trunk")
                                })
                                .inner;
                            if load.clicked() {
                                ask = Some(Stash::Load { item });
                            }
                            if !fits {
                                kit::note(ui, "There's no room for it in the trunk.");
                            }
                            if garage {
                                if kit::submenu(ui, "Ship it to a shop").clicked() {
                                    go = Some(Screen::ShipTo(i));
                                }
                            } else if kit::button(ui, "Ship it to the garage").clicked() {
                                ask = Some(Stash::ShipHome { from, item });
                            }
                        }
                    }
                }
                Screen::ShipTo(i) => {
                    let Some(item) = held.get(i).filter(|_| garage) else {
                        up = true;
                        return;
                    };
                    kit::note(
                        ui,
                        &format!("The {} waits for you there.", name(catalogue, item)),
                    );
                    for (s, placed) in shops.list.iter().enumerate() {
                        if placed.shop.kind == ShopKind::Garage || !placed.shop.kind.keeps_parts() {
                            continue;
                        }
                        let count = owned.held_at(s).len();
                        let label = format!("{} ({})", placed.shop.name, placed.shop.kind.title());
                        if kit::button_with(ui, &label, &format!("{count} held")).clicked() {
                            ask = Some(Stash::Ship {
                                item: i as u16,
                                shop: s as u16,
                            });
                        }
                    }
                }
                Screen::Cars => {
                    kit::info(ui, "You drive", &car_name(catalogue, &car.setup.car));
                    if owned.cars.is_empty() {
                        kit::note(
                            ui,
                            "No other cars: a car bought puts the one you drove in here.",
                        );
                    }
                    for (i, parked) in owned.cars.iter().enumerate() {
                        let carried = format!("{} in the trunk", parked.cargo.len());
                        if kit::submenu_with(ui, &car_name(catalogue, &parked.car), &carried)
                            .clicked()
                        {
                            go = Some(Screen::Car(i));
                        }
                    }
                }
                Screen::Car(i) => {
                    let Some(parked) = owned.cars.get(i) else {
                        up = true;
                        return;
                    };
                    kit::info(ui, "Car", &car_name(catalogue, &parked.car));
                    let look = crate::dealers::Screen::Inspect(crate::dealers::Look::Garage(i));
                    if kit::submenu(ui, look.title()).clicked() {
                        go = Some(Screen::Deal(look));
                    }
                    for item in &parked.cargo {
                        let name = crate::trade::worn_name(catalogue, item);
                        kit::info_toned(ui, "In the trunk", &name, tone(item));
                    }
                    if kit::button(ui, "Drive it").clicked() {
                        ask = Some(Stash::Drive { car: i as u16 });
                    }
                    kit::note(
                        ui,
                        "The car you drive goes into the garage, with what's in its trunk.",
                    );
                }
                // (Drawn by `dealers`.)
                Screen::Deal(_) => {}
            }
        });
    if let Some(stash) = ask {
        connection.refused = None;
        connection.say(&ToServer::Stash(stash));
        // Back to the list: the places in it change.
        match stash {
            Stash::Drive { .. } => at.stash.clear(),
            _ => at.stash.truncate(1),
        }
    } else if let Some(screen) = go {
        at.stash.push(screen);
    } else if up {
        at.stash.pop();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rows_detail_says_the_mass_and_how_worn() {
        assert_eq!(row_detail(18.2, None), "18 kg");
        assert_eq!(row_detail(18.2, Some("worn 73 %")), "18 kg · worn 73 %");
        assert_eq!(row_detail(7.0, Some("failed")), "7 kg · failed");
        // A part of the catalogue: new, then failed (in red).
        let catalogue = crate::catalogue::builtin();
        let turbo = (catalogue.defs.iter())
            .position(|def| def.kind == crate::items::Kind::Turbo)
            .unwrap();
        let mut item = Item::new(&catalogue, turbo, 0);
        let mass = crate::cargo::mass(&catalogue, &item);
        assert_eq!(
            detail(&catalogue, &item),
            (row_detail(mass, None), Tone::Quiet)
        );
        item.wear = vec![1.0];
        let failed = row_detail(mass, Some("failed"));
        assert_eq!(detail(&catalogue, &item), (failed, Tone::Alarm));
    }
}
