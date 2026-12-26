//! The quick travel window (see `travel`), opened from the central menu: the map on
//! the left (drawn as the map (M) draws it, `MapView::paint_land`; drag to move, scroll to
//! zoom) with the server's travel points, and on the right a button per point. A point
//! clicked on the map or a button chosen asks the server to fly the car there
//! (`Connection::travel_to`); the window shows a refusal, and closes once the server has
//! the car. The buttons alone do it with keys, a pad or a wheel's menu buttons.

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, Rect, Stroke, pos2, vec2};
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use super::kit::{self, Panel, Place, rank};
use super::nav::{MenuInput, MenuSet};
use crate::car::{Away, Car, Spectating};
use crate::map::MapView;
use crate::net::Connection;
use crate::terrain::Terrain;

/// The list's width and the gap round it (screen points).
const LIST_WIDTH: f32 = 380.0;
const GAP: f32 = 18.0;
/// The points on the map: their colour, their radius, and the one picked's (the button
/// with the focus, or under the pointer); a click this near one picks it (points).
const POINT: Color32 = Color32::from_rgb(70, 160, 255);
const RADIUS: f32 = 7.0;
const PICKED: f32 = 10.0;
const NEAR: f32 = 16.0;
/// The map opens on all the points with this much round them (m).
const AROUND: f32 = 600.0;
/// Zoomed in at most to this many metres a screen point.
const CLOSEST: f32 = 0.5;
const BACKGROUND: Color32 = Color32::from_rgb(28, 30, 34);

pub struct TravelPlugin;

impl Plugin for TravelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            crate::net::client::Leave,
            crate::net::client::reset::<QuickTravel>.in_set(crate::net::client::Leaving::Reset),
        );
        app.init_resource::<QuickTravel>()
            .add_systems(Update, (back.in_set(MenuSet::Windows), follow))
            .add_systems(EguiPrimaryContextPass, window);
    }
}

/// The window and the trip asked for.
#[derive(Resource, Default)]
pub struct QuickTravel {
    pub open: bool,
    /// The map point in the middle of the map, and metres per screen point (0 until it's
    /// first drawn: then it fits all the points).
    center: Vec2,
    scale: f32,
    /// A trip was asked for, and not yet refused or taken up; the server has the car on
    /// one (until it's set down).
    asked: bool,
    flying: bool,
    /// The point whose button had the focus last pass (drawn picked on the map).
    focus: Option<usize>,
}

impl QuickTravel {
    /// (One asked for and not answered yet stays asked.)
    pub fn show(&mut self) {
        self.open = true;
    }

    /// Asks to be flown to the travel point `to`, unless a trip is asked for already: the
    /// server's word on that one comes first.
    pub(crate) fn ask(&mut self, connection: &mut Connection, to: u16) {
        if !self.asked {
            connection.travel_to(to);
            self.asked = true;
        }
    }
}

/// "Back" closes the window.
pub(crate) fn back(mut input: ResMut<MenuInput>, mut travel: ResMut<QuickTravel>) {
    if travel.open && input.take_back() {
        travel.open = false;
    }
}

/// The trip taken up (the server has the car): the window closes. Set down, the map is no
/// longer fetched round where it went (`Connection::trip`).
pub(crate) fn follow(
    mut travel: ResMut<QuickTravel>,
    connection: Option<ResMut<Connection>>,
    spectating: Option<Res<Spectating>>,
) {
    let carried = spectating.is_some_and(|s| s.notice().is_some());
    let Some(mut connection) = connection else {
        return;
    };
    if travel.asked && connection.trip.is_none() {
        // (Refused.)
        travel.asked = false;
    }
    if travel.asked && carried {
        travel.asked = false;
        travel.flying = true;
        travel.open = false;
    }
    if travel.flying && !carried {
        travel.flying = false;
        connection.trip = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn window(
    mut contexts: EguiContexts,
    mut travel: ResMut<QuickTravel>,
    connection: Option<ResMut<Connection>>,
    (view, terrain): (Res<MapView>, Res<Terrain>),
    cars: Query<&Car>,
    (spectating, away): (Option<Res<Spectating>>, Res<Away>),
    time: Res<Time<Real>>,
) -> Result {
    if !travel.open {
        return Ok(());
    }
    let Some(mut connection) = connection else {
        travel.open = false;
        return Ok(());
    };
    let travel = &mut *travel;
    let ctx = contexts.ctx_mut()?;
    let now = time.elapsed_secs_f64();
    let car = cars.single().ok();
    let carried = spectating.is_some_and(|s| s.0.is_some());
    // Whether a trip may be asked for (the rest is the server's to say).
    let why_not = if car.is_none() {
        Some("You have no car to fly.")
    } else if away.0 {
        Some("Not from inside a shop.")
    } else if connection.following.is_some() {
        Some("Not while you watch another player.")
    } else if carried && connection.trip_from.is_some() {
        Some("The rocket has your car already.")
    } else if carried {
        Some("The helicopter has your car already.")
    } else if connection.in_private_round() {
        Some("Not while you're in an event.")
    } else {
        None
    };
    let points = connection.travel.clone();
    let screen = ctx.content_rect();
    let area = Rect::from_min_max(
        screen.min,
        pos2(
            (screen.max.x - LIST_WIDTH - 2.0 * GAP).max(screen.min.x),
            screen.max.y,
        ),
    );
    // The map fits all the points (and the car) the first time.
    if travel.scale <= 0.0 && !points.is_empty() {
        let places = points
            .iter()
            .map(|p| p.at)
            .chain(car.map(|c| c.body.position.xz()));
        let (lo, hi) = places.fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let (lo, hi) = (lo - AROUND, hi + AROUND);
        travel.center = (lo + hi) / 2.0;
        travel.scale = ((hi.x - lo.x) / area.width()).max((hi.y - lo.y) / area.height());
    }
    let (lo, hi) = terrain.bounds();
    let farthest = ((hi.x - lo.x) / area.width()).max((hi.y - lo.y) / area.height()) * 1.2;
    let focused = travel.focus;
    let mut go = None;
    egui::Area::new(egui::Id::new("quick travel map"))
        .order(egui::Order::Middle)
        .fixed_pos(area.min)
        .show(ctx, |ui| {
            let response = ui.allocate_rect(area, super::kit::MOUSE_ONLY);
            if response.dragged() {
                let drag = response.drag_delta();
                travel.center -= Vec2::new(drag.x, drag.y) * travel.scale;
            }
            if let Some(pointer) = response.hover_pos() {
                let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
                let zoom = (-scroll * 0.003).exp() / pinch;
                if zoom != 1.0 {
                    let offset =
                        Vec2::new(pointer.x - area.center().x, pointer.y - area.center().y);
                    let under = travel.center + offset * travel.scale;
                    travel.scale = (travel.scale * zoom).clamp(CLOSEST, farthest);
                    travel.center = under - offset * travel.scale;
                }
            }
            travel.center = travel.center.clamp(lo, hi);
            let (center, scale) = (travel.center, travel.scale.max(CLOSEST));
            let to_screen = |p: Vec2| area.center() + vec2(p.x - center.x, p.y - center.y) / scale;
            let painter = ui.painter_at(area);
            painter.rect_filled(area, 0.0, BACKGROUND);
            view.paint_land(&painter, &terrain, area, center, scale);
            // Our car, a white dot.
            if let Some(car) = car {
                let at = to_screen(car.body.position.xz());
                painter.circle(at, 5.0, Color32::WHITE, Stroke::new(1.5, Color32::BLACK));
            }
            // The point under the pointer, if any is near enough.
            let near = response.hover_pos().and_then(|pointer| {
                (points.iter().enumerate())
                    .map(|(i, p)| (i, to_screen(p.at).distance(pointer)))
                    .filter(|(_, d)| *d < NEAR)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i)
            });
            if near.is_some() && why_not.is_none() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() && why_not.is_none() {
                go = near;
            }
            // (The picked ones last, over the others.)
            let picked = |i: usize| near == Some(i) || focused == Some(i);
            let mut order: Vec<usize> = (0..points.len()).collect();
            order.sort_by_key(|&i| picked(i));
            for i in order {
                let point = &points[i];
                let at = to_screen(point.at);
                let picked = picked(i);
                let (radius, outline) = match picked {
                    true => (PICKED, Stroke::new(2.5, Color32::WHITE)),
                    false => (RADIUS, Stroke::new(1.5, Color32::BLACK)),
                };
                painter.circle(at, radius, POINT, outline);
                crate::map::label(
                    &painter,
                    at + vec2(14.0, 0.0),
                    Align2::LEFT_CENTER,
                    &point.name,
                );
            }
            crate::map::scale_bar(&painter, area, scale);
            crate::map::label(
                &painter,
                area.left_bottom() + vec2(12.0, -12.0),
                Align2::LEFT_BOTTOM,
                "Click a place, or choose it in the list    Drag: move    Scroll: zoom",
            );
            crate::map::label(
                &painter,
                area.right_top() + vec2(-12.0, 12.0),
                Align2::RIGHT_TOP,
                "Map data © OpenStreetMap contributors",
            );
        });
    let mut focus = None;
    Panel::new("quick travel", "Quick travel")
        .place(Place::Right)
        .rank(rank::WINDOW)
        .width(LIST_WIDTH)
        .back(Some("Close"))
        .show(ctx, |ui| {
            // (In a scope of its own: it comes and goes above the buttons.)
            kit::scoped(ui, "said", |ui| {
                if let Some(why) = why_not {
                    kit::warning(ui, why);
                } else if let Some(why) = connection.refusal(now) {
                    kit::warning(ui, why);
                } else if travel.asked {
                    kit::note(ui, "Calling the rocket…");
                }
            });
            kit::scoped(ui, "places", |ui| {
                let here = car.map(|car| car.body.position.xz());
                for (i, point) in points.iter().enumerate() {
                    let far = here.map_or(String::new(), |here| {
                        format!("{:.1} km", point.at.distance(here) / 1000.0)
                    });
                    let button = kit::button_with(ui, &point.name, &far);
                    if kit::focused(ui, &button) {
                        focus = Some(i);
                    }
                    if button.clicked() && why_not.is_none() {
                        go = Some(i);
                    }
                }
            });
            kit::note(
                ui,
                "A rocket flies your car there and sets it down, in neutral \
                 with the parking brake on. Stop first; not during an event.",
            );
        });
    travel.focus = focus;
    if let Some(i) = go {
        travel.ask(&mut connection, i as u16);
    }
    Ok(())
}
