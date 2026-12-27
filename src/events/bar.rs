//! The event view's bar (`View::hud`) and its sounds (`View::cues`), whatever the game:
//! lines of pieces as the server sends them, live values (timers, distances, arrows,
//! lamps, meters) counted here from the times and targets in them, each on its clock
//! (`objects::clock_now`). A cue plays only within `CUE_LATE` of its time. The bar is in
//! the top left corner, off the road ahead, and has no buttons (restarting and leaving
//! are the central menu's rows); it stays clear of a lamp tree in the world
//! (`bar_place`).

use crate::maths;
use bevy::prelude::*;
use bevy_egui::egui::{self, Align, Align2, Color32, Layout, text::LayoutJob};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::lobby::you;
use super::objects::{Lit, MAP_KEY, clock_now};
use super::view::{self, Clock, Cue, HudLine, Lamp, Piece, PieceKind, Rgba};
use crate::audio::effects::{Call, Effects};
use crate::camera::ChaseCamera;
use crate::car::Car;
use crate::map::{MapTarget, MapTargets};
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
/// The bar's gap to the window's edges, and the room it keeps around a lamp tree's lamps
/// (points).
const BAR_EDGE: f32 = 12.0;
const TREE_ROOM: f32 = 16.0;

pub struct BarPlugin;

impl Plugin for BarPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            cues.after(super::lobby::follow)
                .run_if(resource_exists::<Connection>),
        )
        .init_resource::<MapTargets>()
        .add_systems(Update, point.after(super::lobby::follow))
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
            Some((metres(shown), color))
        }
        PieceKind::Arrow { .. } | PieceKind::Meter { .. } | PieceKind::Lamps(_) => None,
    }
}

/// A distance for people: "93 m", from a kilometre on "1.2 km".
fn metres(distance: f32) -> String {
    if distance < 1000.0 {
        format!("{distance:.0} m")
    } else {
        format!("{:.1} km", distance / 1000.0)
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

/// The minimap points where the bar's arrows do (a race's next gate, a hunt's hunted), in their
/// colours: only what the bar gives the direction of.
fn point(
    connection: Option<Res<Connection>>,
    time: Res<Time<Real>>,
    cars: Query<&Car>,
    mut targets: ResMut<MapTargets>,
) {
    let wanted = connection.as_deref().map_or_else(Vec::new, |connection| {
        let scene = Scene {
            connection,
            now: time.elapsed_secs_f64(),
            car: cars.single().ok().map(place),
        };
        let hud = (connection.view.as_ref())
            .filter(|_| you(connection).is_some())
            .map_or(&[][..], |view| &view.hud[..]);
        (hud.iter())
            .filter(|line| line.shown(|clock| scene.clock(clock)))
            .flat_map(|line| &line.pieces)
            .filter_map(|piece| {
                let PieceKind::Arrow { to } = &piece.kind else {
                    return None;
                };
                let [r, g, b, _] = piece.color.0;
                scene.target(to).map(|at| MapTarget {
                    at,
                    color: [r, g, b],
                })
            })
            .collect()
    });
    let before = targets.0.get(MAP_KEY).map_or(&[][..], |list| &list[..]);
    if before != wanted {
        targets.0.insert(MAP_KEY, wanted);
    }
}

/// Where a car is and which way it faces (x, z), for a `Scene`.
fn place(car: &Car) -> (Vec2, Vec2) {
    let forward = (car.body.rotation * Vec3::NEG_Z).xz();
    (car.body.position.xz(), forward.normalize_or(Vec2::NEG_Y))
}

/// Draws a line's pieces left to right (text pieces running on as one text).
fn draw_line(ui: &mut egui::Ui, scene: &Scene, line: &HudLine) {
    ui.spacing_mut().item_spacing.x = 0.0;
    let mut job = LayoutJob::default();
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
            PieceKind::Text(_) | PieceKind::Timer { .. } | PieceKind::Distance { .. } => {}
        }
    }
    flush(ui, &mut job);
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

/// Where the bar goes (its anchor and offset), `bar` big, on a `screen`: in the top left
/// corner, off the road ahead in the chase view (the gauges are bottom right, the chat
/// bottom left, the hints top middle), unless it would cover `tree` (a lamp tree's lamps
/// on the screen): then in the top right corner, under the frame rate's place, so a drag
/// racer sees the tree in the world over the car.
fn bar_place(
    screen: egui::Rect,
    bar: egui::Vec2,
    tree: Option<egui::Rect>,
) -> (Align2, egui::Vec2) {
    let left = egui::Rect::from_min_size(screen.left_top() + egui::vec2(BAR_EDGE, BAR_EDGE), bar);
    let over = |tree: &egui::Rect| tree.expand(TREE_ROOM).intersects(left);
    if tree.as_ref().is_some_and(over) {
        let down = BAR_EDGE + crate::graphics::FPS_HEIGHT;
        (Align2::RIGHT_TOP, egui::vec2(-BAR_EDGE, down))
    } else {
        (Align2::LEFT_TOP, egui::vec2(BAR_EDGE, BAR_EDGE))
    }
}

/// The bar in a corner, while the view has one: its lines shown now, each from the left.
fn window(
    mut contexts: EguiContexts,
    connection: Option<Res<Connection>>,
    time: Res<Time<Real>>,
    cars: Query<&Car>,
    cameras: Query<(&Camera, &GlobalTransform), With<ChaseCamera>>,
    lamps: Query<&GlobalTransform, With<Lit>>,
) -> Result {
    let Some(connection) = connection else {
        return Ok(());
    };
    let Some(view) = (connection.view.as_ref()).filter(|_| you(&connection).is_some()) else {
        return Ok(());
    };
    if view.hud.is_empty() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let scene = Scene {
        connection: &connection,
        now: time.elapsed_secs_f64(),
        car: cars.single().ok().map(place),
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
    let (anchor, offset) = bar_place(ctx.content_rect(), size.unwrap_or_default(), tree);
    egui::Area::new(id)
        .anchor(anchor, offset)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(Color32::from_black_alpha(180))
                .show(ui, |ui| {
                    for line in &lines {
                        // How wide it is, drawn unseen first, so it takes only its room.
                        let mut sizing = ui.new_child(
                            egui::UiBuilder::new()
                                .layout(Layout::left_to_right(Align::Center))
                                .sizing_pass()
                                .invisible(),
                        );
                        draw_line(&mut sizing, &scene, line);
                        let size = sizing.min_rect().size();
                        let layout = Layout::left_to_right(Align::Center);
                        ui.allocate_ui_with_layout(size, layout, |ui| draw_line(ui, &scene, line));
                    }
                });
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_are_in_metres_then_kilometres() {
        assert_eq!(metres(95.0), "95 m");
        assert_eq!(metres(990.0), "990 m");
        assert_eq!(metres(1200.0), "1.2 km");
    }

    #[test]
    fn the_bar_keeps_clear_of_a_tree() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
        let bar = egui::vec2(220.0, 150.0);
        let tree = |x, y| {
            Some(egui::Rect::from_center_size(
                egui::pos2(x, y),
                egui::vec2(20.0, 60.0),
            ))
        };
        let left = (Align2::LEFT_TOP, egui::vec2(BAR_EDGE, BAR_EDGE));
        let right = (
            Align2::RIGHT_TOP,
            egui::vec2(-BAR_EDGE, BAR_EDGE + crate::graphics::FPS_HEIGHT),
        );
        // No tree, or one clear of the bar: top left.
        assert_eq!(bar_place(screen, bar, None), left);
        assert_eq!(bar_place(screen, bar, tree(640.0, 130.0)), left);
        assert_eq!(bar_place(screen, bar, tree(150.0, 400.0)), left);
        // Under it: top right.
        assert_eq!(bar_place(screen, bar, tree(200.0, 130.0)), right);
    }
}
