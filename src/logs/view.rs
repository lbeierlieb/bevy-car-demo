//! ECU logs in the game: the log key (or button) starts and stops recording, the HUD
//! shows "● REC 1:23" over the rev counter while it runs and what the server said about
//! the log.

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::car::{ActiveCar, Car};
use crate::input::WheelInput;
use crate::net::Connection;
use crate::net::protocol::ToServer;

use super::LogAsk;

pub struct LogsPlugin;

impl Plugin for LogsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Said>()
            .add_systems(Update, toggle)
            .add_systems(EguiPrimaryContextPass, recording);
    }
}

/// How long what's said about the logs stays on the HUD (s).
const SAID_FOR: f64 = 5.0;
const RED: Color32 = Color32::from_rgb(230, 50, 40);
const TEXT: Color32 = Color32::from_rgb(236, 236, 232);
/// The HUD's rev counter's height (points), to sit over it.
const OVER_GAUGE: f32 = 16.0 + 2.0 * (78.0 + 18.0) + 6.0;

/// What the game says about logging itself (it couldn't start one), and when (s on
/// `Time<Real>`).
#[derive(Resource, Default)]
pub struct Said(Option<(String, f64)>);

impl Said {
    pub fn say(&mut self, text: &str, now: f64) {
        self.0 = Some((text.to_string(), now));
    }
}

/// Seconds as m:ss.
pub fn clock(seconds: f32) -> String {
    let seconds = seconds.max(0.0) as u32;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Starts or stops a log of our car (as the server records it), unless its ECU can't log.
pub fn start_or_stop(connection: &mut Connection, car: Option<&Car>, said: &mut Said, now: f64) {
    if connection.logging.recording.is_some() {
        connection.say(&ToServer::Log(LogAsk::Stop));
        return;
    }
    match car.map(super::why_not) {
        None => said.say("There's no car to log", now),
        Some(Some(why)) => said.say(why, now),
        Some(None) => connection.say(&ToServer::Log(LogAsk::Start {
            tune: connection.tune_loaded.clone(),
        })),
    }
}

/// The log key (or button) pressed while driving.
fn toggle(
    wheel: Res<WheelInput>,
    connection: Option<ResMut<Connection>>,
    active: Res<ActiveCar>,
    cars: Query<&Car>,
    time: Res<Time<Real>>,
    mut said: ResMut<Said>,
) {
    let Some(mut connection) = connection.filter(|_| wheel.log) else {
        return;
    };
    let car = cars.iter().find(|car| car.index == active.0);
    start_or_stop(&mut connection, car, &mut said, time.elapsed_secs_f64());
}

/// How long the log running has run, by the server's word and the time since.
pub fn recorded(connection: &Connection, now: f64) -> Option<f32> {
    let since = (now - connection.logging_at) as f32;
    (connection.logging.recording).map(|seconds| seconds + since.max(0.0))
}

/// "● REC 1:23" over the rev counter while a log runs, and what was said about logging
/// lately under it.
fn recording(
    mut contexts: EguiContexts,
    connection: Option<Res<Connection>>,
    said: Res<Said>,
    time: Res<Time<Real>>,
) -> Result {
    let Some(connection) = connection else {
        return Ok(());
    };
    let now = time.elapsed_secs_f64();
    let running = recorded(&connection, now);
    let server =
        (connection.logging.said.as_ref()).map(|text| (text.clone(), connection.logging_at));
    let said = [server, said.0.clone()]
        .into_iter()
        .flatten()
        .filter(|(_, at)| now - at < SAID_FOR)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(text, _)| text);
    if running.is_none() && said.is_none() {
        return Ok(());
    }
    egui::Area::new(egui::Id::new("log-recording"))
        .anchor(Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -OVER_GAUGE))
        .interactable(false)
        .show(contexts.ctx_mut()?, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_premultiplied(10, 12, 16, 190))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        if let Some(seconds) = running {
                            // The dot blinks once a second.
                            let dot = if now.fract() < 0.6 {
                                RED
                            } else {
                                Color32::TRANSPARENT
                            };
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("●")
                                        .font(FontId::proportional(16.0))
                                        .color(dot),
                                );
                                ui.label(
                                    egui::RichText::new(format!("REC {}", clock(seconds)))
                                        .font(FontId::new(
                                            16.0,
                                            egui::FontFamily::Name(crate::menu::MEDIUM.into()),
                                        ))
                                        .color(TEXT),
                                );
                            });
                        }
                        if let Some(said) = said {
                            ui.label(
                                egui::RichText::new(said)
                                    .font(FontId::proportional(13.0))
                                    .color(TEXT),
                            );
                        }
                    });
                });
        });
    Ok(())
}
