//! Watching another player (chosen in the central menu's Online screen): the camera
//! follows their car (`camera::Watched`), our car's gauges are hidden (`hud`), a bar at
//! the top says whom we watch and how fast they go, left/right goes to the previous/next player and back returns to our
//! car. The server holds our car meanwhile and sends the cars around theirs (see
//! `net::follow`); everything is shown a little late and never predicted (see
//! `net::following`). Also the notices about it: refused, over, someone watching us.

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, RichText};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::camera::Watched;
use crate::menu::MEDIUM;
use crate::menu::central::CentralMenu;
use crate::menu::kit;
use crate::menu::nav::{Device, MenuInput, MenuSet};
use crate::net::client::RemoteCar;
use crate::net::following::NOTICE_SHOWN;
use crate::net::protocol::{PlayerId, ToServer};
use crate::net::{Connection, Status};

pub struct WatchingPlugin;

impl Plugin for WatchingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                aim.after(crate::car::Placed)
                    .before(crate::camera::look_from),
                keys.in_set(MenuSet::Windows),
            ),
        )
        .add_systems(EguiPrimaryContextPass, (bar, notice));
    }
}

/// Why we can't watch anyone now, if we can't: in an event's round (its lobby too), in
/// a shop, without a car.
pub fn why_not(connection: &Connection, away: bool, has_car: bool) -> Option<&'static str> {
    if connection.view.is_some() {
        Some("Not while you're in an event")
    } else if away || !has_car {
        Some("Not from here")
    } else {
        None
    }
}

/// Starts watching `player` (none: back to our own car).
pub fn watch(connection: &mut Connection, player: Option<PlayerId>) {
    connection.say(&ToServer::Follow { player });
}

/// The camera on the watched car, once it's here (on ours otherwise).
fn aim(
    connection: Option<Res<Connection>>,
    cars: Query<(Entity, &RemoteCar)>,
    mut watched: ResMut<Watched>,
) {
    let car = connection.and_then(|c| c.following.as_ref().map(|f| f.car));
    let entity = car.and_then(|car| (cars.iter()).find(|(_, c)| c.id == car).map(|(e, _)| e));
    if watched.0 != entity {
        watched.0 = entity;
    }
}

/// The player before or after `player` among the others (by number, round the end).
fn next(connection: &Connection, player: PlayerId, forward: bool) -> Option<PlayerId> {
    let others: Vec<PlayerId> = connection.players.keys().copied().collect();
    let at = others.iter().position(|&p| p == player);
    let n = others.len();
    let i = match (at, forward) {
        (Some(i), true) => (i + 1) % n.max(1),
        (Some(i), false) => (i + n - 1) % n.max(1),
        (None, _) => 0,
    };
    others.get(i).copied().filter(|&p| p != player)
}

/// Left/right: the previous/next player; back: our own car (while the central menu is
/// closed: open, it has the buttons).
fn keys(
    connection: Option<ResMut<Connection>>,
    mut input: ResMut<MenuInput>,
    menu: Option<Res<CentralMenu>>,
) {
    let Some(mut connection) = connection else {
        return;
    };
    let Some(player) = connection.following.as_ref().map(|f| f.player) else {
        return;
    };
    if menu.is_some_and(|menu| menu.is_open()) {
        return;
    }
    if input.take_pressed_back() {
        watch(&mut connection, None);
    } else if (input.left() || input.right())
        && let Some(other) = next(&connection, player, input.right())
    {
        watch(&mut connection, Some(other));
    }
}

/// The bar at the top while we watch: whom, how fast, and the buttons.
fn bar(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    cars: Query<&RemoteCar>,
) -> Result {
    let Some(mut connection) = connection else {
        return Ok(());
    };
    let Some(following) = &connection.following else {
        return Ok(());
    };
    let name = (connection.players.get(&following.player).cloned()).unwrap_or_default();
    let speed = (cars.iter())
        .find(|car| car.id == following.car)
        .and_then(|car| car.latest())
        .map(|state| state.velocity.length() * 3.6);
    let ctx = contexts.ctx_mut()?;
    let (sides, back) = match kit::device(ctx) {
        Device::Keyboard | Device::Mouse => ("Left / right", "Esc"),
        Device::Pad => ("D-pad left / right", "B"),
        Device::Wheel => ("Left / right button", "Back button"),
    };
    let mut leaving = false;
    egui::Area::new(egui::Id::new("watching bar"))
        .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 8.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(Color32::from_black_alpha(180))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(format!("Watching {name}"))
                                .font(FontId::new(22.0, egui::FontFamily::Name(MEDIUM.into())))
                                .color(Color32::WHITE),
                        );
                        if let Some(speed) = speed {
                            ui.label(
                                RichText::new(format!("{speed:.0} km/h"))
                                    .size(16.0)
                                    .color(Color32::from_rgb(255, 225, 120)),
                            );
                        }
                        ui.label(
                            RichText::new(format!(
                                "{sides}  another player     {back}  back to your car"
                            ))
                            .size(13.0)
                            .color(Color32::from_gray(190)),
                        );
                        leaving = crate::menu::kit::mouse_button(ui, "Back to your car").clicked();
                    });
                });
        });
    if leaving {
        watch(&mut connection, None);
    }
    Ok(())
}

/// What's said about watching, for a few seconds: refused, over, someone watching us.
fn notice(
    mut contexts: EguiContexts,
    connection: Option<Res<Connection>>,
    time: Res<Time<Real>>,
) -> Result {
    let Some(connection) = connection else {
        return Ok(());
    };
    let Some((said, at)) = &connection.watch_notice else {
        return Ok(());
    };
    let joined = matches!(connection.status, Status::Joined { .. });
    if !joined || time.elapsed_secs_f64() - at > NOTICE_SHOWN {
        return Ok(());
    }
    // (Under the bar while we watch.)
    let down = if connection.following.is_some() {
        120.0
    } else {
        60.0
    };
    egui::Area::new(egui::Id::new("watching notice"))
        .anchor(Align2::CENTER_TOP, egui::vec2(0.0, down))
        .interactable(false)
        .show(contexts.ctx_mut()?, |ui| {
            egui::Frame::popup(ui.style())
                .fill(Color32::from_black_alpha(180))
                .show(ui, |ui| {
                    ui.label(RichText::new(said).size(16.0).color(Color32::WHITE));
                });
        });
    Ok(())
}
