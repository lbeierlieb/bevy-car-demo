//! A player's side of a heist: on a bank's marker the window to pick how much to take (and
//! the heat that brings), then the bar at the top while it runs (the loot, the clock, an
//! arrow and the distance to the escape point; cornered by the police, a meter filling up
//! to the bust), the escape point as a marker on the road and on the map (M), and the
//! police cars we know of on the map too. The round itself, going in and leaving are
//! `lobby`'s.

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::heist::{BUST_TIME, ESCAPE_RANGE, HOTTEST, LOOT, Settings, heat};
use super::lobby::{EventState, elapsed, leave, you};
use super::racing::Line;
use super::round::{Action, Game, Phase};
use crate::car::{ActiveCar, Car};
use crate::looks::Looks;
use crate::map::{MapLegend, MapMark, MapMarks};
use crate::menu::kit::{self, Panel, Place};
use crate::net::Connection;
use crate::shops::spawn_marker;
use crate::terrain::Terrain;
use crate::trade::euros;

/// The escape point's colour, on the road and on the map, and the bar's words for it.
const ESCAPE_COLOR: [u8; 3] = [80, 255, 80];
const ESCAPE_TEXT: Color32 = Color32::from_rgb(80, 255, 80);
/// The police cars' colour on the map.
const POLICE_COLOR: [u8; 3] = [60, 110, 255];
/// The bust meter's colour.
const BUST_COLOR: Color32 = Color32::from_rgb(70, 110, 255);
/// The heat's colour in the window and the bar: cool to hot.
const HEAT_COLORS: [Color32; HOTTEST as usize] = [
    Color32::from_rgb(255, 230, 120),
    Color32::from_rgb(255, 190, 60),
    Color32::from_rgb(255, 140, 40),
    Color32::from_rgb(255, 90, 40),
    Color32::from_rgb(255, 40, 40),
];

pub struct GetawayPlugin;

impl Plugin for GetawayPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EscapeMarker>()
            .add_systems(
                Update,
                (show_escape, show_police)
                    .after(super::lobby::follow)
                    .run_if(resource_exists::<Connection>),
            )
            .add_systems(EguiPrimaryContextPass, window);
    }
}

/// The escape point's marker on the road while a heist runs: where, and its entity.
#[derive(Resource, Default)]
struct EscapeMarker(Option<(Vec2, Entity)>);

/// The heist under way's escape point as a marker on the road and on the map.
fn show_escape(
    mut commands: Commands,
    connection: Res<Connection>,
    mut shown: ResMut<EscapeMarker>,
    terrain: Res<Terrain>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    mut marks: ResMut<MapMarks>,
) {
    let wanted = (connection.round.as_ref()).and_then(|round| round.escape(&connection.events));
    if shown.0.map(|(at, _)| at) == wanted {
        return;
    }
    if let Some((_, entity)) = shown.0.take() {
        commands.entity(entity).despawn();
    }
    match wanted {
        Some(at) => {
            let entity = spawn_marker(
                &mut commands,
                &mut meshes,
                &mut materials,
                &terrain,
                at,
                ESCAPE_COLOR,
            );
            shown.0 = Some((at, entity));
            let mark = MapMark {
                at,
                color: ESCAPE_COLOR,
                label: "Escape".into(),
                label_below: f32::INFINITY,
            };
            marks.0.insert("heist", vec![mark]);
        }
        None => {
            marks.0.remove("heist");
        }
    }
}

/// The police cars around (those the server sends us, as any car near: ~600 m) on the map,
/// while our heist runs and the escort hasn't got us yet.
fn show_police(
    connection: Res<Connection>,
    cars: Query<(&Looks, &GlobalTransform), Without<Car>>,
    (mut marks, mut legend): (ResMut<MapMarks>, ResMut<MapLegend>),
) {
    let chased = (connection.round.as_ref())
        .is_some_and(|round| round.heist().is_some() && round.running() && !round.escorted());
    if !chased {
        if marks.0.remove("police").is_some() {
            legend.0.remove("police");
        }
        return;
    }
    let police = (cars.iter())
        .filter(|(looks, _)| looks.police)
        .map(|(_, transform)| MapMark {
            at: transform.translation().xz(),
            color: POLICE_COLOR,
            label: String::new(),
            label_below: f32::INFINITY,
        })
        .collect();
    marks.0.insert("police", police);
    legend
        .0
        .entry("police")
        .or_insert_with(|| vec![(POLICE_COLOR, "Police".into())]);
}

/// "Heat 3/5", for people.
fn heat_text(heat: u8) -> String {
    format!("Heat {heat}/{HOTTEST}")
}

fn heat_color(heat: u8) -> Color32 {
    HEAT_COLORS[usize::from(heat.clamp(1, HOTTEST) - 1)]
}

/// A heist's window at the bank (how much to take, rob it), or the bar at the top while
/// it runs.
fn window(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    mut state: ResMut<EventState>,
    time: Res<Time<Real>>,
    active: Res<ActiveCar>,
    cars: Query<&Car>,
) -> Result {
    let Some(mut connection) = connection else {
        return Ok(());
    };
    let (Some(_), Some(round)) = (you(&connection), connection.round.clone()) else {
        return Ok(());
    };
    let Game::Heist(settings) = round.game else {
        return Ok(());
    };
    let Some(event) = connection.events.get(usize::from(round.event)).cloned() else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    let now = time.elapsed_secs_f64();
    match &round.phase {
        Phase::Lobby { last } => {
            let mut picked = settings;
            let (mut rob, mut leaving) = (false, false);
            // Robbed lately: not again until the server says.
            let wait = (connection.server_time(now)).map_or(0.0, |t| settings.wait(t));
            Panel::new("heist", &event.name)
                .place(Place::Right)
                .width(440.0)
                .back(Some("Leave"))
                .show(ctx, |ui| {
                    if let Some(last) = last {
                        kit::section(ui, &last.text());
                    }
                    kit::pick(ui, "Take", &mut picked.loot, &LOOT, |loot| {
                        euros(i64::from(loot) * 100)
                    });
                    let heat = picked.heat();
                    ui.label(
                        egui::RichText::new(heat_text(heat))
                            .size(16.0)
                            .color(heat_color(heat)),
                    );
                    if wait > 0.0 {
                        let wait = wait.ceil() as u32;
                        kit::warning(
                            ui,
                            &format!(
                                "The police are still on the lookout: you can rob a bank \
                                 again in {}:{:02}",
                                wait / 60,
                                wait % 60
                            ),
                        );
                    }
                    rob = (ui.add_enabled_ui(wait <= 0.0, |ui| kit::button(ui, "Rob the bank")))
                        .inner
                        .clicked();
                    leaving = kit::button(ui, "Leave").clicked();
                    kit::note(
                        ui,
                        "Take the money to the escape point (on the map, M) and stop on it. \
                         The more you take, the hotter it gets, and the farther the escape \
                         point. No helicopter comes for you on the way (R). If the police \
                         stop you, or you give up, they impound your car.",
                    );
                    kit::info(ui, "In your wallet", &euros(connection.owned.money));
                });
            if picked != settings {
                // Shown at once, not only once the server has it.
                if let Some(round) = connection.round.as_mut() {
                    round.game = Game::Heist(picked);
                }
                connection.act(Action::Game(Game::Heist(picked)));
            }
            if rob {
                connection.act(Action::Start);
            }
            if leaving {
                leave(&mut connection, &mut state);
            }
        }
        // (The escort carries us away: the server's notice says so.)
        Phase::Running { .. } if round.escorted() => {}
        Phase::Running { start, .. } => {
            let elapsed = elapsed(&connection, &state, *start, now).max(0.0) as u32;
            let Settings { loot, .. } = settings;
            let heat = heat(loot);
            let mut lines = vec![
                Line::new("Get away!".into(), Color32::WHITE, 22.0),
                Line::new(
                    format!(
                        "{}    {}:{:02}",
                        euros(i64::from(loot) * 100),
                        elapsed / 60,
                        elapsed % 60
                    ),
                    Color32::WHITE,
                    18.0,
                ),
                Line::new(heat_text(heat), heat_color(heat), 16.0),
            ];
            let car = cars.iter().find(|car| car.index == active.0);
            if let (Some(car), Some(escape)) = (car, round.escape(&connection.events)) {
                let p = car.body.position.xz();
                let to = escape - p;
                let forward = (car.body.rotation * Vec3::NEG_Z)
                    .xz()
                    .normalize_or(Vec2::NEG_Y);
                let towards = to.normalize_or(forward);
                // Clockwise from straight ahead, seen from above (z south).
                let angle = forward.perp_dot(towards).atan2(forward.dot(towards));
                lines.push(Line::arrow(angle));
                let words = if to.length() < ESCAPE_RANGE {
                    "Stop here!".to_string()
                } else {
                    format!("Escape point {:.0} m", to.length())
                };
                lines.push(Line::new(words, ESCAPE_TEXT, 16.0));
            }
            // Cornered: how far the bust has got.
            let bust = (round.cornered())
                .map(|since| {
                    (super::lobby::elapsed(&connection, &state, since, now) / BUST_TIME) as f32
                })
                .map(|share| share.clamp(0.0, 1.0));
            let mut leaving = false;
            egui::Area::new(egui::Id::new("heist bar"))
                .anchor(Align2::CENTER_TOP, egui::vec2(0.0, 8.0))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(Color32::from_black_alpha(180))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                for line in &lines {
                                    line.show(ui);
                                }
                                if let Some(share) = bust {
                                    let words = egui::RichText::new("Police! Get moving")
                                        .size(16.0)
                                        .color(Color32::WHITE);
                                    ui.add(
                                        egui::ProgressBar::new(share)
                                            .desired_width(200.0)
                                            .fill(BUST_COLOR)
                                            .text(words),
                                    );
                                }
                                leaving = ui.small_button("Give up").clicked();
                            });
                        });
                });
            if leaving {
                leave(&mut connection, &mut state);
            }
        }
    }
    Ok(())
}
