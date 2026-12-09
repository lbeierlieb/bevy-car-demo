//! The chunk view: the whole window a map (the baked map where it's baked, the overview
//! of the real country greyed round it), the chunks chosen, the edge they make, and the
//! controls (mostly the mouse: click toggles a chunk, drag adds a rectangle, right-drag
//! takes one away, middle-drag or Shift+drag moves, the wheel zooms).

use bevy::prelude::*;
use bevy_egui::EguiContexts;
use bevy_egui::egui::{
    self, Align2, Color32, FontId, Key, PointerButton, Pos2, Rect, Stroke, pos2, vec2,
};

use super::overview::{Fetch, Kind};
use super::selection::{MOST_REACH, rect};
use super::{BARRICADE, BARRICADE_LINE, ChunkView, RESCUE_LINE};
use crate::map::{MapView, label, scale_bar};
use crate::terrain::{EDGE_BARRICADES, EDGE_RESCUE, Terrain};

/// Gerach's baked map per km²: the file (MB, compressed) and in memory (MB).
const FILE_PER_KM2: f32 = 0.23;
const MEMORY_PER_KM2: f32 = 1.0;
/// Grid lines are drawn when chunks are at least this many points apart.
const GRID_FROM: f32 = 6.0;
/// Closest zoom (metres per point).
const MIN_SCALE: f32 = 0.5;

const BACKGROUND: Color32 = Color32::from_rgb(38, 40, 44);
const BEYOND: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 120);
/// Chunks added but not baked yet, and baked but taken away.
const ADDED: Color32 = Color32::from_rgba_premultiplied(40, 110, 60, 110);
const TAKEN: Color32 = Color32::from_rgba_premultiplied(90, 20, 20, 170);
const OUTLINE: Color32 = Color32::WHITE;
const NARROW: Color32 = Color32::from_rgb(255, 200, 0);
const ISLAND: Color32 = Color32::from_rgb(230, 80, 230);
const HELD: Color32 = Color32::from_rgb(120, 190, 255);
const HOVER: Color32 = Color32::from_rgb(255, 255, 140);
const GRID: Color32 = Color32::from_rgba_premultiplied(30, 30, 30, 40);
const TOWN: Color32 = Color32::from_rgb(170, 170, 170);
const GOOD: Color32 = Color32::from_rgb(140, 220, 140);
const BAD: Color32 = Color32::from_rgb(255, 120, 100);

/// What a drag does.
#[derive(Clone, Copy, PartialEq)]
pub enum Drag {
    /// Adds the rectangle from this chunk.
    Add(IVec2),
    /// Takes it away.
    Remove(IVec2),
    Move,
}

fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub fn draw(
    mut contexts: EguiContexts,
    terrain: Res<Terrain>,
    map: Res<MapView>,
    mut view: ResMut<ChunkView>,
    mut bake: ResMut<crate::editor::bake::Bake>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let view = &mut *view;
    let screen = ctx.content_rect();
    let grid = view.chunks.grid;
    if view.scale <= 0.0 {
        // The baked map and a margin round it.
        let (lo, hi) = terrain.bounds();
        let size = hi - lo + 4000.0;
        view.scale = (size.x / screen.width()).max(size.y / screen.height());
        view.center = (lo + hi) / 2.0;
    }
    let most_scale = 2.5 * MOST_REACH / screen.height();

    egui::Area::new(egui::Id::new("chunks"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let response = ui.allocate_rect(screen, egui::Sense::click_and_drag());
            let at_map = |p: Pos2, center: Vec2, scale: f32| {
                center + Vec2::new(p.x - screen.center().x, p.y - screen.center().y) * scale
            };
            interact(ui, &response, view, at_map, most_scale);
            let (center, scale) = (view.center, view.scale);
            let to_screen =
                |p: Vec2| screen.center() + vec2(p.x - center.x, p.y - center.y) / scale;
            let painter = ui.painter_at(screen);
            painter.rect_filled(screen, 0.0, BACKGROUND);

            // The real country round it, greyed.
            if view.show.overview
                && let Some(Fetch::Ready(overview)) = &view.overview
            {
                for line in &overview.lines {
                    let (a, b) = (to_screen(line.lo), to_screen(line.hi));
                    let bounds = Rect::from_min_max(a, b);
                    if !bounds.intersects(screen) || bounds.size().max_elem() < 1.5 {
                        continue;
                    }
                    let (color, width) = match line.kind {
                        Kind::Motorway => (Color32::from_gray(170), 3.0),
                        Kind::Trunk => (Color32::from_gray(150), 2.2),
                        Kind::Primary => (Color32::from_gray(128), 1.6),
                        Kind::Rail => (Color32::from_gray(92), 1.2),
                        Kind::River => (Color32::from_rgb(90, 110, 130), 1.8),
                        Kind::Lake => (Color32::from_rgb(90, 110, 130), 1.2),
                    };
                    let points = line.points.iter().map(|p| to_screen(*p)).collect();
                    painter.line(points, Stroke::new(width, color));
                }
            }
            let built = map.paint_land(&painter, &terrain, screen, center, scale);

            // Past the reach, darker; the reach as a line.
            let (lo, hi) = grid.reach();
            let reach = Rect::from_min_max(to_screen(lo), to_screen(hi));
            for part in [
                Rect::from_min_max(screen.min, pos2(screen.max.x, reach.min.y)),
                Rect::from_min_max(pos2(screen.min.x, reach.max.y), screen.max),
                Rect::from_min_max(
                    pos2(screen.min.x, reach.min.y),
                    pos2(reach.min.x, reach.max.y),
                ),
                Rect::from_min_max(
                    pos2(reach.max.x, reach.min.y),
                    pos2(screen.max.x, reach.max.y),
                ),
            ] {
                if part.is_positive() {
                    painter.rect_filled(part.intersect(screen), 0.0, BEYOND);
                }
            }
            painter.rect_stroke(
                reach,
                0.0,
                Stroke::new(1.5, Color32::from_rgb(200, 120, 255)),
                egui::StrokeKind::Middle,
            );
            painter.text(
                reach.left_top() + vec2(6.0, 4.0),
                Align2::LEFT_TOP,
                format!("{:.0} km from the centre", MOST_REACH / 1000.0),
                FontId::proportional(12.0),
                Color32::from_rgb(200, 120, 255),
            );

            // The chunks on screen.
            let first = grid
                .chunk_at(at_map(screen.min, center, scale))
                .max(grid.lo);
            let last = (grid.chunk_at(at_map(screen.max, center, scale)))
                .min(grid.lo + grid.size - IVec2::ONE);
            let chunk_rect = |c: IVec2| {
                let (a, b) = grid.rect(c);
                Rect::from_min_max(to_screen(a), to_screen(b))
            };
            let px = grid.side / scale;
            let chunks = &view.chunks;
            if first.cmple(last).all() {
                for c in rect(first, last) {
                    let (inside, baked) = (chunks.has(c), chunks.is_baked(c));
                    if inside && !baked {
                        painter.rect_filled(chunk_rect(c), 0.0, ADDED);
                    } else if baked && !inside {
                        painter.rect_filled(chunk_rect(c), 0.0, TAKEN);
                    }
                }
                if view.show.grid && px >= GRID_FROM {
                    for x in first.x..=last.x + 1 {
                        let s = to_screen(grid.rect(IVec2::new(x, 0)).0);
                        painter.vline(
                            s.x,
                            reach.y_range().intersection(screen.y_range()),
                            Stroke::new(1.0, GRID),
                        );
                    }
                    for z in first.y..=last.y + 1 {
                        let s = to_screen(grid.rect(IVec2::new(0, z)).0);
                        painter.hline(
                            reach.x_range().intersection(screen.x_range()),
                            s.y,
                            Stroke::new(1.0, GRID),
                        );
                    }
                }
                if view.show.protected
                    && let Some(protected) = &view.protected
                {
                    for c in protected
                        .chunks()
                        .filter(|c| c.cmpge(first).all() && c.cmple(last).all())
                    {
                        let r = chunk_rect(c).shrink((px * 0.15).min(3.0));
                        painter.rect_stroke(
                            r,
                            0.0,
                            Stroke::new(1.0, HELD),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
                // Narrow parts and islands: filled when small, outlined when near.
                for (marked, color) in [(&view.narrow, NARROW), (&view.islands.concat(), ISLAND)] {
                    for &c in marked.iter() {
                        let r = chunk_rect(c);
                        if !r.intersects(screen) {
                            continue;
                        }
                        if px < 12.0 {
                            painter.rect_filled(r, 0.0, color.gamma_multiply(0.35));
                        } else {
                            let stroke = Stroke::new(1.5, color);
                            painter.rect_stroke(
                                r.shrink(2.0),
                                0.0,
                                stroke,
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                }
                // The selection's outline: chunk sides between in and out.
                for c in rect(first, last).filter(|c| chunks.has(*c)) {
                    let r = chunk_rect(c);
                    for (d, a, b) in [
                        (IVec2::NEG_Y, r.left_top(), r.right_top()),
                        (IVec2::Y, r.left_bottom(), r.right_bottom()),
                        (IVec2::NEG_X, r.left_top(), r.left_bottom()),
                        (IVec2::X, r.right_top(), r.right_bottom()),
                    ] {
                        if !chunks.has(c + d) {
                            painter.line_segment([a, b], Stroke::new(1.5, OUTLINE));
                        }
                    }
                }
            }

            // The edge the selection makes.
            for (lines, color, width) in [
                (&view.edge.rescue, RESCUE_LINE, 1.5),
                (&view.edge.barricades, BARRICADE_LINE, 2.0),
            ] {
                for line in lines {
                    let points = line.iter().map(|p| to_screen(*p)).collect();
                    painter.line(points, Stroke::new(width, rgb(color)));
                }
            }
            let radius = (6.0 / scale).clamp(2.5, 6.0);
            for &mark in &view.edge.marks {
                let at = to_screen(mark);
                if screen.expand(10.0).contains(at) {
                    painter.circle(at, radius, rgb(BARRICADE), Stroke::new(1.0, Color32::BLACK));
                }
            }

            // Towns' names over it all; villages when nearer.
            if view.show.overview
                && let Some(Fetch::Ready(overview)) = &view.overview
            {
                for (at, name, town) in &overview.towns {
                    if !town && scale > 12.0 {
                        continue;
                    }
                    let p = to_screen(*at);
                    if screen.contains(p) {
                        let size = if *town { 14.0 } else { 11.0 };
                        painter.text(
                            p,
                            Align2::CENTER_CENTER,
                            name,
                            FontId::proportional(size),
                            TOWN,
                        );
                    }
                }
            }

            // The rectangle being dragged, and the chunk under the pointer.
            let pointer = response
                .hover_pos()
                .or(ui.input(|i| i.pointer.latest_pos()));
            let under = pointer.map(|p| grid.chunk_at(at_map(p, center, scale)));
            if let (Some(Drag::Add(from) | Drag::Remove(from)), Some(to)) = (view.drag, under) {
                let (a, b) = (from.min(to), from.max(to));
                let r = chunk_rect(a).union(chunk_rect(b));
                let color = if matches!(view.drag, Some(Drag::Add(_))) {
                    GOOD
                } else {
                    BAD
                };
                painter.rect_filled(r, 0.0, color.gamma_multiply(0.25));
                painter.rect_stroke(r, 0.0, Stroke::new(2.0, color), egui::StrokeKind::Middle);
            }
            if let Some(c) = under.filter(|c| grid.within(*c) && response.hovered()) {
                painter.rect_stroke(
                    chunk_rect(c),
                    0.0,
                    Stroke::new(1.5, HOVER),
                    egui::StrokeKind::Middle,
                );
            }

            if !built {
                label(
                    &painter,
                    screen.center(),
                    Align2::CENTER_CENTER,
                    "Drawing the baked map…",
                );
            }
            // (Above the help line.)
            scale_bar(&painter, screen.with_max_y(screen.max.y - 34.0), scale);
            let hovered = under
                .filter(|c| grid.within(*c))
                .map_or(String::new(), |c| {
                    let what = if chunks.has(c) { "in" } else { "out" };
                    let held = (view.protected.as_ref().and_then(|p| p.why(c)))
                        .map_or(String::new(), |w| format!(", holds {w}"));
                    format!("    Chunk {} {}: {what}{held}", c.x, c.y)
                });
            label(
                &painter,
                screen.left_bottom() + vec2(12.0, -12.0),
                Align2::LEFT_BOTTOM,
                &format!(
                    "Click: chunk in/out    Drag: add    Right-drag: take away    \
                     Middle- or Shift+drag, arrows: move    Wheel, + -: zoom    \
                     Ctrl+Z/Y: undo/redo    Ctrl+S: save    C/Esc: close{hovered}"
                ),
            );
        });
    panel(ctx, view, &mut bake);
    view.fresh = false;
    Ok(())
}

/// What the mouse and the keys do.
fn interact(
    ui: &egui::Ui,
    response: &egui::Response,
    view: &mut ChunkView,
    at_map: impl Fn(Pos2, Vec2, f32) -> Vec2,
    most_scale: f32,
) {
    let screen = response.rect;
    let grid = view.chunks.grid;
    let chunk = |p: Pos2, view: &ChunkView| grid.chunk_at(at_map(p, view.center, view.scale));
    let (shift, press, latest) = ui.input(|i| {
        (
            i.modifiers.shift,
            i.pointer.press_origin(),
            i.pointer.latest_pos(),
        )
    });
    let none = super::Protected::default();
    if response.drag_started() {
        view.drag = if response.dragged_by(PointerButton::Middle)
            || (shift && response.dragged_by(PointerButton::Primary))
        {
            Some(Drag::Move)
        } else {
            let from = press.map(|p| chunk(p, view));
            match from {
                Some(from) if response.dragged_by(PointerButton::Primary) => Some(Drag::Add(from)),
                Some(from) if response.dragged_by(PointerButton::Secondary) => {
                    Some(Drag::Remove(from))
                }
                _ => None,
            }
        };
    }
    if view.drag == Some(Drag::Move) && response.dragged() {
        let d = response.drag_delta();
        view.center -= Vec2::new(d.x, d.y) * view.scale;
    }
    if response.drag_stopped() {
        let to = latest.map(|p| chunk(p, view));
        match (view.drag.take(), to) {
            (Some(Drag::Add(from)), Some(to)) => {
                let added = view.chunks.add(from, to);
                view.message = Some((true, format!("{added} chunks added")));
            }
            (Some(Drag::Remove(from)), Some(to)) => {
                let protected = view.protected.as_ref().unwrap_or(&none);
                let (gone, kept) = view.chunks.take_away(from, to, protected);
                view.message = Some(match kept {
                    Some(why) if gone == 0 => (false, format!("Can't: {why}")),
                    Some(why) => (false, format!("{gone} chunks taken away; kept: {why}")),
                    None => (true, format!("{gone} chunks taken away")),
                });
            }
            _ => {}
        }
    }
    if let Some(p) = response.interact_pointer_pos() {
        let c = chunk(p, view);
        let protected = view.protected.as_ref().unwrap_or(&none);
        if response.clicked() {
            if let Err(e) = view.chunks.toggle(c, protected) {
                view.message = Some((false, format!("Can't: {e}")));
            } else {
                let now = if view.chunks.has(c) { "in" } else { "out" };
                view.message = Some((true, format!("Chunk {} {} {now}", c.x, c.y)));
            }
        } else if response.secondary_clicked() {
            let (gone, kept) = view.chunks.take_away(c, c, protected);
            view.message = Some(match kept {
                Some(why) => (false, format!("Can't: {why}")),
                None => (true, format!("{gone} chunks taken away")),
            });
        }
    }
    // The wheel (or a pinch, or + and -) zooms about the pointer.
    if let Some(pointer) = response.hover_pos() {
        let (scroll, pinch, closer, farther) = ui.input(|i| {
            let any = |keys: &[Key]| keys.iter().any(|&k| i.key_pressed(k));
            (
                i.smooth_scroll_delta.y,
                i.zoom_delta(),
                any(&[Key::Plus, Key::Equals]),
                any(&[Key::Minus]),
            )
        });
        let steps = if closer {
            0.5
        } else if farther {
            2.0
        } else {
            1.0
        };
        let zoom = (-scroll * 0.003).exp() / pinch * steps;
        if zoom != 1.0 {
            let under = at_map(pointer, view.center, view.scale);
            view.scale = (view.scale * zoom).clamp(MIN_SCALE, most_scale);
            view.center = under - (at_map(pointer, view.center, view.scale) - view.center);
        }
    }
    // Keys (egui's: the editor's are held back while the view is open).
    let (close, undo, redo, save, arrows, dt) = ui.input(|i| {
        let ctrl = i.modifiers.command;
        let arrows = [
            (Key::ArrowLeft, Vec2::NEG_X),
            (Key::ArrowRight, Vec2::X),
            (Key::ArrowUp, Vec2::NEG_Y),
            (Key::ArrowDown, Vec2::Y),
        ]
        .into_iter()
        .filter(|(k, _)| i.key_down(*k))
        .map(|(_, d)| d)
        .sum::<Vec2>();
        (
            i.key_pressed(Key::Escape) || (!ctrl && i.key_pressed(Key::C)),
            ctrl && i.key_pressed(Key::Z) && !i.modifiers.shift,
            ctrl && (i.key_pressed(Key::Y) || (i.key_pressed(Key::Z) && i.modifiers.shift)),
            ctrl && i.key_pressed(Key::S),
            arrows,
            i.stable_dt.min(0.1),
        )
    });
    if close && !view.fresh {
        view.open = false;
        view.drag = None;
    }
    if undo {
        undo_step(view);
    }
    if redo {
        redo_step(view);
    }
    if save {
        view.save();
    }
    view.center += arrows * 0.8 * screen.height() * view.scale * dt;
    let (lo, hi) = grid.reach();
    view.center = view.center.clamp(lo, hi);
}

fn undo_step(view: &mut ChunkView) {
    if view.chunks.undo() {
        view.message = Some((true, "Undone".into()));
    }
}

fn redo_step(view: &mut ChunkView) {
    if view.chunks.redo() {
        view.message = Some((true, "Redone".into()));
    }
}

/// The view's panel (top left): the file, buttons, what's shown, the status.
fn panel(ctx: &egui::Context, view: &mut ChunkView, bake: &mut crate::editor::bake::Bake) {
    egui::Area::new(egui::Id::new("chunks panel"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::LEFT_TOP, [10.0, 10.0])
        .show(ctx, |ui| {
            egui::Frame::window(ui.style()).show(ui, |ui| {
                ui.set_width(340.0);
                ui.horizontal(|ui| {
                    ui.heading("Chunks");
                    let name = (view.path.file_name())
                        .map_or(String::new(), |n| n.to_string_lossy().into_owned());
                    ui.label(name);
                    if view.chunks.dirty() {
                        ui.colored_label(Color32::from_rgb(255, 190, 80), "(unsaved)");
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(view.chunks.dirty(), egui::Button::new("Save"))
                        .on_hover_text("Ctrl+S: write the chunk list")
                        .clicked()
                    {
                        view.save();
                    }
                    if ui
                        .add_enabled(view.chunks.can_undo(), egui::Button::new("Undo"))
                        .on_hover_text("Ctrl+Z")
                        .clicked()
                    {
                        undo_step(view);
                    }
                    if ui
                        .add_enabled(view.chunks.can_redo(), egui::Button::new("Redo"))
                        .on_hover_text("Ctrl+Y")
                        .clicked()
                    {
                        redo_step(view);
                    }
                    let running = bake.running();
                    if ui
                        .add_enabled(running.is_none(), egui::Button::new("Import and bake"))
                        .on_hover_text(
                            "Save the list, fetch OSM for the chunks the map file has \
                             nothing for yet, bake the chunks and reload the map",
                        )
                        .clicked()
                    {
                        if view.chunks.dirty() {
                            view.save();
                        }
                        if !view.chunks.dirty() {
                            bake.import_requested = true;
                        }
                    }
                    if ui.button("Close").on_hover_text("C or Esc").clicked() {
                        view.open = false;
                    }
                });
                if let Some((elapsed, line)) = bake.running() {
                    ui.add(
                        egui::ProgressBar::new(bake.progress(elapsed)).text(bake.doing(elapsed)),
                    );
                    ui.small(line);
                } else if let Some((ok, message)) = &bake.last {
                    ui.colored_label(if *ok { GOOD } else { BAD }, message);
                }
                ui.horizontal(|ui| {
                    ui.checkbox(&mut view.show.overview, "Country");
                    ui.checkbox(&mut view.show.grid, "Grid");
                    ui.checkbox(&mut view.show.protected, "Held chunks");
                });
                match &view.overview {
                    Some(Fetch::Loading(_)) | None => {
                        ui.small("Fetching the country round the map from Overpass…");
                    }
                    Some(Fetch::Failed(e)) => {
                        ui.colored_label(BAD, format!("No overview of the country: {e}"));
                        if ui.small_button("Try again").clicked() {
                            view.overview = None;
                        }
                    }
                    Some(Fetch::Ready(_)) => {}
                }
                ui.separator();
                status(ui, view);
                legend(ui);
                if let Some((ok, message)) = &view.message {
                    ui.colored_label(if *ok { GOOD } else { BAD }, message);
                }
            });
        });
}

/// Chunks in, area, changes, the estimates, and warnings.
fn status(ui: &mut egui::Ui, view: &ChunkView) {
    let chunks = &view.chunks;
    let count = chunks.count();
    let km2 = count as f32 * chunks.grid.side.powi(2) / 1e6;
    let (added, taken) = chunks.changes();
    ui.label(format!(
        "{count} chunks, {km2:.1} km²: {added} added, {taken} taken away (not baked yet)"
    ));
    ui.label(format!(
        "About {:.0} MB file, {:.0} MB in memory",
        km2 * FILE_PER_KM2,
        km2 * MEMORY_PER_KM2
    ));
    if !view.narrow.is_empty() {
        ui.colored_label(
            NARROW,
            format!(
                "{} chunks in parts under 3 chunks wide: no barricades inside",
                view.narrow.len()
            ),
        );
    }
    if !view.islands.is_empty() {
        let n: usize = view.islands.iter().map(Vec::len).sum();
        ui.colored_label(
            ISLAND,
            format!(
                "{} islands ({n} chunks) not touching the rest",
                view.islands.len()
            ),
        );
    }
    if view.protected.is_none() {
        ui.small("Finding what holds chunks…");
    }
}

fn legend(ui: &mut egui::Ui) {
    let swatch = |ui: &mut egui::Ui, color: Color32, text: &str| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 10.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 2.0, color);
            ui.small(text);
        });
    };
    egui::CollapsingHeader::new("Legend")
        .default_open(false)
        .show(ui, |ui| {
            swatch(ui, Color32::from_rgb(60, 160, 90), "Added, not baked yet");
            swatch(
                ui,
                Color32::from_rgb(150, 40, 40),
                "Taken away, still baked",
            );
            swatch(
                ui,
                rgb(BARRICADE_LINE),
                &format!("Barricades' line ({EDGE_BARRICADES:.0} m in)"),
            );
            swatch(
                ui,
                rgb(RESCUE_LINE),
                &format!("Rescue line ({EDGE_RESCUE:.0} m in)"),
            );
            swatch(ui, rgb(BARRICADE), "A barricade (a road crosses the line)");
            swatch(ui, NARROW, "Under 3 chunks wide");
            swatch(ui, ISLAND, "An island");
            swatch(ui, HELD, "Held by a shop, event, route or the spawn");
        });
}
