//! ECU logs in the game: the log key (or button) starts and stops recording, the HUD
//! shows "● REC 1:23" over the rev counter while it runs and what the server said about
//! the log; once stopped (and the car about stopped) a panel offers to save it with a
//! note or throw it away; the viewer ("ECU logs", in the central menu and the dyno's ECU
//! tab) lists the saved logs and opens one. A dyno run's log is recorded here, from the
//! copy on the rollers (`DynoLog`), and sent up when it stops.

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::car::Car;
use crate::input::WheelInput;
use crate::menu::kit::{self, Panel, rank};
use crate::menu::nav::{MenuInput, MenuSet};
use crate::net::Connection;
use crate::net::protocol::ToServer;
use crate::net::wire::Blob;

use super::graph::View;
use super::{Channel, Log, LogAsk, LogInfo, MOST_LOGS, PIECE, Recorder};

pub struct LogsPlugin;

impl Plugin for LogsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::net::client::Leave,
            (
                crate::net::client::reset::<Said>,
                crate::net::client::reset::<DynoLog>,
                crate::net::client::reset::<Saving>,
                crate::net::client::reset::<Viewer>,
                crate::net::client::reset::<SaveShown>,
            )
                .in_set(crate::net::client::Leaving::Reset),
        );
        app.init_resource::<Said>()
            .init_resource::<DynoLog>()
            .init_resource::<Viewer>()
            .init_resource::<Saving>()
            .init_resource::<SaveShown>()
            .add_systems(Update, (toggle, end_dyno_log, back.in_set(MenuSet::Top)))
            .add_systems(EguiPrimaryContextPass, (recording, save_panel, viewer));
    }
}

/// How long what's said about the logs stays on the HUD (s).
const SAID_FOR: f64 = 5.0;
const RED: Color32 = Color32::from_rgb(230, 50, 40);
const TEXT: Color32 = Color32::from_rgb(236, 236, 232);
/// The HUD's rev counter's height (points), to sit over it.
const OVER_GAUGE: f32 = 16.0 + 2.0 * (78.0 + 18.0) + 6.0;
/// The most characters of a saved log's line in the list beside its date.
const LISTED: usize = 56;
/// The save panel waits until the car is this slow (m/s).
const SLOW: f32 = 2.0;
/// The save panel and the viewer outrank a shop's window (the dyno's).
const RANK: u8 = rank::WINDOW + 5;

/// What the game says about logging itself (it couldn't start one), and when (s on
/// `Time<Real>`).
#[derive(Resource, Default)]
pub struct Said(Option<(String, f64)>);

impl Said {
    pub fn say(&mut self, text: &str, now: f64) {
        self.0 = Some((text.to_string(), now));
    }
}

/// A log the game records itself: a dyno run's, of the copy on the rollers (which shows
/// the run the server's car makes), sent up when it stops (`upload`).
#[derive(Resource, Default)]
pub struct DynoLog {
    pub recorder: Option<Recorder>,
    /// Stop was chosen: it goes up next frame.
    pub stop: bool,
}

/// The save panel: the note typed, and the log it was put off for ("Later": its time).
#[derive(Resource, Default)]
pub struct Saving {
    note: String,
    later: Option<i64>,
    /// A saved log chosen once to be deleted (choosing it again deletes it).
    deleting: Option<i64>,
}

/// The viewer: open, from the dyno's room (whose ECU grids it can jump to a point), the
/// log open in it (its info, and the log once it came), and the one chosen once to be
/// deleted.
#[derive(Resource, Default)]
pub struct Viewer {
    pub open: bool,
    pub from_dyno: bool,
    log: Option<Opened>,
    /// A point of a log (rpm, manifold pressure in Pa, on the second cam profile) the
    /// dyno's ECU grids are to show.
    pub jump: Option<(f32, f32, bool)>,
    deleting: bool,
}

impl Viewer {
    /// Opens the list of saved logs.
    pub fn show(&mut self, from_dyno: bool) {
        self.open = true;
        self.from_dyno = from_dyno;
        self.log = None;
        self.deleting = false;
    }

    /// Opens saved log `info`, fetching it.
    pub fn open_log(&mut self, connection: &mut Connection, info: LogInfo) {
        super::fetch::open(connection, info.id);
        self.log = Some(Opened {
            info,
            log: None,
            view: None,
            choosing: false,
        });
        self.deleting = false;
    }
}

/// Seconds as m:ss.
pub fn clock(seconds: f32) -> String {
    let seconds = seconds.max(0.0) as u32;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A time (ms since 1970) as the player's local date and time, "2026-12-01 14:03" (with
/// " UTC" after it where there's no time zone to be had).
pub fn date(ms: i64) -> String {
    match crate::local_time::offset(ms.div_euclid(1000)) {
        Some(offset) => date_at(ms, offset),
        None => date_at(ms, 0) + " UTC",
    }
}

/// A time (ms since 1970) as "2026-12-01 14:03" `offset` (s) ahead of UTC.
fn date_at(ms: i64, offset: i64) -> String {
    let seconds = ms.div_euclid(1000) + offset;
    let (days, of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (year, month, day) = crate::local_time::civil_from_days(days);
    format!(
        "{year}-{month:02}-{day:02} {:02}:{:02}",
        of_day / 3600,
        of_day % 3600 / 60
    )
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

/// Sends a log the game recorded (a dyno run's) up to the server, in pieces: it's then the
/// one not saved yet.
pub fn upload(connection: &mut Connection, log: &Log) {
    let bytes = log.to_bytes();
    let pieces = bytes.len().div_ceil(PIECE);
    for (index, piece) in bytes.chunks(PIECE).enumerate() {
        connection.say(&ToServer::Log(LogAsk::Upload {
            index: index as u32,
            last: index + 1 == pieces,
            bytes: Blob(piece.to_vec()),
            tune: connection.tune_loaded.clone(),
        }));
    }
}

/// The log key (or button) pressed while driving.
fn toggle(
    wheel: Res<WheelInput>,
    connection: Option<ResMut<Connection>>,
    cars: Query<&Car>,
    time: Res<Time<Real>>,
    mut said: ResMut<Said>,
) {
    let Some(mut connection) = connection.filter(|_| wheel.log) else {
        return;
    };
    let car = cars.single().ok();
    start_or_stop(&mut connection, car, &mut said, time.elapsed_secs_f64());
}

/// "Back" in the viewer goes from a log to the list, and from the list out; on the save
/// panel it puts saving off ("Later").
fn back(
    mut input: ResMut<MenuInput>,
    mut viewer: ResMut<Viewer>,
    mut saving: ResMut<Saving>,
    connection: Option<Res<Connection>>,
    shown: Res<SaveShown>,
) {
    if viewer.open {
        if input.take_back() {
            if let Some(opened) = viewer.log.as_mut().filter(|o| o.choosing) {
                opened.choosing = false;
            } else if viewer.log.is_some() {
                viewer.log = None;
                viewer.deleting = false;
            } else {
                viewer.open = false;
            }
        }
    } else if shown.0
        && let Some(unsaved) = connection.and_then(|c| c.logging.unsaved.clone())
        && input.take_back()
    {
        saving.later = Some(unsaved.created);
    }
}

/// Whether the save panel was shown last pass (for `back`).
#[derive(Resource, Default)]
pub struct SaveShown(pub bool);

/// How long the log running has run, by the server's word and the time since.
pub fn recorded(connection: &Connection, now: f64) -> Option<f32> {
    let since = (now - connection.logging_at) as f32;
    (connection.logging.recording).map(|seconds| seconds + since.max(0.0))
}

/// "● REC 1:23" over the rev counter while a log runs (the server's, or a dyno run's
/// here), and what was said about logging lately under it.
fn recording(
    mut contexts: EguiContexts,
    connection: Option<Res<Connection>>,
    said: Res<Said>,
    dyno: Res<DynoLog>,
    time: Res<Time<Real>>,
) -> Result {
    let Some(connection) = connection else {
        return Ok(());
    };
    let now = time.elapsed_secs_f64();
    let running = (dyno.recorder.as_ref())
        .map(|recorder| recorder.log.seconds())
        .or_else(|| recorded(&connection, now));
    let server = (connection.logging.said.as_deref()).map(|text| (text, connection.logging_at));
    let here = (said.0.as_ref()).map(|(text, at)| (text.as_str(), *at));
    let said = [server, here]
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
                                RED.gamma_multiply(0.3)
                            };
                            ui.horizontal(|ui| {
                                // (The UI's font has no "●".)
                                let size = egui::vec2(12.0, 18.0);
                                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                                ui.painter().circle_filled(rect.center(), 5.5, dot);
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

/// What a log is, in a line: the car, its engine, how long, on the dyno.
fn what(info: &LogInfo) -> String {
    let dyno = if info.dyno { ", dyno" } else { "" };
    format!(
        "{} · {} · {}{dyno}",
        info.car,
        info.engine,
        clock(info.seconds)
    )
}

/// The saved logs to delete one of when they're all taken: each a row, chosen twice.
fn delete_rows(ui: &mut egui::Ui, connection: &mut Connection, deleting: &mut Option<i64>) {
    for log in connection.logging.saved.clone().iter().rev() {
        let label = if *deleting == Some(log.id) {
            "Choose again to delete it".to_string()
        } else {
            format!("Delete: {}", date(log.created))
        };
        if kit::button_with(ui, &label, &what(log)).clicked() {
            if *deleting == Some(log.id) {
                connection.say(&ToServer::Log(LogAsk::Delete { id: log.id }));
                *deleting = None;
            } else {
                *deleting = Some(log.id);
            }
        }
    }
}

/// Once a log is stopped (and the car about stopped, or in the dyno's room): save it with
/// a note, or throw it away; "back" puts it off (the viewer has it still).
#[allow(clippy::too_many_arguments)]
fn save_panel(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    mut saving: ResMut<Saving>,
    mut shown: ResMut<SaveShown>,
    viewer: Res<Viewer>,
    dyno: Option<Res<crate::dyno::DynoView>>,
    cars: Query<&Car>,
) -> Result {
    shown.0 = false;
    let Some(mut connection) = connection else {
        return Ok(());
    };
    let Some(unsaved) = connection.logging.unsaved.clone() else {
        return Ok(());
    };
    let in_dyno = dyno.as_deref().and_then(|d| d.on_rollers()).is_some();
    let slow = (cars.single().ok()).is_none_or(|car| car.body.velocity.length() < SLOW);
    if connection.logging.recording.is_some()
        || saving.later == Some(unsaved.created)
        || viewer.open
        || !(slow || in_dyno)
    {
        return Ok(());
    }
    shown.0 = true;
    let saving = &mut *saving;
    Panel::new("save log", "Save the log")
        .rank(RANK)
        .width(480.0)
        .back(Some("Later"))
        .show(contexts.ctx_mut()?, |ui| {
            kit::info(ui, &date(unsaved.created), &what(&unsaved));
            if let Some(tune) = &unsaved.tune {
                kit::info(ui, "Tune", tune);
            }
            kit::text_field(ui, &mut saving.note, "A note (optional)", 1);
            let full = connection.logging.saved.len() >= MOST_LOGS;
            let save = ui.add_enabled_ui(!full, |ui| kit::button(ui, "Save")).inner;
            if save.clicked() {
                let note = std::mem::take(&mut saving.note);
                connection.say(&ToServer::Log(LogAsk::Save { note }));
            }
            if kit::button(ui, "Throw it away").clicked() {
                saving.note.clear();
                connection.say(&ToServer::Log(LogAsk::Discard));
            }
            if full {
                kit::warning(
                    ui,
                    &format!(
                        "{MOST_LOGS} logs are saved, the most there can be: delete one first."
                    ),
                );
                delete_rows(ui, &mut connection, &mut saving.deleting);
            }
        });
    Ok(())
}

/// The viewer: the saved logs (and the one not saved yet), and a log opened.
fn viewer(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    mut viewer: ResMut<Viewer>,
    mut saving: ResMut<Saving>,
    dyno: Option<Res<crate::dyno::DynoView>>,
) -> Result {
    if !viewer.open {
        return Ok(());
    }
    let Some(mut connection) = connection else {
        viewer.open = false;
        return Ok(());
    };
    let viewer = &mut *viewer;
    // The log asked for, once it's come.
    if let Some(opened) = &mut viewer.log
        && opened.log.is_none()
        && let Some((id, fetched)) = connection.log_fetched.take()
    {
        match fetched {
            Ok(log) if id == opened.info.id => {
                opened.view = Some(View::of(&log));
                opened.log = Some(log);
            }
            Ok(_) => {}
            Err(_) => viewer.log = None,
        }
    }
    // The engine on the rollers, for jumping its ECU's grids to a point of a log of it.
    let fitted = (viewer.from_dyno)
        .then(|| dyno.as_deref().and_then(|d| d.on_rollers()))
        .flatten()
        .map(|(car, _)| {
            crate::physics::engine::maps::fingerprint(&car.setup.engine.build.hardware)
        });
    let ctx = contexts.ctx_mut()?;
    match viewer.log.take() {
        None => {
            Panel::new("logs", "ECU logs")
                .rank(RANK)
                .width(680.0)
                .back(Some("Close"))
                .show(ctx, |ui| {
                    list(ui, &mut connection, viewer, &mut saving);
                });
        }
        Some(mut log) => {
            let title = format!("{}: {}", date(log.info.created), what(&log.info));
            let back = if log.choosing {
                "Back to the graph"
            } else {
                "Back to the list"
            };
            let keep = Panel::new("log", &title)
                .rank(RANK)
                .width(1240.0)
                .back(Some(back))
                .show(ctx, |ui| {
                    opened(ui, &mut connection, viewer, &mut log, fitted)
                });
            if keep && viewer.log.is_none() {
                viewer.log = Some(log);
            }
        }
    }
    Ok(())
}

/// The list: the log not saved yet (to save), then the saved ones, the newest first.
fn list(ui: &mut egui::Ui, connection: &mut Connection, viewer: &mut Viewer, saving: &mut Saving) {
    let logging = connection.logging.clone();
    if logging.recording.is_some() {
        kit::note(ui, "A log is being recorded: stop it to save it.");
    }
    if let Some(unsaved) = &logging.unsaved {
        kit::section(ui, "Not saved yet");
        if kit::button_with(ui, "Save it…", &what(unsaved)).clicked() {
            saving.later = None;
            viewer.open = false;
        }
    }
    kit::section(
        ui,
        &format!("Saved ({} of {MOST_LOGS})", logging.saved.len()),
    );
    if logging.saved.is_empty() {
        kit::note(
            ui,
            "No logs yet. With a programmable ECU, the log key (L on the keyboard) starts \
             and stops one; at the dyno, the ECU tab records a run.",
        );
    }
    for log in logging.saved.iter().rev() {
        let dyno = if log.dyno { " · dyno" } else { "" };
        let mut detail = format!("{} · {}{dyno}", log.car, clock(log.seconds));
        if !log.note.is_empty() {
            detail += &format!(" · {}", log.note);
        }
        // What fits beside the date.
        if detail.chars().count() > LISTED {
            detail = detail.chars().take(LISTED - 1).collect::<String>() + "…";
        }
        let when = date(log.created);
        if kit::button_with(ui, &when, &detail).clicked() {
            viewer.open_log(connection, log.clone());
        }
    }
}

/// A log open in the viewer: what it is, and once it came its samples and the graph's view.
pub struct Opened {
    info: LogInfo,
    log: Option<Log>,
    view: Option<View>,
    /// On the screen choosing the channels.
    choosing: bool,
}

/// A log opened: what it is, and (once it's come) the graph, every channel at the cursor,
/// zoom, the channels to show, jumping the dyno's ECU grids to the cursor's point (a log
/// of the engine on the rollers), deleting it. False once it's to close (deleted, or the
/// grids jumped to).
fn opened(
    ui: &mut egui::Ui,
    connection: &mut Connection,
    viewer: &mut Viewer,
    opened: &mut Opened,
    fitted: Option<u64>,
) -> bool {
    let info = &opened.info;
    let mut keep = true;
    let mut line = info.ecu.clone();
    if let Some(tune) = &info.tune {
        line += &format!(" · tune {tune}");
    }
    if !info.note.is_empty() {
        line += &format!(" · {}", info.note);
    }
    kit::note(ui, &line);
    let (Some(log), Some(view)) = (&opened.log, &mut opened.view) else {
        let progress = connection.log_fetch.as_ref().map_or(0.0, |f| f.progress());
        kit::progress(ui, "Getting the log", progress);
        return true;
    };
    if opened.choosing {
        channels(ui, view, log);
        return true;
    }
    ui.horizontal_top(|ui| {
        let width = ui.available_width();
        ui.vertical(|ui| {
            ui.set_width(width - 270.0);
            super::graph::graph(ui, view, log);
            kit::note(
                ui,
                "Left and right move the cursor, choose zooms in; the mouse: click puts the \
                 cursor there, drag moves along, the wheel zooms.",
            );
            ui.columns(2, |columns| {
                if kit::button(&mut columns[0], "Zoom out").clicked() {
                    view.zoom(2.0, log);
                }
                if kit::button(&mut columns[1], "The whole log").clicked() {
                    view.whole(log);
                }
            });
            ui.columns(2, |columns| {
                if kit::submenu(&mut columns[0], "Channels").clicked() {
                    opened.choosing = true;
                }
                let label = if viewer.deleting {
                    "Choose again to delete it"
                } else {
                    "Delete this log"
                };
                if kit::button(&mut columns[1], label).clicked() {
                    if viewer.deleting {
                        connection.say(&ToServer::Log(LogAsk::Delete { id: info.id }));
                        keep = false;
                    }
                    viewer.deleting = !viewer.deleting;
                }
            });
            // Jumping the dyno's ECU grids to the cursor's point.
            if viewer.from_dyno {
                let same = fitted == Some(info.engine_print);
                let jump = ui
                    .add_enabled_ui(same, |ui| {
                        kit::button(ui, "Show this point in the ECU grids")
                    })
                    .inner;
                if !same {
                    kit::note(
                        ui,
                        "The grids show a point of a log of the engine fitted only.",
                    );
                }
                if jump.clicked() {
                    let at = |c| log.at(c, view.cursor);
                    if let (Some(rpm), Some(map)) = (at(Channel::Rpm), at(Channel::IntakePressure))
                    {
                        let high = at(Channel::CamProfile).is_some_and(|p| p > 1.5);
                        viewer.jump = Some((rpm, map * 1000.0, high));
                        viewer.open = false;
                        keep = false;
                    }
                }
            }
        });
        ui.vertical(|ui| {
            ui.set_width(250.0);
            super::graph::readings(ui, view, log);
        });
    });
    keep
}

/// Choosing the channels the graph shows: a switch each, two columns.
fn channels(ui: &mut egui::Ui, view: &mut View, log: &Log) {
    kit::section(ui, "Channels to show");
    let present: Vec<Channel> = (Channel::ALL.into_iter())
        .filter(|&c| log.index(c).is_some())
        .collect();
    let half = present.len().div_ceil(2);
    ui.columns(2, |columns| {
        for (i, channel) in present.iter().enumerate() {
            let ui = &mut columns[i / half];
            let mut on = view.chosen.contains(channel);
            let label = format!("{} ({})", channel.name(), channel.unit()).replace(" ()", "");
            if kit::toggle(ui, &label, &mut on).changed() {
                view.chosen.retain(|c| c != channel);
                if on {
                    view.chosen.push(*channel);
                }
            }
        }
    });
}

/// The dyno's ECU tab's rows: record a log of the runs (or stop it), and the viewer.
pub fn dyno_rows(ui: &mut egui::Ui, log: &mut DynoLog, viewer: &mut Viewer, car: &Car) {
    kit::section(ui, "Log");
    match &log.recorder {
        Some(recorder) => {
            let seconds = clock(recorder.log.seconds());
            if kit::button_with(ui, "Stop the log", &format!("REC {seconds}")).clicked() {
                log.stop = true;
            }
        }
        None => {
            let why = super::why_not(car);
            let start = ui
                .add_enabled_ui(why.is_none(), |ui| {
                    kit::button(ui, "Record a log of the runs")
                })
                .inner;
            if start.clicked() {
                log.recorder = Recorder::start(car);
                log.stop = false;
            }
            if let Some(why) = why {
                kit::note(ui, why);
            }
        }
    }
    if kit::button(ui, "ECU logs").clicked() {
        viewer.show(true);
    }
}

/// A dyno run's log goes up to the server when it's stopped, full, or the car left the
/// room (to be saved like any other).
fn end_dyno_log(
    mut log: ResMut<DynoLog>,
    dyno: Option<Res<crate::dyno::DynoView>>,
    connection: Option<ResMut<Connection>>,
) {
    let Some(recorder) = &log.recorder else {
        return;
    };
    let in_room = dyno.as_deref().and_then(|d| d.on_rollers()).is_some();
    if !(log.stop || recorder.full() || !in_room) {
        return;
    }
    let recorder = log.recorder.take().expect("recording");
    log.stop = false;
    if let Some(mut connection) = connection
        && recorder.log.len() > 1
    {
        upload(&mut connection, &recorder.log);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_show_in_the_offset_given() {
        // 2026-12-01 14:03:30 UTC.
        let ms = 1_796_133_810_000;
        assert_eq!(date_at(ms, 0), "2026-12-01 14:03");
        assert_eq!(date_at(ms, 3600), "2026-12-01 15:03");
        assert_eq!(date_at(ms, 10 * 3600), "2026-12-02 00:03");
        assert_eq!(date_at(ms, -(14 * 3600 + 30 * 60)), "2026-11-30 23:33");
        assert_eq!(date_at(0, 0), "1970-01-01 00:00");
    }
}
