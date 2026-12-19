//! The event view's bar at the top (`View::hud`) and its sounds (`View::cues`), whatever
//! the game: lines of pieces as the server sends them, live values (timers, distances,
//! arrows, lamps, meters) counted here from the times and targets in them, each on its
//! clock (`objects::clock_now`). A cue plays only within `CUE_LATE` of its time. A
//! button pressed presses the central menu's row it names (`view::LEAVE` leaves, the
//! game's own leaving). The bar stays clear of a lamp tree in the world
//! (`bar_offset`).

use crate::maths;
use bevy::prelude::*;
use bevy_egui::egui::{self, Align, Align2, Color32, Layout, text::LayoutJob};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::lobby::{EventState, leave, you};
use super::objects::{Lit, clock_now};
use super::view::{self, Act, CENTRAL, Clock, Cue, HudLine, Lamp, Piece, PieceKind, Rgba};
use crate::audio::effects::{Call, Effects};
use crate::camera::ChaseCamera;
use crate::car::Car;
use crate::net::Connection;

/// A cue is only played this soon after its time (s): joining late, or the clock
/// catching up, plays nothing.
const CUE_LATE: f64 = 0.3;
/// A lamp's cell is this much wider than the lamp, and its line this much taller
/// (points).
const LAMP_ROOM: f32 = 8.0;
const LAMP_LINE: f32 = 6.0;
/// A meter's length and thickness for its size.
const METER_LENGTH: f32 = 8.0;
const METER_THICKNESS: f32 = 0.5;
/// The bar's gap to the window's top, and the room it keeps around a lamp tree's lamps
/// (points).
const BAR_TOP: f32 = 8.0;
const TREE_ROOM: f32 = 16.0;

pub struct BarPlugin;

impl Plugin for BarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            cues.after(super::lobby::follow)
                .run_if(resource_exists::<Connection>),
        )
        .add_systems(EguiPrimaryContextPass, window);
    }
}

/// Plays the view's cues whose time has come.
fn cues(
    connection: Res<Connection>,
    effects: Option<Res<Effects>>,
    time: Res<Time<Real>>,
    // The cues played (or passed) of those in the view.
    mut played: Local<Vec<Cue>>,
) {
    let cues = (connection.view.as_ref()).map_or(&[][..], |view| &view.cues[..]);
    played.retain(|cue| cues.contains(cue));
    let now = time.elapsed_secs_f64();
    for cue in cues {
        let Some(t) = clock_now(&connection, cue.at.clock, now) else {
            continue;
        };
        if t < cue.at.at || played.contains(cue) {
            continue;
        }
        played.push(*cue);
        if let Some(effects) = effects.as_deref().filter(|_| t < cue.at.at + CUE_LATE) {
            effects.call(match cue.sound {
                view::Sound::Count => Call::Count,
                view::Sound::Go => Call::Go,
            });
        }
    }
}

/// What a line's pieces are drawn with: where each clock is now, our car's place and
/// heading (x, z), the others' places as the map has them.
struct Scene<'a> {
    connection: &'a Connection,
    now: f64,
    car: Option<(Vec2, Vec2)>,
}

impl Scene<'_> {
    fn clock(&self, clock: Clock) -> Option<f64> {
        clock_now(self.connection, clock, self.now)
    }

    /// Where `target` is (x, z), if known.
    fn target(&self, target: &view::Target) -> Option<Vec2> {
        match target {
            view::Target::Point(at) => Some(*at),
            view::Target::NearestOf(players) => {
                let (ours, _) = self.car?;
                (self.connection.on_map(self.now))
                    .filter(|player| players.contains(&player.id))
                    .map(|player| player.position)
                    .min_by(|a, b| a.distance(ours).total_cmp(&b.distance(ours)))
            }
        }
    }

    /// Whether a lamp is lit now.
    fn lit(&self, lamp: &Lamp) -> bool {
        let past = |time: view::Time| self.clock(time.clock).map(|t| t >= time.at);
        past(lamp.on) == Some(true) && lamp.off.is_none_or(|off| past(off) == Some(false))
    }
}

/// The colour in egui's terms.
fn color(rgba: Rgba) -> Color32 {
    let [r, g, b, a] = rgba.0;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// A text piece's words now (text, a timer, a distance), and its colour (a distance's
/// by how far), if it's one.
fn words(scene: &Scene, piece: &Piece) -> Option<(String, Rgba)> {
    match &piece.kind {
        PieceKind::Text(text) => Some((text.clone(), piece.color)),
        PieceKind::Timer { at, down, format } => {
            let t = scene.clock(at.clock).unwrap_or(at.at);
            let seconds = if *down { at.at - t } else { t - at.at };
            Some((format.text(seconds, *down), piece.color))
        }
        PieceKind::Distance { to, steps, colors } => {
            let distance =
                (scene.car.zip(scene.target(to))).map(|((ours, _), at)| at.distance(ours));
            let Some(distance) = distance else {
                return Some(("– m".into(), piece.color));
            };
            let step = (steps.iter().find(|&&(under, _)| distance < under))
                .or(steps.last())
                .map(|&(_, step)| step);
            let shown = step.map_or(distance, |step| (distance / step).round() * step);
            let color = (colors.iter().find(|&&(under, _)| distance < under))
                .map_or(piece.color, |&(_, color)| color);
            Some((format!("{shown:.0} m"), color))
        }
        PieceKind::Arrow { .. }
        | PieceKind::Meter { .. }
        | PieceKind::Lamps(_)
        | PieceKind::Button { .. } => None,
    }
}

/// A line's words as they'd be drawn at `now` (s, `Time<Real>`), its text pieces run on
/// (text, timers; distances unknown without our car), for tests.
#[cfg(test)]
pub(crate) fn words_now(connection: &Connection, now: f64, line: &HudLine) -> String {
    let scene = Scene {
        connection,
        now,
        car: None,
    };
    (line.pieces.iter())
        .filter_map(|piece| words(&scene, piece))
        .map(|(text, _)| text)
        .collect()
}

/// Draws a line's pieces left to right (text pieces running on as one text), the row of
/// a button pressed, if one was.
fn draw_line(ui: &mut egui::Ui, scene: &Scene, line: &HudLine) -> Option<u16> {
    let between_buttons = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 0.0;
    // A line of buttons as tall as a line of widgets.
    if (line.pieces.iter()).any(|piece| matches!(piece.kind, PieceKind::Button { .. })) {
        ui.set_min_height(ui.spacing().interact_size.y);
    }
    let mut pressed = None;
    let mut job = LayoutJob::default();
    let mut after_button = false;
    let flush = |ui: &mut egui::Ui, job: &mut LayoutJob| {
        if !job.sections.is_empty() {
            ui.label(std::mem::take(job));
        }
    };
    for piece in &line.pieces {
        if let Some((text, rgba)) = words(scene, piece) {
            let format = egui::TextFormat {
                font_id: egui::FontId::proportional(piece.size),
                color: color(rgba),
                ..default()
            };
            job.append(&text, 0.0, format);
            after_button = false;
            continue;
        }
        flush(ui, &mut job);
        match &piece.kind {
            PieceKind::Arrow { to } => {
                let size = egui::vec2(piece.size, piece.size);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let angle = (scene.car.zip(scene.target(to))).map(|((ours, forward), at)| {
                    let to = (at - ours).normalize_or(forward);
                    // Clockwise from straight ahead, seen from above (z south).
                    maths::atan2(forward.perp_dot(to), forward.dot(to))
                });
                if let Some(angle) = angle {
                    arrow(ui, rect, angle, color(piece.color));
                }
            }
            PieceKind::Lamps(lamps) => {
                let cell = piece.size + LAMP_ROOM;
                let size = egui::vec2(cell * lamps.len() as f32, piece.size + LAMP_LINE);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                for (i, lamp) in lamps.iter().enumerate() {
                    let [r, g, b, a] = lamp.color.0;
                    let shown = if scene.lit(lamp) {
                        Color32::from_rgba_unmultiplied(r, g, b, a)
                    } else {
                        Color32::from_rgba_unmultiplied(r / 6, g / 6, b / 6, a)
                    };
                    let centre = rect.left_center() + egui::vec2(cell * (i as f32 + 0.5), 0.0);
                    ui.painter().circle_filled(centre, piece.size / 2.0, shown);
                }
            }
            PieceKind::Meter { from, to } => {
                let size = egui::vec2(piece.size * METER_LENGTH, piece.size * METER_THICKNESS);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let t = scene.clock(to.clock).unwrap_or(from.at);
                let span = (to.at - from.at).max(1e-6);
                let full = ((t - from.at) / span).clamp(0.0, 1.0) as f32;
                let painter = ui.painter();
                painter.rect_filled(rect, 2.0, Color32::from_black_alpha(160));
                let mut filled = rect;
                filled.set_width(rect.width() * full);
                painter.rect_filled(filled, 2.0, color(piece.color));
            }
            PieceKind::Button { row, label } => {
                if after_button {
                    ui.add_space(between_buttons);
                }
                if crate::menu::kit::mouse_button(ui, label).clicked() {
                    pressed = Some(*row);
                }
                after_button = true;
                continue;
            }
            PieceKind::Text(_) | PieceKind::Timer { .. } | PieceKind::Distance { .. } => {}
        }
        after_button = false;
    }
    flush(ui, &mut job);
    pressed
}

/// An arrow in `rect`, turned `angle` clockwise from straight up (rad).
fn arrow(ui: &egui::Ui, rect: egui::Rect, angle: f32, color: Color32) {
    let c = rect.center();
    let r = rect.width() / 2.0;
    let along = egui::vec2(maths::sin(angle), -maths::cos(angle));
    let across = egui::vec2(-along.y, along.x);
    let points = vec![
        c + along * r,
        c - along * r * 0.6 + across * r * 0.7,
        c - along * r * 0.2,
        c - along * r * 0.6 - across * r * 0.7,
    ];
    (ui.painter()).add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
}

/// Where the bar goes (`Align2::CENTER_TOP`'s offset), `bar` big, on a `screen`: at the
/// top in the middle, unless it would cover `tree` (a lamp tree's lamps on the screen):
/// then a quarter of the screen's width over, away from the tree, so a drag racer sees
/// the tree in the world over the car from the chase camera.
fn bar_offset(screen: egui::Rect, bar: egui::Vec2, tree: Option<egui::Rect>) -> egui::Vec2 {
    let middle = egui::Rect::from_min_size(
        egui::pos2(screen.center().x - bar.x / 2.0, screen.top() + BAR_TOP),
        bar,
    );
    let over = |tree: &egui::Rect| tree.expand(TREE_ROOM).intersects(middle);
    let side = match tree.filter(over) {
        Some(tree) if tree.center().x > screen.center().x => -screen.width() / 4.0,
        Some(_) => screen.width() / 4.0,
        None => 0.0,
    };
    egui::vec2(side, BAR_TOP)
}

/// The bar at the top, while the view has one: its lines shown now, each centred.
fn window(
    mut contexts: EguiContexts,
    connection: Option<ResMut<Connection>>,
    state: Option<ResMut<EventState>>,
    time: Res<Time<Real>>,
    cars: Query<&Car>,
    cameras: Query<(&Camera, &GlobalTransform), With<ChaseCamera>>,
    lamps: Query<&GlobalTransform, With<Lit>>,
) -> Result {
    let (Some(mut connection), Some(mut state)) = (connection, state) else {
        return Ok(());
    };
    let Some(view) = connection
        .view
        .clone()
        .filter(|_| you(&connection).is_some())
    else {
        return Ok(());
    };
    if view.hud.is_empty() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let car = cars.single().ok().map(|car| {
        let forward = (car.body.rotation * Vec3::NEG_Z).xz();
        (car.body.position.xz(), forward.normalize_or(Vec2::NEG_Y))
    });
    let scene = Scene {
        connection: &connection,
        now: time.elapsed_secs_f64(),
        car,
    };
    let lines: Vec<&HudLine> = (view.hud.iter())
        .filter(|line| line.shown(|clock| scene.clock(clock)))
        .collect();
    // Where a lamp tree's lamps are on the screen (points), if in view.
    let tree = cameras.single().ok().and_then(|(camera, eye)| {
        let points: Vec<egui::Pos2> = (lamps.iter())
            .filter_map(|lamp| camera.world_to_viewport(eye, lamp.translation()).ok())
            .map(|at| crate::menu::to_points(ctx, at))
            .collect();
        (!points.is_empty()).then(|| egui::Rect::from_points(&points))
    });
    let id = egui::Id::new("event bar");
    let size = ctx
        .memory(|memory| memory.area_rect(id))
        .map(|rect| rect.size());
    let offset = bar_offset(ctx.content_rect(), size.unwrap_or_default(), tree);
    let mut pressed = None;
    egui::Area::new(id)
        .anchor(Align2::CENTER_TOP, offset)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(Color32::from_black_alpha(180))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        for line in &lines {
                            // How wide it is, drawn unseen first, so it's centred.
                            let mut sizing = ui.new_child(
                                egui::UiBuilder::new()
                                    .layout(Layout::left_to_right(Align::Center))
                                    .sizing_pass()
                                    .invisible(),
                            );
                            draw_line(&mut sizing, &scene, line);
                            let size = sizing.min_rect().size();
                            let layout = Layout::left_to_right(Align::Center);
                            let drawn = ui.allocate_ui_with_layout(size, layout, |ui| {
                                draw_line(ui, &scene, line)
                            });
                            pressed = pressed.or(drawn.inner);
                        }
                    });
                });
        });
    match pressed {
        Some(view::LEAVE) => leave(&mut connection, &mut state),
        Some(row) => connection.menu_act(CENTRAL, 0, row, Act::Press),
        None => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_keeps_clear_of_a_tree() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
        let bar = egui::vec2(160.0, 150.0);
        let tree = |x, y| {
            Some(egui::Rect::from_center_size(
                egui::pos2(x, y),
                egui::vec2(20.0, 60.0),
            ))
        };
        let at = |x| egui::vec2(x, BAR_TOP);
        // No tree, or one clear of the bar: in the middle.
        assert_eq!(bar_offset(screen, bar, None), at(0.0));
        assert_eq!(bar_offset(screen, bar, tree(705.0, 400.0)), at(0.0));
        assert_eq!(bar_offset(screen, bar, tree(950.0, 100.0)), at(0.0));
        // Under it: a quarter of the width over, away from the tree.
        assert_eq!(bar_offset(screen, bar, tree(705.0, 130.0)), at(-320.0));
        assert_eq!(bar_offset(screen, bar, tree(575.0, 130.0)), at(320.0));
    }
}
